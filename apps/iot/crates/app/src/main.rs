//! The product entry: board bring-up, then the frame loop this build selects.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::boxed::Box;
use embassy_executor::Spawner;
use esp_hal::peripherals::Peripherals;
use esp_hal::timer::timg::TimerGroup;
use iot_app::IoPlacement;
#[cfg(feature = "esp32s3")]
use iot_app::IoQueue;
#[cfg(feature = "panel-bench")]
use iot_app::bench::run;
#[cfg(not(feature = "panel-bench"))]
use iot_app::run;
use iot_app::runtime::Runtime;
use iot_app::runtime::feature::network::NetCtx;
use iot_app::{Feed, Wifi, Wiring};
use iot_core::drivers::board::{
    DeviceControl, HasControl, HasRecording, HasStorage, HasSurface, HasWifi,
};
use iot_core::drivers::surface::SurfaceRole;
use iot_core::web::DeviceKey;

type Board = iot_bsp_esp::Board<'static>;

/// Core 1 is already running when the coordinator builds the bundle, so the halves meet here.
#[cfg(feature = "esp32s3")]
static IO_QUEUE: IoQueue = IoQueue::new();

#[global_allocator]
static HEAP: embedded_alloc::LlffHeap = embedded_alloc::LlffHeap::empty();

/// Five RNG bytes, eight characters, rebuilt every boot unless the setup page kept one in the
/// credential record.
fn new_device_key() -> DeviceKey {
    let rng = esp_hal::rng::Rng::new();
    let [first, second, third, fourth] = rng.random().to_le_bytes();
    let fifth = rng.random().to_le_bytes()[0];
    DeviceKey::from_bytes([first, second, third, fourth, fifth])
}

#[cfg(feature = "esp32s3")]
fn second_core_peak() -> Option<(usize, usize)> {
    iot_chip_esp::panel_core_stack_peak()
}

/// getrandom's custom backend: the chip's RNG, so no C entropy source is linked.
#[cfg(feature = "tls")]
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(
    dest: *mut u8,
    len: usize,
) -> Result<(), getrandom::Error> {
    // SAFETY: getrandom hands over a destination valid for `len` bytes.
    let dest = unsafe { core::slice::from_raw_parts_mut(dest, len) };
    esp_hal::rng::Rng::new().read(dest);
    Ok(())
}

#[cfg(feature = "esp32c6")]
fn second_core_peak() -> Option<(usize, usize)> {
    None
}

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    let (mut board, feed, io) = boot_board().await;
    // The runtime is live state, not a stack or .bss reservation; heap allocation keeps the
    // coordinator's static footprint out of the main task's stack budget.
    let runtime: &'static Runtime = Box::leak(Box::new(Runtime::new()));
    iot_chip_esp::start_watchdog(spawner, &runtime.readiness);
    let wiring = build_wiring(&mut board, spawner, feed, io, runtime);
    run(board, wiring).await
}

async fn boot_board() -> (Board, Feed, IoPlacement) {
    let peripherals = iot_chip_esp::chip_init_for_product();
    iot_chip_esp::init_logging();

    let boot = iot_chip_esp::note_boot();
    if boot.is_safe() {
        // Safe mode has no board. The general heap may be unavailable, so park here instead
        // of resetting into it again.
        iot_chip_esp::enter_safe_mode();
        iot_chip_esp::init_radio_heap();
        match iot_chip_esp::try_init_heap(&HEAP, iot_chip_esp::PRODUCT_HEAP_BYTES) {
            Ok(()) => {}
            Err(error) => {
                log::error!("[SAFE] no general heap ({error:?}); the console is all that is left");
                iot_chip_esp::park_safe_mode(&boot);
            }
        }

        #[allow(non_snake_case)]
        let Peripherals {
            WIFI, FLASH, TIMG0, ..
        } = peripherals;
        let timer = TimerGroup::new(TIMG0);
        iot_chip_esp::start_rtos(timer.timer0);
        iot_chip_esp::ungate_radio();
        let station = iot_bsp_esp::components::wifi::start(WIFI);
        let flash = iot_bsp_esp::components::flash::FlashLayout::open(FLASH);
        let saved = flash
            .as_ref()
            .and_then(iot_bsp_esp::components::credentials::load)
            .map(alloc::boxed::Box::new);
        iot_app::runtime::feature::network::safe::run(
            station,
            saved,
            boot.record.crashed_boots(),
            iot_chip_esp::heap_free,
        )
        .await
    }

    // Armed before the first driver timeout and board bring-up: a hang from here on is a
    // reset, and enough resets enter safe mode instead of looping forever.
    iot_chip_esp::arm_boot_watchdog();

    iot_chip_esp::init_radio_heap();
    iot_chip_esp::init_heap(&HEAP, iot_chip_esp::PRODUCT_HEAP_BYTES);
    log::info!("[IOT] boot complete");

    // Bound before the call: the arm form measured 1,860 B more text on the S3.
    let startup = match Board::new(peripherals) {
        Ok(startup) => startup,
        Err(error) => {
            log::error!("[IOT] board init failed, resetting: {error:?}");
            iot_chip_esp::crashed_reset();
        }
    };

    start_executors(startup)
}

fn build_wiring(
    board: &mut Board,
    spawner: Spawner,
    feed: Feed,
    io: IoPlacement,
    runtime: &'static Runtime,
) -> Wiring<iot_chip_esp::Clock> {
    let surfaces = board.take_surfaces().expect("board has a wired surface");
    let has_screen = surfaces
        .iter()
        .any(|wired| wired.role() == SurfaceRole::Screen);
    let control: &'static dyn DeviceControl = Box::leak(board.take_control());

    // The board owns the station and the store, so the worker is built here; the library's
    // frame loop never learns what the radio is.
    let station = board.take_wifi();
    let mut saved = board.take_credentials();
    let flash_recordings = <Board as HasRecording>::take_recordings(board);
    let storage = iot_app::runtime::feature::storage::SharedStorage::new(board.take_storage());
    let recording = iot_app::runtime::feature::recording::open_hub(storage, flash_recordings);
    let files = board
        .supports_files()
        .then(|| iot_app::runtime::feature::files::FilesHub::shared(storage, recording));
    #[cfg(all(feature = "sensors", feature = "lckfb-szpi-esp32s3"))]
    let sensors = board
        .take_sensors()
        .map(iot_app::runtime::workers::sensors::adapter);
    #[cfg(not(all(feature = "sensors", feature = "lckfb-szpi-esp32s3")))]
    let sensors = None;
    let timezone = saved
        .as_ref()
        .map(|store| store.timezone())
        .unwrap_or_default();
    let sntp_server = saved
        .as_ref()
        .map(|store| store.sntp_server())
        .unwrap_or_default();
    let pcf_config = saved
        .as_ref()
        .map(|store| store.pcf_config())
        .unwrap_or_default();
    let log_config = saved
        .as_ref()
        .map(|store| store.log_config())
        .unwrap_or_default();
    let key = station.as_ref().map(|_| {
        saved
            .as_mut()
            .map(|store| match store.key() {
                Some(key) => key,
                None => {
                    let key = new_device_key();
                    match store.set_key(Some(key)) {
                        Ok(_) => log::info!("[WEB] first boot key stored for future boots"),
                        Err(error) => log::warn!(
                            "[WEB] the part would not keep the first boot key ({error:?}); this boot only"
                        ),
                    }
                    key
                }
            })
            .unwrap_or_else(new_device_key)
    });
    if let Some(key) = key {
        log::info!("[WEB] device key {key}");
    }
    let device = iot_app::state::DeviceFacts {
        chip: iot_chip_esp::CHIP_NAME,
        firmware: env!("CARGO_PKG_VERSION"),
        heap_total: iot_chip_esp::PRODUCT_HEAP_BYTES,
    };
    let wifi = match station {
        Some(station) => Wifi::Worker(iot_app::runtime::feature::network::worker(
            station,
            saved,
            iot_bsp_esp::SETUP_HOST,
            has_screen,
            NetCtx {
                bus: &runtime.bus,
                network: &runtime.network,
                readiness: &runtime.readiness,
                heap_free: iot_chip_esp::heap_free,
                device,
                key: key.expect("a taken station comes with a key"),
                web: &runtime.web,
                media_wake: &runtime.media_wake,
                recording,
                files,
                remote: &runtime.remote,
                sntp_server,
            },
        )),
        None => {
            log::info!("[WIFI] this build wired no radio, so the link stays off");
            Wifi::Absent
        }
    };

    Wiring {
        device,
        clock: iot_chip_esp::Clock,
        runtime,
        feed,
        wifi,
        surfaces,
        io,
        spawner,
        second_core_peak,
        key,
        timezone,
        sntp_server,
        pcf_config,
        log_config,
        recording,
        storage: Some(storage),
        files,
        control: Some(control),
        logs: Some(iot_chip_esp::log_drain()),
        sensors,
    }
}

#[cfg(feature = "esp32s3")]
fn start_executors(startup: iot_bsp_esp::Startup<'static>) -> (Board, Feed, IoPlacement) {
    let (board, timer, feed, panel) = startup;
    iot_chip_esp::start_rtos(timer.timer0);
    let feed = iot_chip_esp::start_feed_executor(feed);
    // Without a panel the board hands out no way to start the second core, so nothing waits
    // for a pickup that never comes.
    let mut placement = iot_app::IoPlacement::Inline;
    if let Some(panel) = panel {
        iot_chip_esp::start_panel_core(panel.cpu_control, move |spawner| {
            spawner.spawn(
                iot_bsp_esp::panel_service(panel.bus).expect("the panel task fits its slot"),
            );
            spawner.spawn(iot_app::run_io_from(&IO_QUEUE).expect("the driver task fits its slot"));
        });
        placement = iot_app::IoPlacement::Elsewhere(&IO_QUEUE);
    }
    (board, iot_app::Feed::Interrupt(feed), placement)
}

#[cfg(feature = "esp32c6")]
fn start_executors(startup: iot_bsp_esp::Startup<'static>) -> (Board, Feed, IoPlacement) {
    let (board, timg0) = startup;
    iot_chip_esp::start_rtos(timg0.timer0);
    (board, iot_app::Feed::Inline, iot_app::IoPlacement::Inline)
}
