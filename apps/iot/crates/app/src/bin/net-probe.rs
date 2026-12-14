//! The radio and the IP stack, and no other task.
//!
//! The product runs the Wi-Fi driver's own tasks and every application task on core 0 —
//! `esp_rtos::start` starts one scheduler there, and core 1 belongs to the panel. This image
//! keeps the radio, the stack and one 341-byte answer, so a fault that shows up here is the
//! radio path and a fault that disappears here is the product's tasks.
//!
//! Credentials come from the device's own `creds` partition, like safe mode reads them: a
//! probe that needs a passphrase at build time cannot measure a bench that already has one.
//! The heap is a static in internal DRAM; PSRAM is touched only when a request asks for it.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_net::tcp::TcpSocket;
use embassy_net::{Config, Stack, StackResources};
use embassy_time::{Duration, Instant, Timer};
use embedded_alloc::LlffHeap as Heap;
use esp_hal::peripherals::Peripherals;
use esp_hal::timer::timg::TimerGroup;
use iot_core::drivers::network::{Credentials, Ipv4, Station};

const HEAP_BYTES: usize = 64 * 1024;
/// The product's S3 tier, so the socket count is not a second variable.
const SOCKETS: usize = 16;
const RX_BYTES: usize = 1_024;
const TX_BYTES: usize = 1_024;
const REQUEST_BYTES: usize = 1_024;
/// `/ca.der`'s length, so the product's probe measures the same transfer here.
const BODY_BYTES: usize = 341;
const ADDRESS_BUDGET: Duration = Duration::from_secs(30);

static mut HEAP_MEM: [u8; HEAP_BYTES] = [0; HEAP_BYTES];

/// Turned on and off over HTTP, so one run of the link can be split into halves that differ in
/// this one thing instead of in the weather.
static LOAD: AtomicBool = AtomicBool::new(false);
/// The same switch for PSRAM traffic: the product's heap, page assets and TLS records all live
/// there, and every fill of the shared cache stops both cores.
static PSRAM: AtomicBool = AtomicBool::new(false);
static PSRAM_AT: AtomicUsize = AtomicUsize::new(0);
static PSRAM_LEN: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static HEAP: Heap = Heap::empty();

static RESOURCES: esp_hal::__macro_implementation::static_cell::StaticCell<
    StackResources<SOCKETS>,
> = esp_hal::__macro_implementation::static_cell::StaticCell::new();

const HEAD: &[u8] = b"HTTP/1.1 200 OK\r\n\
Content-Type: application/octet-stream\r\n\
Content-Length: 341\r\n\
Connection: close\r\n\
\r\n";

const BODY: [u8; BODY_BYTES] = [0x30; BODY_BYTES];

#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    // SAFETY: called once, before any allocation, over a private static.
    unsafe {
        HEAP.init(
            core::ptr::addr_of_mut!(HEAP_MEM) as usize,
            core::mem::size_of::<[u8; HEAP_BYTES]>(),
        );
    }

    // The product's clock on whichever part this is: a timing taken at another clock is
    // another machine's.
    let peripherals = iot_chip_esp::chip_init_for_product();
    iot_chip_esp::init_logging();
    iot_chip_esp::init_radio_heap();
    log::warn!("[NET] radio and IP stack only: no panel, audio, camera, TLS or page");

    let Peripherals {
        WIFI, FLASH, TIMG0, ..
    } = peripherals;
    let timer = TimerGroup::new(TIMG0);
    iot_chip_esp::start_rtos(timer.timer0);

    let saved = iot_bsp_esp::components::credentials::load(FLASH);
    let Some(credentials) = saved
        .as_ref()
        .and_then(|store| store.networks().iter().next())
    else {
        log::error!("[NET] this device saved no network; join one with the product, then retry");
        park().await
    };

    iot_chip_esp::ungate_radio();
    let Some(mut station) = iot_bsp_esp::components::wifi::start(WIFI) else {
        log::error!("[NET] the radio would not start");
        park().await
    };

    // One task that can be told to hold the core, so the same boot yields both halves of the
    // comparison. Its `Spawner` is low priority: the driver's tasks keep theirs.
    spawner.spawn(crank().expect("the load task fits its slot"));
    spawner.spawn(thrash().expect("the PSRAM task fits its slot"));

    let device = station
        .take_device()
        .expect("the station hands its interface over on the first ask");
    let rng = esp_hal::rng::Rng::new();
    let seed = (u64::from(rng.random()) << 32) | u64::from(rng.random());
    let (stack, mut runner) = embassy_net::new(
        device,
        Config::dhcpv4(Default::default()),
        RESOURCES.init(StackResources::new()),
        seed,
    );

    join(runner.run(), session(&mut *station, &credentials, stack)).await;
    unreachable!("both arms of the join return `!`")
}

async fn session<S>(station: &mut S, credentials: &Credentials, stack: Stack<'_>) -> !
where
    S: Station,
{
    let booted = Instant::now();
    log::info!("[NET] joining the saved network {:?}", credentials.ssid);
    match station.begin_connect(credentials) {
        Ok(()) => match station.await_connected().await {
            Ok(()) => log::info!("[NET] associated in {} ms", booted.elapsed().as_millis()),
            Err(error) => {
                log::error!("[NET] association failed: {error:?}");
                park().await
            }
        },
        Err(error) => {
            log::error!("[NET] the radio refused the saved network: {error:?}");
            park().await
        }
    }

    let address = match embassy_futures::select::select(
        wait_for_address(stack),
        Timer::after(ADDRESS_BUDGET),
    )
    .await
    {
        embassy_futures::select::Either::First(address) => address,
        embassy_futures::select::Either::Second(()) => None,
    };
    station.note_address(address);
    match address {
        Some(address) => {
            let octets = address.octets();
            log::info!(
                "[NET] address {}.{}.{}.{} after {} ms",
                octets[0],
                octets[1],
                octets[2],
                octets[3],
                booted.elapsed().as_millis()
            );
        }
        None => {
            log::error!(
                "[NET] no address in {ADDRESS_BUDGET:?}; the link is up but the network is silent"
            );
            park().await
        }
    }

    serve(stack, booted).await
}

async fn wait_for_address(stack: Stack<'_>) -> Option<Ipv4> {
    loop {
        if let Some(cidr) = stack.config_v4() {
            return Some(Ipv4::from_octets(cidr.address.address().octets()));
        }
        stack.wait_config_up().await;
    }
}

async fn serve(stack: Stack<'_>, booted: Instant) -> ! {
    loop {
        let mut rx = vec![0u8; RX_BYTES].into_boxed_slice();
        let mut tx = vec![0u8; TX_BYTES].into_boxed_slice();
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        socket.set_nagle_enabled(false);
        socket.set_timeout(Some(Duration::from_secs(10)));

        match socket.accept(80).await {
            Ok(()) => {}
            Err(_) => continue,
        }
        let at = booted.elapsed().as_millis();
        log::info!(
            "[NET] request from {:?} at {at} ms",
            socket.remote_endpoint()
        );

        let mut request = vec![0u8; REQUEST_BYTES];
        let read = socket.read(&mut request).await.unwrap_or(0);
        let asked = &request[..read];
        if asked.windows(8).any(|window| window == b"/load-on") {
            LOAD.store(true, Ordering::Relaxed);
            log::warn!("[NET] core 0 load on: 3 ms of work per turn, as a painted frame is");
        } else if asked.windows(9).any(|window| window == b"/load-off") {
            LOAD.store(false, Ordering::Relaxed);
            log::warn!("[NET] core 0 load off");
        }
        if asked.windows(9).any(|window| window == b"/psram-on") {
            match iot_chip_esp::heap_window() {
                Some((at, len)) => {
                    PSRAM_AT.store(at, Ordering::Relaxed);
                    PSRAM_LEN.store(len, Ordering::Relaxed);
                    PSRAM.store(true, Ordering::Relaxed);
                    log::warn!("[NET] PSRAM on: reading {len} B at {at:#x} for 3 ms a turn");
                }
                None => log::error!("[NET] no PSRAM window on this part"),
            }
        } else if asked.windows(10).any(|window| window == b"/psram-off") {
            PSRAM.store(false, Ordering::Relaxed);
            log::warn!("[NET] PSRAM off");
        }
        let sent = send_answer(&mut socket, HEAD, &BODY).await;
        log::info!(
            "[NET] answered {sent} B {} ms after it arrived",
            booted.elapsed().as_millis() - at
        );

        socket.close();
        let _ = socket.flush().await;
    }
}

/// Holds core 0 for 3 ms a turn — the shape of the product's render and TLS work — and idles in
/// between, so the answer to "is the app what costs the link" is a request rather than a flash.
#[embassy_executor::task]
async fn crank() {
    loop {
        if LOAD.load(Ordering::Relaxed) {
            let until = Instant::now() + Duration::from_millis(3);
            while Instant::now() < until {
                core::hint::spin_loop();
            }
            embassy_futures::yield_now().await;
        } else {
            Timer::after(Duration::from_millis(20)).await;
        }
    }
}

/// Reads the product's heap window for 3 ms a turn, so the same boot can be asked whether the
/// bulk memory behind the page assets and TLS records — not the application tasks — is what the
/// link feels. Every miss on that window goes through the MSPI bus the radio's own buffers use.
#[embassy_executor::task]
async fn thrash() {
    let mut sum = 0u32;
    loop {
        if !PSRAM.load(Ordering::Relaxed) {
            Timer::after(Duration::from_millis(20)).await;
            continue;
        }
        let at = PSRAM_AT.load(Ordering::Relaxed);
        let len = PSRAM_LEN.load(Ordering::Relaxed).min(64 * 1024);
        if at == 0 || len == 0 {
            Timer::after(Duration::from_millis(20)).await;
            continue;
        }
        // SAFETY: `heap_window` handed out this window and this image's heap is a static in
        // internal DRAM, so no allocator writes here while the probe runs.
        let bytes = unsafe { core::slice::from_raw_parts(at as *const u8, len) };
        let until = Instant::now() + Duration::from_millis(3);
        let mut offset = 0;
        while Instant::now() < until {
            sum = sum.wrapping_add(bytes[offset] as u32);
            offset = (offset + 32) % len;
        }
        core::hint::black_box(sum);
        // Same shape as `crank`: work, then hand the core back. Without this the executor
        // stops polling the stack and the probe looks like a dead link.
        embassy_futures::yield_now().await;
    }
}

/// Every byte in order or the count that made it: a short write is a retry, not a second answer.
async fn send_answer(socket: &mut TcpSocket<'_>, head: &[u8], body: &[u8]) -> usize {
    let mut sent = 0;
    for piece in [head, body] {
        let mut left = piece;
        while !left.is_empty() {
            match socket.write(left).await {
                Ok(0) | Err(_) => return sent,
                Ok(wrote) => {
                    sent += wrote;
                    left = &left[wrote..];
                }
            }
        }
    }
    sent
}

async fn park() -> ! {
    loop {
        Timer::after(Duration::from_secs(1)).await;
    }
}
