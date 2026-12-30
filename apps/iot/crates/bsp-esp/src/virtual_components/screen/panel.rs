//! The glass: one controller, one backlight, and the write that reaches them. The controller does
//! not run on the coordinator's core: its transfer is a blocking DMA call that holds whatever
//! executor it runs on for the frame's ~16 ms, so the coordinator posts and awaits instead.

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use esp_hal::spi::Error;

use crate::components::backlight::Backlight;
use crate::components::st7789::{St7789, Wire};
use crate::hardware::{SelfCheck, Status};
use iot_core::drivers::surface::FrameDamage;

/// The band the coordinator has just finished painting, handed over without a borrow.
struct Ticket {
    slot: u8,
    ptr: *const u8,
    len: usize,
    /// First screen row this band covers.
    band_top: u16,
    /// Which pixels changed; the bus ships only these.
    damage: FrameDamage,
}

// SAFETY: the bytes are the `'static` strip arena the screen draws into, and the handshake is
// strict: each strip has at most one ticket in flight and [`Panel::wait`] for its slot returns
// before the coordinator writes that strip again, so the bus only reads pixels nobody overwrites.
unsafe impl Send for Ticket {}

static REQUESTS: Channel<CriticalSectionRawMutex, Ticket, 2> = Channel::new();

static SHIPPED_0: Signal<CriticalSectionRawMutex, Result<Wire, Error>> = Signal::new();
static SHIPPED_1: Signal<CriticalSectionRawMutex, Result<Wire, Error>> = Signal::new();

/// The controller's half: it owns the bus and answers bands in request order.
pub struct PanelBus {
    driver: St7789,
}

impl PanelBus {
    /// Answers bands for the rest of the boot; each ticket names the strip slot it reads.
    pub async fn run(mut self) -> ! {
        loop {
            let ticket = REQUESTS.receive().await;
            // SAFETY: `Ticket`'s own — the bytes outlive the transfer, and the coordinator
            // does not write that slot until its completion signal answers.
            let frame = unsafe { core::slice::from_raw_parts(ticket.ptr, ticket.len) };
            let result = self
                .driver
                .write_band(frame, ticket.band_top, ticket.damage)
                .await;
            match ticket.slot {
                0 => SHIPPED_0.signal(result),
                _ => SHIPPED_1.signal(result),
            }
        }
    }
}

pub(super) struct Panel {
    width: u16,
    height: u16,
    backlight: Backlight,
    ceiling: u8,
    requested: u8,
    lit: bool,
}

impl Panel {
    pub(super) fn new(driver: St7789, backlight: Backlight) -> (Self, PanelBus) {
        let (width, height) = (driver.width(), driver.height());
        (
            Self {
                width,
                height,
                backlight,
                ceiling: 100,
                requested: 0,
                lit: false,
            },
            PanelBus { driver },
        )
    }

    pub(super) fn width(&self) -> u16 {
        self.width
    }

    pub(super) fn height(&self) -> u16 {
        self.height
    }

    pub(super) async fn submit(
        &mut self,
        slot: usize,
        frame: &[u8],
        band_top: usize,
        rows: usize,
        damage: FrameDamage,
    ) {
        debug_assert!(slot < 2);
        debug_assert!(frame.len() >= usize::from(self.width) * rows * 2);
        REQUESTS
            .send(Ticket {
                slot: slot as u8,
                ptr: frame.as_ptr(),
                len: usize::from(self.width) * rows * 2,
                band_top: band_top as u16,
                damage,
            })
            .await;
    }

    pub(super) async fn wait(&mut self, slot: usize) -> Result<Wire, Error> {
        match slot {
            0 => SHIPPED_0.wait().await,
            _ => SHIPPED_1.wait().await,
        }
    }

    pub(super) async fn write(
        &mut self,
        frame: &[u8],
        band_top: usize,
        rows: usize,
        damage: FrameDamage,
    ) -> Result<Wire, Error> {
        self.submit(0, frame, band_top, rows, damage).await;
        self.wait(0).await
    }

    pub(super) fn set_backlight(&mut self, level_pct: u8) {
        self.requested = level_pct.min(100);
        if self.lit {
            self.backlight
                .set_level_pct(self.requested.min(self.ceiling));
        }
    }

    pub(super) fn set_ceiling(&mut self, level_pct: u8) {
        self.ceiling = level_pct.min(100);
        if self.lit {
            self.backlight
                .set_level_pct(self.requested.min(self.ceiling));
        }
    }

    pub(super) fn note_frame_shipped(&mut self) {
        if !self.lit {
            self.lit = true;
            self.backlight
                .set_level_pct(self.requested.min(self.ceiling));
        }
    }
}

impl SelfCheck for Panel {
    fn name(&self) -> &'static str {
        "panel"
    }

    fn check(&mut self) -> Status {
        Status::declared()
    }
}

/// The bus's task, for the core whose time the transfer should cost.
#[embassy_executor::task]
pub async fn panel_service(bus: PanelBus) -> ! {
    bus.run().await
}
