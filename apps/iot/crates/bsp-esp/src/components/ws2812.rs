use esp_hal::Blocking;
use esp_hal::gpio::interconnect::PeripheralOutput;
use esp_hal::rmt::TxChannel;
use esp_hal_smartled::{RmtSmartLeds, WS2812_TIMING, color_order};
use iot_core::drivers::surface::RgbLight;
use iot_core::light::Rgb;
use smart_leds::{RGB8, SmartLedsWrite};

use crate::hardware::{SelfCheck, Status};

/// RMT base clock the WS2812 timing table is calibrated against; the RMT peripheral on the
/// board must be initialized at the same frequency.
pub const RMT_FREQ_HZ: u32 = 80_000_000;

/// WS2812 addressable RGB LED strip.
pub struct Ws2812RgbLed<'d, const BUFFER_SIZE: usize> {
    driver: RmtSmartLeds<'d, BUFFER_SIZE, Blocking, RGB8, color_order::Grb>,
    led_count: usize,
    /// Whether the last write failed, so one broken strip logs once instead of every frame.
    faulted: bool,
}

impl<'d, const BUFFER_SIZE: usize> Ws2812RgbLed<'d, BUFFER_SIZE> {
    pub fn new<P>(
        channel: TxChannel<'d, Blocking>,
        pin: P,
        led_count: usize,
    ) -> Result<Self, esp_hal_smartled::Error>
    where
        P: PeripheralOutput<'d>,
    {
        let driver = RmtSmartLeds::new(WS2812_TIMING, channel, pin)?;
        Ok(Self {
            driver,
            led_count,
            faulted: false,
        })
    }
}

impl<const BUFFER_SIZE: usize> RgbLight for Ws2812RgbLed<'_, BUFFER_SIZE> {
    fn set_rgb(&mut self, color: Rgb) -> bool {
        let data = RGB8::new(color.0, color.1, color.2);
        let strip = core::iter::repeat_n(data, self.led_count);
        match self.driver.write(strip) {
            Ok(()) => {
                self.faulted = false;
                true
            }
            Err(error) => {
                // This is the C6's only surface and runs per frame: a panic here would reset
                // the part, and a line per frame would bury the reason. One line per outage.
                if !self.faulted {
                    self.faulted = true;
                    log::warn!("[RGB] the strip did not take a frame: {error:?}");
                }
                false
            }
        }
    }
}

impl<const BUFFER_SIZE: usize> SelfCheck for Ws2812RgbLed<'_, BUFFER_SIZE> {
    fn name(&self) -> &'static str {
        "rgb-led"
    }

    fn check(&mut self) -> Status {
        Status::declared()
    }
}
