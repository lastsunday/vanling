use crate::hardware;
use alloc::{boxed::Box, vec, vec::Vec};
use esp_hal::Blocking;
use esp_hal::peripherals::{Peripherals, TIMG0, WIFI};
use esp_hal::rmt::{Rmt, RmtConfig, TxConfig};
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_hal_smartled::buffer_size;

use crate::components::credentials::{self, CredentialStore};
use crate::components::flash::FlashLayout;
use crate::components::wifi;
use iot_chip_esp::ungate_radio;
use iot_core::drivers::audio::CaptureSink;
use iot_core::drivers::board::{
    Board as BoardTrait, DeviceControl, DeviceDiagnostics, HasAudio, HasCamera, HasControl,
    HasDiagnostics, HasInput, HasMotion, HasPlayback, HasRecording, HasStorage, HasSurface,
    HasWifi,
};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::input::PollEntry;
use iot_core::drivers::motion::MotionCapabilities;
use iot_core::drivers::network::SetupHost;
use iot_core::drivers::playback::UnwiredSpeaker;
use iot_core::drivers::recording::Recordings;
use iot_core::drivers::storage::{NoStorage, Storage};
use iot_core::drivers::surface::WiredSurface;
use smart_leds::RGB8;

pub use crate::components::button::PullButton;
pub use crate::components::ws2812::{RMT_FREQ_HZ, Ws2812RgbLed};

const LEDS: usize = 1;

// The driver is borrowed for the channel's whole life, and the `Board` outlives `new`.
static RMT_HANDLE: esp_hal::__macro_implementation::static_cell::StaticCell<
    Rmt<'static, Blocking>,
> = esp_hal::__macro_implementation::static_cell::StaticCell::new();

pub const SETUP_HOST: SetupHost = SetupHost::AccessPoint;

/// Board-level support for the ESP32-C6-DevKitC-1.
pub struct Board<'d> {
    /// The onboard WS2812 addressable RGB LED.
    pub light: Option<Ws2812RgbLed<'d, { buffer_size::<RGB8>(LEDS) }>>,
    /// The onboard boot button.
    pub button: Option<PullButton<'d>>,
    radio: Option<WIFI<'static>>,
    credentials: Option<Box<CredentialStore>>,
    diagnostics: Option<Box<dyn DeviceDiagnostics>>,
}

/// Completion of the chip-level wiring, handed to the application entry point.
pub type Startup<'a> = (Board<'a>, TimerGroup<'static, TIMG0<'static>>);

impl Board<'static> {
    /// Wire up the board from the chip's remaining `Peripherals`.
    pub fn new(peripherals: Peripherals) -> Result<Startup<'static>, esp_hal_smartled::Error> {
        #[allow(non_snake_case)]
        let Peripherals {
            RMT,
            RMT_CH0,
            GPIO8,
            GPIO9,
            TIMG0,
            WIFI,
            FLASH,
            TSENS,
            ..
        } = peripherals;

        let flash = FlashLayout::open(FLASH);
        let credentials = flash.as_ref().and_then(credentials::load).map(Box::new);

        let rmt = RMT_HANDLE.init(
            Rmt::new(
                RMT,
                RmtConfig::default().with_frequency(Rate::from_hz(RMT_FREQ_HZ)),
            )
            .expect("failed to initialize RMT"),
        );
        let channel = rmt
            .tx_channel(RMT_CH0, TxConfig::default())
            .expect("failed to claim RMT channel 0");
        let mut light = Ws2812RgbLed::new(channel, GPIO8, LEDS)?;
        let mut button = PullButton::new(GPIO9);
        let timg0 = TimerGroup::new(TIMG0);

        hardware::identity();
        hardware::Report::of([&mut light, &mut button]).finish();

        Ok((
            Self {
                light: Some(light),
                button: Some(button),
                radio: Some(WIFI),
                credentials,
                diagnostics: Some(Box::new(iot_chip_esp::diagnostics_sampler(TSENS))),
            },
            timg0,
        ))
    }

    /// The saved networks, for the link that keeps them.
    pub fn take_credentials(&mut self) -> Option<Box<CredentialStore>> {
        self.credentials.take()
    }
}

impl BoardTrait for Board<'static> {}

impl HasDiagnostics for Board<'static> {
    fn take_diagnostics(&mut self) -> Option<Box<dyn DeviceDiagnostics>> {
        self.diagnostics.take()
    }
}

struct ChipControl;

impl DeviceControl for ChipControl {
    fn reboot(&self) {
        iot_chip_esp::reset();
    }
}

impl HasControl for Board<'static> {
    fn take_control(&mut self) -> Box<dyn DeviceControl> {
        Box::new(ChipControl)
    }
}

impl HasSurface for Board<'static> {
    fn take_surfaces(&mut self) -> Option<Vec<WiredSurface>> {
        self.light
            .take()
            .map(|light| vec![WiredSurface::Lamp(Box::new(light))])
    }
}

impl HasInput for Board<'static> {
    fn take_input(&mut self) -> Option<Vec<PollEntry>> {
        self.button
            .take()
            .map(|button| vec![PollEntry::button_named(0, "Boot", button)])
    }
}

impl HasMotion for Board<'static> {
    fn take_motion(&mut self) -> Option<PollEntry> {
        None
    }

    fn motion_capabilities(&self) -> MotionCapabilities {
        MotionCapabilities::EMPTY
    }
}

impl HasAudio for Board<'static> {
    fn take_audio(&mut self, _sink: &'static dyn CaptureSink) -> Option<PollEntry> {
        None
    }
}

impl HasPlayback for Board<'static> {
    type Speaker = UnwiredSpeaker;

    fn take_playback(&mut self) -> Option<Box<Self::Speaker>> {
        None
    }
}

impl HasCamera for Board<'static> {
    fn take_camera(&mut self) -> Option<Box<dyn FrameSource + Send>> {
        None
    }
}

impl HasRecording for Board<'static> {
    fn take_recordings(&mut self) -> Option<Box<dyn Recordings>> {
        None
    }
}

impl HasStorage for Board<'static> {
    fn supports_files(&self) -> bool {
        false
    }

    fn take_storage(&mut self) -> Box<dyn Storage> {
        Box::new(NoStorage)
    }
}

impl HasWifi for Board<'static> {
    type Station = wifi::EspStation;

    fn take_wifi(&mut self) -> Option<Box<Self::Station>> {
        ungate_radio();
        self.radio.take().and_then(wifi::start)
    }
}
