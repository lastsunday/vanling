//! One frame of internal DRAM: the descriptor chain is a line, not a circle, so it returns
//! only by rebuilding, dropping what the sensor sends meanwhile.

use embedded_hal::i2c::I2c;
use esp_hal::dma::aligned::{DmaAlignedMut, DmaAlignedRef};
use esp_hal::dma::{
    BurstSize, DmaBufError, DmaDescriptor, DmaError, DmaRxBuffer, Owner, Preparation,
};
use esp_hal::dma_descriptors_chunk_size;
use esp_hal::gpio::{Output, OutputSignal};
use esp_hal::lcd_cam::cam::{self, Camera, CameraTransfer, EofMode, VhdeMode};
use esp_hal::peripherals::LCD_CAM;
use esp_hal::time::Rate;
use iot_core::drivers::camera::{CameraCounters, FrameAdvance, FrameSource, WindowGeometry};

use crate::components::gc2145::{Gc2145, WindowGeometry as SensorGeometry};
use crate::hardware::{Address, Named, SelfCheck, Status};

/// A sensor that reports the readout window.
pub trait WindowReadable {
    fn window(&mut self) -> Option<SensorGeometry>;
}

/// A sensor the capture brings up after the frame path exists, so a part that missed boot is
/// retried while its page is open.
pub trait SensorStart {
    /// Configures the capture window and starts the part; the error is the page's words.
    fn bring_up(&mut self) -> Result<(), &'static str>;

    /// Writes the window again after the master clock was gated: the part freezes with the
    /// clock and does not stream again until its output registers are written, while the reset
    /// and the power-on table are still in place (`@/records/iot/camera.md`).
    fn restart(&mut self) -> Result<(), &'static str>;

    /// Re-runs the reset and power-on table after a stalled stream; re-arming the DMA alone
    /// leaves a frozen part silent.
    fn recover(&mut self) -> Result<(), &'static str>;
}

impl<D: I2c> WindowReadable for Gc2145<D> {
    fn window(&mut self) -> Option<SensorGeometry> {
        self.read_window_geometry().ok()
    }
}

fn window_geometry<S: WindowReadable>(sensor: &mut S) -> Option<WindowGeometry> {
    let read = sensor.window()?;
    Some(WindowGeometry {
        out_width: read.out_width,
        out_height: read.out_height,
        win_width: read.win_width,
        win_height: read.win_height,
        row_start: read.row_start,
        col_start: read.col_start,
        subsample: read.subsample,
        scalar: read.scalar,
        sub_bins: read.sub_bins,
        crop_enabled: read.crop_enabled,
    })
}

const BYTES_PER_PIXEL: usize = 2;

/// The sensor output size; the screen scales it 2x into the panel strips.
pub const FRAME_WIDTH: u16 = 160;
pub const FRAME_HEIGHT: u16 = 120;
/// Sensor pixels read per output pixel: 10 keeps the full 1600x1200 array in view.
pub const FRAME_RATIO: u16 = 10;

pub const FRAME_BYTES: usize = FRAME_WIDTH as usize * FRAME_HEIGHT as usize * BYTES_PER_PIXEL;

const CHUNK_BYTES: usize = 3840;

const DESCRIPTORS_PER_FRAME: usize = FRAME_BYTES / CHUNK_BYTES;

// One: the frame period is the sensor's readout, not the drain rate, and a second frame would
// double the DRAM the ring needs. Rates in `@/records/iot/camera.md`.
const RING_FRAMES: usize = 1;

/// 38,400 B: the sensor's frame, separate from the panel strips. DRAM, not PSRAM: the receive
/// descriptor and burst bits are gated on internal SRAM, so a PSRAM ring streams scrambled.
pub const RING_BYTES: usize = FRAME_BYTES * RING_FRAMES;

pub const DESCRIPTOR_COUNT: usize = DESCRIPTORS_PER_FRAME * RING_FRAMES;

// The byte count the receive counter matches; meaningful only while the frame boundary comes
// from a byte count. esp-hal programs it before requesting the module clock, and a write that
// lands first is dropped silently — hence the read-back in [`report_peripheral_config`].
const EOF_BYTE_LEN: u16 = CHUNK_BYTES as u16 - 1;

/// Bytes every chunk must be a multiple of, and the frame arena's declared alignment. The DMA
/// pads a receive to its alignment, so a chunk that is not shifts everything after it; in DRAM
/// that is the S3's 32-byte cache line.
pub const DMA_ALIGNMENT_BYTES: usize = 32;

const _: () = assert!(
    FRAME_BYTES.is_multiple_of(CHUNK_BYTES),
    "a frame must be a whole number of descriptors or it cannot be handed out as one slice"
);
const _: () = assert!(CHUNK_BYTES <= 4095, "the descriptor size field is 12 bits");
const _: () = assert!(
    CHUNK_BYTES.is_multiple_of(DMA_ALIGNMENT_BYTES),
    "the DMA pads a receive to its alignment, and a chunk that is not a whole multiple is padded \
     to a size the frame geometry did not account for"
);
// XCLK and pixel clock: 24 MHz, the datasheet's master clock. Off it the PLL does not lock and
// the part streams framed noise that no register read reports. `@/records/iot/camera.md`.
const PIXEL_CLOCK_HZ: u32 = 24_000_000;

const STALL_MS: u64 = 400;

/// How often a frame path that never started, or a sensor that did not answer, is asked again:
/// bring-up holds the I2C bus for two register sequences, so per-frame retries starve the panel.
const SENSOR_RETRY_MS: u64 = 5_000;

/// The page's words for a frame path whose DMA would not start.
const START_FAULT: &str = "the camera stream would not start";

/// Data-enable, not sync-and-enable: the sensor has no HSYNC line, and asking for one leaves
/// the peripheral waiting on a pin that never moves.
pub fn config() -> cam::Config {
    cam::Config::default()
        .with_frequency(Rate::from_hz(PIXEL_CLOCK_HZ))
        .with_vh_de_mode(VhdeMode::De)
        .with_eof_mode(EofMode::ByteLen(EOF_BYTE_LEN))
}

/// A descriptor chain over an internal-DRAM arena, sized in whole frames.
pub struct FrameRing {
    descriptors: DmaAlignedMut<'static, [DmaDescriptor]>,
    buffer: DmaAlignedMut<'static, [u8]>,
    chain_reported: bool,
}

impl FrameRing {
    fn log_descriptors(&self) {
        let base = self.descriptors.as_ptr() as usize;
        for index in [0, 1, DESCRIPTOR_COUNT - 1] {
            let Some(descriptor) = self.descriptors.get(index) else {
                continue;
            };
            log::debug!(
                "[CAM] descriptor {index}: buffer=0x{:08x} size={} next=0x{:08x} owner={}",
                descriptor.buffer as usize,
                descriptor.size(),
                descriptor.next as usize,
                if descriptor.owner() == Owner::Cpu {
                    "cpu"
                } else {
                    "dma"
                }
            );
        }
        let mut walked = 0usize;
        while walked < DESCRIPTOR_COUNT {
            let Some(descriptor) = self.descriptors.get(walked) else {
                break;
            };
            let expected_buffer = self.buffer.as_ptr() as usize + walked * CHUNK_BYTES;
            let expected_next = if walked + 1 < DESCRIPTOR_COUNT {
                base + (walked + 1) * size_of::<DmaDescriptor>()
            } else {
                0
            };
            if descriptor.buffer as usize != expected_buffer
                || descriptor.size() != CHUNK_BYTES
                || descriptor.next as usize != expected_next
            {
                log::error!(
                    "[CAM] chain breaks at descriptor {walked}: buffer=0x{:08x} (want 0x{expected_buffer:x}) \
                     size={} (want {CHUNK_BYTES}) next=0x{:08x} (want 0x{expected_next:x})",
                    descriptor.buffer as usize,
                    descriptor.size(),
                    descriptor.next as usize,
                );
                return;
            }
            walked += 1;
        }
        log::info!("[CAM] chain verified: {walked} descriptors, ending at null");
    }

    /// Lays the ring out over `arena`: [`RING_BYTES`] of internal DRAM the caller owns, once per run.
    ///
    /// # Safety
    ///
    /// `arena` must address [`RING_BYTES`] bytes of RAM the DMA can write and the CPU can read, that
    /// nothing else aliases, and stay valid as long as this ring is used.
    pub unsafe fn new(arena: *mut u8) -> Result<Self, DmaBufError> {
        // SAFETY: the caller guarantees the extent, ownership and lifetime, which is
        // what this reference asserts.
        let arena: &'static mut [u8] =
            unsafe { core::slice::from_raw_parts_mut(arena, RING_BYTES) };
        let buffer = DmaAlignedMut::new(arena)?;
        let (descriptors, _) = dma_descriptors_chunk_size!(RING_BYTES, 0, CHUNK_BYTES);
        let descriptors = DmaAlignedMut::new(descriptors)?;
        assert_eq!(
            descriptors.len(),
            DESCRIPTOR_COUNT,
            "the descriptor list must be exactly the ring's worth of chunks"
        );

        let mut ring = Self {
            descriptors,
            buffer,
            chain_reported: false,
        };
        let base = ring.descriptors.as_mut_ptr();
        let pixels = ring.buffer.as_mut_ptr();
        for index in 0..DESCRIPTOR_COUNT {
            // SAFETY: `index < DESCRIPTOR_COUNT`, and the descriptor list is a
            // `StaticCell`'d array of exactly that many entries.
            let descriptor = unsafe { &mut *base.add(index) };
            // SAFETY: `index * CHUNK_BYTES` is inside the arena, which the caller
            // guarantees is `RING_BYTES` long and this many chunks long.
            descriptor.buffer = unsafe { pixels.add(index * CHUNK_BYTES) };
            descriptor.set_size(CHUNK_BYTES);
            descriptor.next = if index + 1 < DESCRIPTOR_COUNT {
                // SAFETY: as above.
                unsafe { base.add(index + 1) }
            } else {
                core::ptr::null_mut()
            };
        }
        Ok(ring)
    }

    /// Reads one completed frame out of the parked ring after the DMA was stopped.
    pub fn frame(&self, index: usize) -> Option<&[u8]> {
        if index >= RING_FRAMES {
            return None;
        }
        let start = index * FRAME_BYTES;
        let slice = &self.buffer[start..start + FRAME_BYTES];
        DmaAlignedRef::new(slice)
            .expect("a frame is a whole number of aligned chunks")
            .invalidate();
        Some(slice)
    }
}

/// A ring being filled.
pub struct FrameRingView {
    ring: FrameRing,
    last: Option<usize>,
}

impl FrameRingView {
    /// The newest whole frame the DMA has finished.
    pub fn take_latest(&mut self) -> Option<FramePick> {
        let finished = self.finished_descriptors();
        let complete = finished / DESCRIPTORS_PER_FRAME;
        let newest = complete.checked_sub(1)?;
        let unchanged = self.last == Some(finished);
        self.last = Some(finished);
        Some(FramePick {
            frame: newest,
            finished,
            unchanged,
        })
    }

    /// The pixels of `index`.
    pub fn frame(&self, index: usize) -> Option<&[u8]> {
        self.ring.frame(index)
    }

    fn finished_descriptors(&self) -> usize {
        self.ring.descriptors.invalidate();
        self.ring
            .descriptors
            .iter()
            .take_while(|descriptor| descriptor.owner() == Owner::Cpu)
            .count()
    }
}

/// What one poll found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramePick {
    /// Index of the newest whole frame.
    pub frame: usize,
    /// Descriptors the DMA had finished, across the whole ring.
    pub finished: usize,
    /// Whether this is the frame the previous poll already answered with.
    pub unchanged: bool,
}

unsafe impl DmaRxBuffer for FrameRing {
    type View = FrameRingView;
    type Final = Self;

    fn prepare(&mut self) -> Preparation {
        let mut next = core::ptr::null_mut();
        for descriptor in self.descriptors.iter_mut().rev() {
            descriptor.next = next;
            next = descriptor;
            descriptor.reset_for_rx();
        }
        self.descriptors.writeback();
        if !self.chain_reported {
            self.chain_reported = true;
            self.log_descriptors();
        }

        Preparation {
            start: self.descriptors.as_mut_ptr(),
            accesses_psram: false,
            // 32-byte burst and alignment; the HAL picks internal vs external by `accesses_psram`.
            // Not the 64 the peripheral also takes: at 64 frames arrive complete but scrambled inside.
            burst_align: Some(BurstSize::Size32),
            check_owner: None,
            auto_write_back: true,
        }
    }

    fn into_view(self) -> Self::View {
        FrameRingView {
            ring: self,
            last: None,
        }
    }

    fn from_view(view: Self::View) -> Self::Final {
        view.ring
    }
}

type Transfer = CameraTransfer<'static, FrameRing>;

/// Logs the peripheral's configuration registers against what the HAL asked for: esp-hal
/// programs them before requesting the module clock, so a write that lands first is dropped.
pub fn report_peripheral_config(label: &str) {
    let ctrl1 = LCD_CAM::regs().cam_ctrl1().read();
    let ctrl = LCD_CAM::regs().cam_ctrl().read();
    log::debug!(
        "[CAM] {label}: bytelen={} (want {EOF_BYTE_LEN}) stop_en={} vs_eof_en={} two_byte={} \
         vh_de={} start={}",
        ctrl1.cam_rec_data_bytelen().bits(),
        u8::from(ctrl.cam_stop_en().bit_is_set()),
        u8::from(ctrl.cam_vs_eof_en().bit_is_set()),
        u8::from(ctrl1.cam_2byte_en().bit_is_set()),
        u8::from(ctrl1.cam_vh_de_mode_en().bit_is_set()),
        u8::from(ctrl1.cam_start().bit_is_set()),
    );
}

/// The sensor's master clock, routed from LCD_CAM only while frames are wanted: a 24 MHz square
/// wave on a GPIO is a comb of harmonics that reaches every 2.4 GHz channel, and left running it
/// cost the station link a fifth of its packets and most of its latency (`@/records/iot/camera.md`).
pub struct MasterClock {
    pin: Output<'static>,
    running: bool,
}

impl MasterClock {
    /// Takes the clock pin, already an output held low and unrouted.
    pub const fn new(pin: Output<'static>) -> Self {
        Self {
            pin,
            running: false,
        }
    }

    /// Whether the clock is on the pin now.
    pub fn running(&self) -> bool {
        self.running
    }

    pub fn start(&mut self) {
        if self.running {
            return;
        }
        OutputSignal::CAM_CLK.connect_to(&self.pin);
        self.running = true;
        log::debug!("[CAM] sensor clock routed");
    }

    pub fn stop(&mut self) {
        if !self.running {
            return;
        }
        // Disconnecting restores the GPIO output register, which holds the pin low.
        OutputSignal::CAM_CLK.disconnect_from(&self.pin);
        self.pin.set_low();
        self.running = false;
        log::debug!("[CAM] sensor clock gated");
    }
}

/// What one poll of the capture reports.
pub struct Gc2145Capture<S> {
    // `None` once a re-arm failed: a transfer that does not take has no ring to put back, so a
    // failed repair reports no frames instead of panicking on the next poll.
    transfer: Option<Transfer>,
    parked: Option<(Camera<'static>, FrameRing)>,
    clock: MasterClock,
    sensor: S,
    frames: u32,
    repeated: u32,
    restarts: u32,
    finished: usize,
    advanced_at: Option<u64>,
    latest: Option<usize>,
    rearm_pending: bool,
    geometry: Option<WindowGeometry>,
    /// Whether the sensor answered its bring-up and frames are meaningful.
    ready: bool,
    /// Why the frame path is down, when it is.
    fault: Option<&'static str>,
    /// When the sensor was last asked, so a dead part is not polled every frame.
    retried_at_ms: Option<u64>,
    /// Last full sensor reset during a stall, so a persistent stall does not hammer the bus.
    recovered_at_ms: Option<u64>,
}

impl<S> Gc2145Capture<S> {
    /// Takes a transfer armed on a ring built by [`FrameRing::new`], and a sensor already up.
    pub fn new(transfer: Transfer, sensor: S, clock: MasterClock) -> Self {
        log::info!(
            "[CAM] {FRAME_WIDTH}x{FRAME_HEIGHT} RGB565, ring {RING_FRAMES} frames \
             ({RING_BYTES} B) over {DESCRIPTOR_COUNT} descriptors, {DESCRIPTORS_PER_FRAME} per \
             frame, {CHUNK_BYTES} B per descriptor",
        );
        Self {
            transfer: Some(transfer),
            parked: None,
            clock,
            sensor,
            frames: 0,
            repeated: 0,
            restarts: 0,
            finished: 0,
            advanced_at: None,
            latest: None,
            rearm_pending: false,
            geometry: None,
            ready: true,
            fault: None,
            retried_at_ms: None,
            recovered_at_ms: None,
        }
    }

    /// Takes what the frame path handed over at boot — a transfer, or the peripheral and ring
    /// that would not start — and a sensor still to come up; the first page entry retries both.
    pub fn pending(
        start: Result<Transfer, (DmaError, Camera<'static>, FrameRing)>,
        sensor: S,
        clock: MasterClock,
    ) -> Self {
        let mut capture = Self {
            transfer: None,
            parked: None,
            clock,
            sensor,
            frames: 0,
            repeated: 0,
            restarts: 0,
            finished: 0,
            advanced_at: None,
            latest: None,
            rearm_pending: false,
            geometry: None,
            ready: false,
            fault: None,
            retried_at_ms: None,
            recovered_at_ms: None,
        };
        match start {
            Ok(transfer) => capture.transfer = Some(transfer),
            Err((error, camera, ring)) => {
                log::warn!(
                    "[CAM] capture could not start, retrying while the page is open: {error:?}"
                );
                capture.parked = Some((camera, ring));
                capture.fault = Some(START_FAULT);
            }
        }
        capture
    }

    /// A capture whose frame path could not be laid out: the page stays and names the reason,
    /// though no retry can bring the path back.
    pub fn without_path(sensor: S, clock: MasterClock) -> Self {
        log::error!("[CAM] the frame ring could not be laid out, the Camera page stays up empty");
        Self {
            transfer: None,
            parked: None,
            clock,
            sensor,
            frames: 0,
            repeated: 0,
            restarts: 0,
            finished: 0,
            advanced_at: None,
            latest: None,
            rearm_pending: false,
            geometry: None,
            ready: false,
            fault: Some(START_FAULT),
            retried_at_ms: None,
            recovered_at_ms: None,
        }
    }

    /// Whether the frame path is up.
    pub const fn ready(&self) -> bool {
        self.ready
    }

    /// Why nothing is drawn, when nothing is.
    pub const fn fault(&self) -> Option<&'static str> {
        self.fault
    }

    /// Asks the frame path and the sensor to come up, pacing retries by [`SENSOR_RETRY_MS`].
    /// The first failure and the recovery are each logged once.
    fn ensure_ready(&mut self, now_ms: u64)
    where
        S: SensorStart,
    {
        // Before anything is armed or written: the part and its I2C sequence both need the clock.
        self.clock.start();
        if self.ready && self.transfer.is_some() {
            self.fault = None;
            return;
        }
        if self
            .retried_at_ms
            .is_some_and(|at| now_ms.saturating_sub(at) < SENSOR_RETRY_MS)
        {
            return;
        }
        self.retried_at_ms = Some(now_ms);
        if self.transfer.is_none() {
            let Some((camera, ring)) = self.parked.take() else {
                self.fault = Some(START_FAULT);
                return;
            };
            match camera.receive(ring) {
                Ok(transfer) => self.transfer = Some(transfer),
                Err((error, camera, ring)) => {
                    log::warn!("[CAM] capture still will not start: {error:?}");
                    self.parked = Some((camera, ring));
                    self.fault = Some(START_FAULT);
                    return;
                }
            }
        }
        if self.ready {
            self.fault = None;
            return;
        }
        match self.sensor.bring_up() {
            Ok(()) => {
                self.ready = true;
                self.fault = None;
                log::info!("[CAM] sensor answered, capture running");
            }
            Err(reason) => {
                if self.fault.is_none() {
                    log::warn!("[CAM] sensor deferred, retrying while the page is open: {reason}");
                }
                self.fault = Some(reason);
            }
        }
    }
}

impl<S: WindowReadable + SensorStart> Gc2145Capture<S> {
    /// The sensor's readout window as the part reports it, read once and kept.
    pub fn geometry(&mut self) -> Option<WindowGeometry> {
        if !self.ready {
            return None;
        }
        if self.geometry.is_none() {
            self.geometry = window_geometry(&mut self.sensor);
        }
        self.geometry
    }

    /// The pixels the last [`Self::poll`] reported.
    pub fn latest_frame(&self) -> Option<&[u8]> {
        let frame = self.latest?;
        self.transfer.as_ref()?.frame(frame)
    }

    pub fn sensor(&mut self) -> &mut S {
        &mut self.sensor
    }

    /// Looks at the ring and reports what it found.
    pub fn poll(&mut self, now_ms: u64) -> CameraCounters {
        self.ensure_ready(now_ms);
        if !self.ready {
            return self.counters();
        }
        let Some(transfer) = self.transfer.as_mut() else {
            return self.counters();
        };
        let Some(pick) = transfer.take_latest() else {
            return self.check_stall(now_ms);
        };
        if pick.finished > self.finished {
            self.advanced_at = Some(now_ms);
            self.recovered_at_ms = None;
        }
        self.finished = pick.finished;
        if pick.unchanged {
            self.repeated = self.repeated.saturating_add(1);
        } else {
            self.frames = self.frames.saturating_add(1);
            if self.frames == 1 {
                log::info!("[CAM] first frame arrived");
            }
            self.latest = Some(pick.frame);
        }
        if pick.finished >= DESCRIPTOR_COUNT {
            if self.rearm_pending {
                self.rearm_pending = false;
                self.rearm();
            } else {
                self.rearm_pending = true;
            }
        } else {
            self.rearm_pending = false;
            self.check_stall(now_ms);
        }
        self.counters()
    }

    fn check_stall(&mut self, now_ms: u64) -> CameraCounters {
        let advanced_at = *self.advanced_at.get_or_insert(now_ms);
        if now_ms.saturating_sub(advanced_at) <= STALL_MS {
            return self.counters();
        }
        let running = LCD_CAM::regs().cam_ctrl1().read().cam_start().bit_is_set();
        log::warn!(
            "[CAM] no descriptor completed in {} ms, stalled at {} of {}, peripheral {} (re-arm {})",
            now_ms.saturating_sub(advanced_at),
            self.finished,
            DESCRIPTOR_COUNT,
            if running { "running" } else { "stopped" },
            self.restarts
        );
        let recover = self
            .recovered_at_ms
            .is_none_or(|at| now_ms.saturating_sub(at) >= SENSOR_RETRY_MS);
        if recover {
            self.recovered_at_ms = Some(now_ms);
            match self.sensor.recover() {
                Ok(()) => {
                    self.ready = true;
                    self.fault = None;
                    self.geometry = None;
                    log::info!("[CAM] sensor reinitialized after a stalled stream");
                }
                Err(reason) => {
                    self.ready = false;
                    self.fault = Some(reason);
                    self.retried_at_ms = None;
                    log::warn!("[CAM] sensor did not recover from the stall: {reason}");
                }
            }
        }
        self.rearm();
        self.counters()
    }

    fn rearm(&mut self) {
        let Some(transfer) = self.transfer.take() else {
            return;
        };
        let (camera, buffer) = transfer.stop();
        self.restarts = self.restarts.saturating_add(1);
        self.advanced_at = None;
        self.finished = 0;
        self.latest = None;
        self.rearm_pending = false;
        match camera.receive(buffer) {
            Ok(transfer) => self.transfer = Some(transfer),
            Err((error, camera, buffer)) => {
                log::error!(
                    "[CAM] capture could not be re-armed, retrying from the page: {error:?}"
                );
                self.parked = Some((camera, buffer));
                self.fault = Some(START_FAULT);
                self.retried_at_ms = None;
            }
        }
    }

    /// The running totals, for a consumer that drains the capture on another core.
    pub fn counters(&self) -> CameraCounters {
        CameraCounters {
            frames: self.frames,
            repeated: self.repeated,
            restarts: self.restarts,
            finished: self.finished as u32,
        }
    }
}

impl<S: WindowReadable + SensorStart> FrameSource for Gc2145Capture<S> {
    fn advance(&mut self, now_ms: u64) -> FrameAdvance {
        let stalled_at = self.finished;
        self.poll(now_ms);
        match self.latest {
            Some(_) => FrameAdvance::Fresh,
            None if self.restarts > 0 && stalled_at >= DESCRIPTOR_COUNT => FrameAdvance::Stalled,
            None => FrameAdvance::Same,
        }
    }

    fn pause(&mut self) {
        self.gate();
        self.latest = None;
        // A part whose clock stopped resumes from wherever its sequencer froze, so the next
        // bring-up writes the window again and the readout starts at a known boundary.
        self.ready = false;
        self.geometry = None;
    }

    fn gate(&mut self) {
        // The DMA first, so the chain is not mid-frame when the clock leaves.
        if let Some(transfer) = self.transfer.take() {
            // Keeps the ring: `FrameRing::new` cannot run twice (the descriptor list is a
            // `ConstStaticCell`), so dropping it would leave `wake` no buffer to hand the chain.
            let (camera, ring) = transfer.stop();
            self.parked = Some((camera, ring));
        }
        self.advanced_at = None;
        self.finished = 0;
        self.rearm_pending = false;
        self.clock.stop();
    }

    fn wake(&mut self) {
        if self.clock.running() {
            return;
        }
        self.clock.start();
        if self.ready {
            if let Err(reason) = self.sensor.restart() {
                // The part did not leave its gated state; the page's retry runs the full
                // bring-up from the next poll.
                self.ready = false;
                self.fault = Some(reason);
                self.retried_at_ms = None;
                return;
            }
        } else {
            // `ensure_ready` retries the sensor and re-arms the ring itself.
            return;
        }
        let Some((camera, ring)) = self.parked.take() else {
            return;
        };
        match camera.receive(ring) {
            Ok(transfer) => self.transfer = Some(transfer),
            Err((error, camera, ring)) => {
                log::warn!("[CAM] the capture would not re-arm between pictures: {error:?}");
                self.parked = Some((camera, ring));
                self.fault = Some(START_FAULT);
                self.retried_at_ms = None;
            }
        }
        self.advanced_at = None;
        self.finished = 0;
        self.latest = None;
    }

    fn resume(&mut self) {
        self.clock.start();
        self.latest = None;
        let Some((camera, ring)) = self.parked.take() else {
            return;
        };
        match camera.receive(ring) {
            Ok(transfer) => self.transfer = Some(transfer),
            Err((error, camera, ring)) => {
                log::error!(
                    "[CAM] capture could not be resumed, retrying from the page: {error:?}"
                );
                self.parked = Some((camera, ring));
                self.fault = Some(START_FAULT);
                self.retried_at_ms = None;
            }
        }
    }

    fn frame(&self) -> Option<iot_core::drivers::camera::CameraFrame<'_>> {
        let index = self.latest?;
        let pixels = match self.transfer.as_ref() {
            Some(transfer) => transfer.frame(index)?,
            None => self.parked.as_ref()?.1.frame(index)?,
        };
        Some(iot_core::drivers::camera::CameraFrame {
            pixels,
            width: FRAME_WIDTH as usize,
            height: FRAME_HEIGHT as usize,
        })
    }

    fn counters(&self) -> CameraCounters {
        Gc2145Capture::counters(self)
    }

    fn geometry(&mut self) -> Option<WindowGeometry> {
        Gc2145Capture::geometry(self)
    }

    fn fault(&self) -> Option<&'static str> {
        Gc2145Capture::fault(self)
    }
}

impl<S: SelfCheck> SelfCheck for Gc2145Capture<S> {
    fn name(&self) -> &'static str {
        self.sensor.name()
    }

    fn id(&self) -> Option<Address> {
        self.sensor.id()
    }

    fn check(&mut self) -> Status {
        // The part does not answer its address while the master clock is gated, and the product
        // routes that clock only while frames are taken. This runs before the radio associates,
        // so the clock goes out for the two register reads and is gated again.
        let gated = !self.clock.running();
        if gated {
            self.clock.start();
        }
        let status = self.sensor.check();
        if gated {
            self.clock.stop();
        }
        status
    }
}

impl<S: Named> Named for Gc2145Capture<S> {
    const NAME: &'static str = S::NAME;
}
