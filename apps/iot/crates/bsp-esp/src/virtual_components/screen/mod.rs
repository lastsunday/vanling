//! The screen: the panel, the internal-SRAM strip the board gives it, and the sources that
//! fill those bytes one band at a time.

use alloc::boxed::Box;

use iot_core::drivers::camera::{CameraSnapshot, FrameOwner};
use iot_core::drivers::surface::RgbLight;
use iot_core::light::Rgb;

use crate::components::backlight::Backlight;
use crate::components::st7789::St7789;
use crate::hardware::{Address, SelfCheck, Status};
use crate::stack::main_stack_bytes;

mod camera;
mod metrics;
mod paint;
mod panel;

use self::camera::CameraFeed;
use self::metrics::Metrics;
use self::panel::Panel;

pub use self::panel::{PanelBus, panel_service};

const REPAINT_STEP: u8 = 12;

/// Rows one internal-SRAM strip holds: 24 rows is 15,360 B at 320 px, ten bands a frame.
pub const BAND_ROWS: usize = 24;

/// A paint the last step queued, drained a band at a time when the bus can take it.
pub(super) enum PendingKind {
    Page {
        color: Rgb,
    },
    CameraFrame {
        readout: CameraSnapshot,
        overlays_remote: bool,
    },
    CameraFooter {
        overwritten: bool,
    },
}

/// The frame the last paint left waiting for the bus.
pub(super) struct Pending {
    pub(super) kind: PendingKind,
    /// The ground this frame was painted over, kept so a failed write can refill. `None`
    /// for a camera frame, which has no ground.
    pub(super) color: Option<Rgb>,
}

/// ST7789 panel carrying the pages, the backlight and two internal-SRAM strips at a time.
pub struct Screen {
    instance: u8,
    panel: Panel,
    strips: [&'static mut [u8]; 2],
    band_rows: usize,
    owner: FrameOwner,
    camera: CameraFeed,
    /// Last ground the CPU painted, retained while the camera owns the buffer for footer-only
    /// repaints.
    ground: Option<Rgb>,
    metrics: Metrics,
    pending: Option<Pending>,
    /// A fill landed after the last page was drawn, so the next `repaint` has work even
    /// when the product's own gate says nothing moved.
    page_dirty: bool,
    /// Strips whose transfer the previous frame handed to the bus and has not settled yet, so
    /// the next frame's work overlaps the DMA instead of waiting for it at the end of a paint.
    in_flight: [bool; 2],
    /// Next strip a page band should use, so single-band frames alternate the two strips and
    /// never wait on the one the previous frame just handed to the bus.
    next_strip: usize,
}

impl Screen {
    /// Takes the backlight dark and keeps it there until the first frame reaches the panel.
    ///
    /// The bus comes back out because it belongs on the other core: see [`PanelBus`].
    pub fn new(
        instance: u8,
        driver: St7789,
        backlight: Backlight,
        strips: [&'static mut [u8]; 2],
    ) -> (Self, PanelBus) {
        log::info!(
            "[DISPLAY] backlight dark until the first frame; main stack {} B",
            main_stack_bytes()
        );
        let width = usize::from(driver.width());
        let height = usize::from(driver.height());
        let stride = width * 2;
        let band_len = strips[0].len();
        assert!(
            band_len > 0
                && strips.iter().all(|strip| strip.len() == band_len)
                && band_len.is_multiple_of(stride)
                && band_len / stride <= height,
            "each panel strip must hold the same whole screen rows"
        );
        let band_rows = band_len / stride;
        log::info!(
            "[DISPLAY] panel strips 2 x {band_rows} rows, {} B each, {} B total",
            band_len,
            band_len * 2
        );
        let (panel, bus) = Panel::new(driver, backlight);
        (
            Self {
                instance,
                panel,
                strips,
                band_rows,
                owner: FrameOwner::NeedsPaint,
                camera: CameraFeed::new(),
                ground: None,
                metrics: Metrics::new(),
                pending: None,
                page_dirty: true,
                in_flight: [false; 2],
                next_strip: 0,
            },
            bus,
        )
    }
}

impl RgbLight for Screen {
    fn set_rgb(&mut self, color: Rgb) -> bool {
        if !self.owner.accepts_color(color) {
            return true;
        }
        self.fill(color);
        self.page_dirty = true;
        true
    }
}

impl SelfCheck for Screen {
    fn name(&self) -> &'static str {
        self.panel.name()
    }

    fn id(&self) -> Option<Address> {
        self.panel.id()
    }

    fn check(&mut self) -> Status {
        self.panel.check()
    }
}
