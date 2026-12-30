//! Takes a finished frame and writes it to the panel, unmodified, over and over.

#![no_std]
#![no_main]

extern crate alloc;

use embassy_executor::Spawner;
use embassy_time::Instant;
use embedded_alloc::LlffHeap as Heap;
use iot_bsp_esp::SharedI2cDevice;
use iot_bsp_esp::components::gc2145::Gc2145;
use iot_bsp_esp::components::st7789::St7789;
use iot_bsp_esp::virtual_components::camera::{DESCRIPTOR_COUNT, FRAME_BYTES, Gc2145Capture};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::media::{REMOTE_HEIGHT, REMOTE_WIDTH, scale_rgb565_into_band};

const REPORT_MS: u64 = 2_000;

const HEAP_BYTES: usize = 64 * 1024;

static mut HEAP_MEM: [u8; HEAP_BYTES] = [0; HEAP_BYTES];

const PANEL_BAND_ROWS: usize = 24;
const PANEL_BAND_BYTES: usize = REMOTE_WIDTH * PANEL_BAND_ROWS * 2;

#[repr(C, align(32))]
struct ProbeStrip([u8; PANEL_BAND_BYTES]);

static mut PROBE_STRIP: ProbeStrip = ProbeStrip([0; PANEL_BAND_BYTES]);

fn probe_strip() -> &'static mut [u8] {
    // SAFETY: the probe is the only owner of this private static for the life of the run.
    unsafe { &mut (*core::ptr::addr_of_mut!(PROBE_STRIP)).0 }
}

#[global_allocator]
static HEAP: Heap = Heap::empty();

const FINGERPRINT_STRIDE: usize = 997;

struct Fingerprint {
    last: Option<u32>,
    changed: u32,
    repeated: u32,
}

impl Fingerprint {
    const fn new() -> Self {
        Self {
            last: None,
            changed: 0,
            repeated: 0,
        }
    }

    fn observe(&mut self, frame: &[u8]) {
        let mut hash = 0x811c_9dc5u32;
        for &byte in frame.iter().step_by(FINGERPRINT_STRIDE) {
            hash = (hash ^ byte as u32).wrapping_mul(0x0100_0193);
        }
        match self.last {
            Some(last) if last == hash => self.repeated = self.repeated.saturating_add(1),
            Some(_) => self.changed = self.changed.saturating_add(1),
            None => {}
        }
        self.last = Some(hash);
    }
}

#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    // SAFETY: called exactly once before any allocation; the region is a private
    // static never aliased elsewhere.
    unsafe {
        HEAP.init(core::ptr::addr_of_mut!(HEAP_MEM) as usize, HEAP_BYTES);
    }

    let peripherals = iot_chip_esp::chip_init();
    iot_chip_esp::init_logging();
    log::warn!("[PROBE] camera on panel: no audio, touch, motion or buttons");

    let (panel, mut capture, timg0) = match iot_bsp_esp::Board::new_camera_only(peripherals) {
        Ok(startup) => startup,
        Err(error) => {
            log::error!("[PROBE] camera bring-up failed, resetting: {error:?}");
            esp_hal::system::software_reset();
        }
    };

    iot_chip_esp::start_rtos(timg0.timer0);
    run(panel, &mut capture).await
}

async fn run(mut panel: St7789, capture: &mut Gc2145Capture<Gc2145<SharedI2cDevice>>) -> ! {
    let start = Instant::now();
    let mut fingerprint = Fingerprint::new();

    // The capture is handed over unstarted so the product path can retry a part that was not
    // ready at boot; the probe wants it now, and reports why if it will not come up.
    capture.poll(0);
    if let Some(fault) = capture.fault() {
        log::error!("[PROBE] {fault}");
    }

    match capture.sensor().read_window_geometry() {
        Ok(geometry) => log::info!(
            "[PROBE] part holds out={}x{} read={}x{} 0x99=0x{:02x} 0x9a=0x{:02x} \
             0xfd=0x{:02x} bins={:02x?}",
            geometry.out_width,
            geometry.out_height,
            geometry.win_width,
            geometry.win_height,
            geometry.subsample,
            geometry.subsample_mode,
            geometry.scalar,
            geometry.sub_bins,
        ),
        Err(error) => log::error!("[PROBE] geometry unreadable: {error:?}"),
    }

    let mut painted = 0u32;
    let mut last_report = Instant::now();
    let mut last_changed = 0u32;
    let mut last_repeated = 0u32;

    loop {
        let sample = capture.poll(start.elapsed().as_millis());
        if let Some(frame) = capture.frame() {
            fingerprint.observe(frame.pixels);
            let strip = probe_strip();
            let mut failed = false;
            for top in (0..REMOTE_HEIGHT).step_by(PANEL_BAND_ROWS) {
                if !scale_rgb565_into_band(
                    frame.pixels,
                    frame.width,
                    frame.height,
                    strip,
                    REMOTE_WIDTH,
                    REMOTE_HEIGHT,
                    top,
                ) {
                    log::error!("[PROBE] sensor frame would not scale");
                    failed = true;
                    break;
                }
                match panel
                    .write_band(
                        strip,
                        top as u16,
                        iot_core::drivers::surface::FrameDamage::FULL,
                    )
                    .await
                {
                    Ok(_) => {}
                    Err(error) => {
                        log::error!("[PROBE] panel write failed: {error:?}");
                        failed = true;
                        break;
                    }
                }
            }
            if !failed {
                painted = painted.saturating_add(1);
            }
        }

        let now = Instant::now();
        let window_ms = now.duration_since(last_report).as_millis();
        if window_ms >= REPORT_MS {
            if let Ok(exposure) = capture.sensor().read_exposure() {
                log::info!("[PROBE] sensor exposure {exposure} lines");
            }
            if let Ok((horizontal, vertical)) = capture.sensor().read_blanking() {
                log::info!("[PROBE] blanking h={horizontal} v={vertical} lines");
            }
            let new_frames = fingerprint.changed.saturating_sub(last_changed);
            let new_kb_s = u64::from(new_frames) * FRAME_BYTES as u64 / window_ms.max(1);
            log::info!(
                "[PROBE] painted {painted}, {new_frames} new in {window_ms} ms = {new_kb_s} KB/s of \
                 new sensor data (changed {}/{}, repeats {}/{} since boot)",
                fingerprint.changed,
                last_changed,
                fingerprint.repeated,
                last_repeated,
            );
            log::info!(
                "[PROBE] capture: {} frames, {} repeated polls, {} re-arms, {}/{} descriptors done",
                sample.frames,
                sample.repeated,
                sample.restarts,
                sample.finished,
                DESCRIPTOR_COUNT
            );
            last_changed = fingerprint.changed;
            last_repeated = fingerprint.repeated;
            last_report = now;
            painted = 0;
        }
    }
}
