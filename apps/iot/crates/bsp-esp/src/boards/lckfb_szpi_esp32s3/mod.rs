use crate::hardware;
use alloc::{boxed::Box, vec, vec::Vec};
use core::cell::RefCell;
use embassy_embedded_hal::shared_bus::I2cDeviceError;
use embassy_embedded_hal::shared_bus::blocking::i2c::I2cDevice;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embedded_hal::spi::SpiBus;
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::dma::DmaBufError;
use esp_hal::gpio::{DriveMode, DriveStrength, Level, Output, OutputConfig};
use esp_hal::i2c::master as i2c_master;
use esp_hal::i2s::master as i2s_master;
use esp_hal::i2s::master::I2sTx;
use esp_hal::lcd_cam::cam::ConfigError as CameraConfigError;
use esp_hal::ledc::channel as ledc_channel;
use esp_hal::ledc::channel::ChannelIFace as _;
use esp_hal::ledc::timer as ledc_timer;
use esp_hal::ledc::timer::TimerIFace as _;
use esp_hal::ledc::{LSGlobalClkSource, Ledc, LowSpeed};
use esp_hal::peripherals::{
    CPU_CTRL, DMA_CH0, DMA_CH1, FROM_CPU_INTR2, GPIO0, GPIO1, GPIO2, GPIO12, GPIO13, GPIO14,
    GPIO38, GPIO39, GPIO40, GPIO41, GPIO42, GPIO45, I2C0, I2S0, LEDC, Peripherals, SPI3, TIMG0,
    WIFI,
};
use esp_hal::spi::Error as SpiError;
use esp_hal::spi::master as spi_master;
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::{dma_rx_buffer, dma_tx_buffer};
use iot_chip_esp::ungate_radio;
use iot_core::config::MotionConfig;
use iot_core::demand::DemandKey;
use iot_core::drivers::audio::{AudioInput, CAPTURE_MS, CaptureSink};
use iot_core::drivers::board::Board as BoardTrait;
use iot_core::drivers::board::{
    DeviceControl, DeviceDiagnostics, HasAudio, HasCamera, HasControl, HasDiagnostics, HasInput,
    HasMotion, HasPlayback, HasRecording, HasStorage, HasSurface, HasWifi,
};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::input::{PassThrough, PollEntry, TOUCH_SCAN_MS};
use iot_core::drivers::media::{BudgetTable, MediaBudgets, StreamBudget};
use iot_core::drivers::motion::{MOTION_SCAN_MS, MotionCapabilities, MotionInput};
use iot_core::drivers::network::SetupHost;
use iot_core::drivers::playback::SilentOutput;
use iot_core::drivers::recording::Recordings;
use iot_core::drivers::storage::{NoStorage, Storage};
use iot_core::drivers::surface::WiredSurface;
use iot_core::ui::panel::{PANEL_COLUMNS, PANEL_ROWS};

use crate::components::backlight::Backlight;
pub use crate::components::button::PullButton;
use crate::components::credentials::{self, CredentialStore};
use crate::components::es7210::{ES7210_I2C_ADDR, Es7210};
use crate::components::es8311::{ES8311_I2C_ADDR, ES8311_I2C_ADDR_ALT, Es8311, StartableCodec};
use crate::components::flash::FlashLayout;
use crate::components::ft6336::{self, FT6336_I2C_ADDR, Ft6336};
use crate::components::pca9557::Pca9557;
use crate::components::qmi8658::{
    MOTION_CAPABILITIES, QMI8658_I2C_ADDR, Qmi8658, RecoverableQmi, SUPPORTED_CONFIGS,
};
use crate::components::recordings::{self, RecordingStore};
use crate::components::sdcard::SdCard;
use crate::components::st7789::{SPI_FREQ_HZ, SPI_MODE, St7789, St7789Error};
use crate::components::wifi;
use crate::virtual_components::EchoCapture;
use crate::virtual_components::Es7210Rx;
use crate::virtual_components::audio as capture;
use crate::virtual_components::audio_out as playback;
use crate::virtual_components::reference;
use crate::virtual_components::screen::BAND_ROWS;
pub use crate::virtual_components::{PanelBus, Screen, panel_service};

mod camera;
#[cfg(feature = "sensors")]
mod sensors;

use camera::frame_arena;
#[cfg(feature = "sensors")]
pub use sensors::{
    CivilDateTime, MAX_SENSORS, SensorKind, SensorReading, SensorReadings, SensorSet, SensorState,
};

const PCA9557_I2C_ADDR: u8 = 0x19;
const LCD_CS_BIT: u8 = 1 << 0;
const DVP_PWDN_BIT: u8 = 1 << 2;
const PA_EN_PIN: u8 = 1;

const LCD_WIDTH: u16 = 320;
const LCD_HEIGHT: u16 = 240;

const _: () = assert!(
    LCD_WIDTH as usize == PANEL_COLUMNS && LCD_HEIGHT as usize == PANEL_ROWS,
    "the panel this board mounts is not the shape the overlay layout is written for"
);

const PCA9557_RETRY_ATTEMPTS: u8 = 5;
const PCA9557_RETRY_MS: u32 = 20;
const MOTION_RETRY_ATTEMPTS: u8 = 3;
const MOTION_RETRY_MS: u32 = 10;
const CODEC_RETRY_ATTEMPTS: u8 = 3;
const CODEC_RETRY_MS: u32 = 20;
// The panel's writes are internal-DRAM slices, so the copy buffers never see them; the exception
// is a promoted constant (`&[0x01]` parked in `.rodata`, out of DMA reach). Those are command
// arguments, and 64 B is more than the longest; anything larger is chunked.
const SPI_COPY_BUF_BYTES: usize = 64;
const BACKLIGHT_PWM_HZ: u32 = 5_000;

/// S3's per-tier device-stream and browser-upload ceilings, calibrated on the final build:
/// its encoder and decoder each spend ~90-110 ms per 320x240 JPEG and a frame is ~4-8 KB,
/// so the work axis keeps even the top finite tier near the 2 fps that measured stable.
const S3_BUDGETS: MediaBudgets = MediaBudgets {
    device: BudgetTable {
        low: StreamBudget {
            bytes_per_second: 5_000,
            work_ms_per_second: 60,
        },
        medium: StreamBudget {
            bytes_per_second: 10_000,
            work_ms_per_second: 120,
        },
        high: StreamBudget {
            bytes_per_second: 18_000,
            work_ms_per_second: 200,
        },
    },
    upload: BudgetTable {
        low: StreamBudget {
            bytes_per_second: 4_000,
            work_ms_per_second: 50,
        },
        medium: StreamBudget {
            bytes_per_second: 8_000,
            work_ms_per_second: 100,
        },
        high: StreamBudget {
            bytes_per_second: 16_000,
            work_ms_per_second: 200,
        },
    },
};

// Every part on this bus (PCA9557, FT6336, QMI8658, ES7210, ES8311) is rated for
// fast mode; esp-hal's default is 100 kHz, and the touch, motion and button polls
// run off this clock on the same executor that paints the panel.
#[cfg(not(feature = "sensors"))]
const I2C_FREQ_HZ: u32 = 400_000;
/// The sensor-capable product shares this bus with PCF8591, which is standard-mode only.
#[cfg(feature = "sensors")]
const I2C_FREQ_HZ: u32 = 100_000;

static BACKLIGHT_TIMER: esp_hal::__macro_implementation::static_cell::StaticCell<
    ledc_timer::Timer<'static, LowSpeed>,
> = esp_hal::__macro_implementation::static_cell::StaticCell::new();

static I2C_BUS: esp_hal::__macro_implementation::static_cell::StaticCell<SharedI2cBus> =
    esp_hal::__macro_implementation::static_cell::StaticCell::new();

/// Two internal-SRAM strips the panel paints and ships a band at a time, ping-ponged.
#[repr(C, align(32))]
struct PanelStrip([u8; LCD_WIDTH as usize * 2 * BAND_ROWS]);

static mut PANEL_STRIP_A: PanelStrip = PanelStrip([0; LCD_WIDTH as usize * 2 * BAND_ROWS]);
static mut PANEL_STRIP_B: PanelStrip = PanelStrip([0; LCD_WIDTH as usize * 2 * BAND_ROWS]);

fn panel_strips() -> [&'static mut [u8]; 2] {
    // SAFETY: both strips are private statics named nowhere else; the screen owns them for the
    // life of the firmware.
    unsafe {
        [
            &mut (*core::ptr::addr_of_mut!(PANEL_STRIP_A)).0,
            &mut (*core::ptr::addr_of_mut!(PANEL_STRIP_B)).0,
        ]
    }
}

type SharedI2cBus = Mutex<CriticalSectionRawMutex, RefCell<i2c_master::I2c<'static, Blocking>>>;

pub type SharedI2cDevice =
    I2cDevice<'static, CriticalSectionRawMutex, i2c_master::I2c<'static, Blocking>>;

/// Board bring-up failure, aggregating every peripheral error source.
#[derive(Debug)]
pub enum BoardError {
    I2cConfig(i2c_master::ConfigError),
    CameraConfig(CameraConfigError),
    I2c(I2cDeviceError<i2c_master::Error>),
    SpiConfig(spi_master::ConfigError),
    Spi(SpiError),
    Dma(DmaBufError),
    DisplayConfig,
    LedcTimer(ledc_timer::Error),
    LedcChannel(ledc_channel::Error),
    I2sConfig(i2s_master::ConfigError),
    I2sStart(i2s_master::Error),
}

impl From<St7789Error> for BoardError {
    fn from(e: St7789Error) -> Self {
        match e {
            St7789Error::Spi(e) => BoardError::Spi(e),
            St7789Error::Config => BoardError::DisplayConfig,
        }
    }
}

impl From<I2cDeviceError<i2c_master::Error>> for BoardError {
    fn from(e: I2cDeviceError<i2c_master::Error>) -> Self {
        BoardError::I2c(e)
    }
}

impl From<DmaBufError> for BoardError {
    fn from(e: DmaBufError) -> Self {
        BoardError::Dma(e)
    }
}

fn panel_spi(
    spi3: SPI3<'static>,
    dma_ch0: DMA_CH0<'static>,
    sck: GPIO41<'static>,
    mosi: GPIO40<'static>,
    dc: GPIO39<'static>,
) -> Result<(spi_master::SpiDma<'static, Blocking>, Output<'static>), BoardError> {
    let mut spi = spi_master::Spi::new(
        spi3,
        spi_master::Config::default()
            .with_frequency(Rate::from_hz(SPI_FREQ_HZ))
            .with_mode(SPI_MODE),
    )
    .map_err(BoardError::SpiConfig)?
    .with_sck(sck)
    .with_mosi(mosi)
    .with_dma(dma_ch0)
    .with_buffers(
        dma_rx_buffer!(SPI_COPY_BUF_BYTES)?,
        dma_tx_buffer!(SPI_COPY_BUF_BYTES)?,
    );
    let dc = Output::new(dc, Level::Low, OutputConfig::default());
    SpiBus::write(&mut spi, &[0x01]).map_err(BoardError::Spi)?;
    Ok((spi, dc))
}

fn panel_backlight(
    ledc_peripheral: LEDC<'static>,
    channel_pin: GPIO42<'static>,
) -> Result<Backlight, BoardError> {
    let mut ledc = Ledc::new(ledc_peripheral);
    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let timer = BACKLIGHT_TIMER.init(ledc.timer::<LowSpeed>(ledc_timer::Number::Timer0));
    timer
        .configure(ledc_timer::config::Config {
            duty: ledc_timer::config::Duty::Duty10Bit,
            clock_source: ledc_timer::LSClockSource::APBClk,
            frequency: Rate::from_hz(BACKLIGHT_PWM_HZ),
        })
        .map_err(BoardError::LedcTimer)?;
    let mut channel = ledc.channel::<LowSpeed>(ledc_channel::Number::Channel0, channel_pin);
    channel
        .configure(ledc_channel::config::Config {
            timer: &*timer,
            duty_pct: 0,
            drive_mode: DriveMode::PushPull,
        })
        .map_err(BoardError::LedcChannel)?;
    Ok(Backlight::new(channel))
}

fn retry<E>(
    attempts: u8,
    delay_ms: u32,
    delay: &mut Delay,
    mut op: impl FnMut(&mut Delay) -> Result<(), E>,
) -> Option<E> {
    let mut last = None;
    for attempt in 0..attempts {
        match op(delay) {
            Ok(()) => return None,
            Err(error) => {
                last = Some(error);
                if attempt + 1 < attempts {
                    delay.delay_millis(delay_ms);
                }
            }
        }
    }
    last
}

fn i2c_config() -> i2c_master::Config {
    i2c_master::Config::default().with_frequency(Rate::from_hz(I2C_FREQ_HZ))
}

fn bring_up_i2c(
    i2c: i2c_master::I2c<'static, Blocking>,
) -> Result<(&'static SharedI2cBus, Pca9557<SharedI2cDevice>), BoardError> {
    let bus = I2C_BUS.init(Mutex::new(RefCell::new(i2c)));
    let mut pca9557 = Pca9557::new(I2cDevice::new(bus), PCA9557_I2C_ADDR);
    let mut delay = Delay::new();
    match retry(PCA9557_RETRY_ATTEMPTS, PCA9557_RETRY_MS, &mut delay, |_| {
        pca9557.init(LCD_CS_BIT | DVP_PWDN_BIT, 0xf8)
    }) {
        Some(error) => Err(BoardError::I2c(error)),
        None => Ok((bus, pca9557)),
    }
}

fn open_i2c(
    i2c0: I2C0<'static>,
    sda: GPIO1<'static>,
    scl: GPIO2<'static>,
) -> Result<(&'static SharedI2cBus, Pca9557<SharedI2cDevice>), BoardError> {
    bring_up_i2c(
        i2c_master::I2c::new(i2c0, i2c_config())
            .map_err(BoardError::I2cConfig)?
            .with_sda(sda)
            .with_scl(scl),
    )
}

/// Arms the transmit stream and the mute latch. Both audio paths end here; the caller owns
/// the codec probe and the amplifier enable that says whether there is anything to drive.
fn start_speaker(
    tx: I2sTx<'static, Blocking>,
    codec: Es8311<SharedI2cDevice>,
    reference: &'static reference::Shared<{ playback::REFERENCE_SAMPLES }>,
) -> BoardSpeaker {
    match playback::Es8311Tx::new(tx, codec, reference::Writer::new(reference)) {
        Ok(speaker) => playback::BoardSpeaker::Codec(Box::new(speaker)),
        Err(error) => {
            log::error!("[PLAY] stream would not start: {error:?}");
            playback::BoardSpeaker::Silent(SilentOutput::new("the output stream would not start"))
        }
    }
}

/// Wraps the panel driver in its screen and hands back the bus it moves to the other core.
fn new_screen(
    block_spi: spi_master::SpiDma<'static, Blocking>,
    dc: Output<'static>,
    backlight: Backlight,
) -> Result<(Box<Screen>, PanelBus), BoardError> {
    let panel = St7789::new(block_spi, dc, LCD_WIDTH, LCD_HEIGHT)?;
    iot_core::drivers::media::set_budgets(S3_BUDGETS);
    let (screen, panel_bus) = Screen::new(0, panel, backlight, panel_strips());
    Ok((Box::new(screen), panel_bus))
}

/// Builds the button, touch and motion parts and tries the motion bring-up once here.
fn new_inputs(
    bus: &'static SharedI2cBus,
    button_pin: GPIO0<'static>,
    delay: &mut Delay,
) -> (
    PullButton<'static>,
    Ft6336<SharedI2cDevice>,
    Qmi8658<SharedI2cDevice>,
) {
    let button = PullButton::new(button_pin);
    let touch = Ft6336::new(
        I2cDevice::new(bus),
        FT6336_I2C_ADDR,
        ft6336::LANDSCAPE_MAP,
        LCD_WIDTH,
        LCD_HEIGHT,
    );
    let mut motion = Qmi8658::new(I2cDevice::new(bus), QMI8658_I2C_ADDR);
    if let Some(error) = retry(MOTION_RETRY_ATTEMPTS, MOTION_RETRY_MS, delay, |delay| {
        motion.init(delay)
    }) {
        log::warn!("[MOTION] QMI8658 init deferred, retrying from the first poll: {error:?}");
    }
    (button, touch, motion)
}

/// Attempts the capture codec once; a part that did not answer retries from the first poll.
fn init_capture_codec(es7210: &mut Es7210<SharedI2cDevice>, delay: &mut Delay) {
    if let Some(error) = retry(CODEC_RETRY_ATTEMPTS, CODEC_RETRY_MS, delay, |_| {
        es7210.init()
    }) {
        log::warn!("[AUDIO] ES7210 deferred, retrying from the first poll: {error:?}");
    }
}

/// The I²S pins the codec clock and both data lanes land on.
struct AudioPins {
    i2s0: I2S0<'static>,
    dma_ch1: DMA_CH1<'static>,
    mclk: GPIO38<'static>,
    bclk: GPIO14<'static>,
    ws: GPIO13<'static>,
    dout: GPIO45<'static>,
    din: GPIO12<'static>,
}

/// Wires both audio directions to the one reference cell they share and enables the amplifier.
fn new_audio(
    pins: AudioPins,
    pca9557: &mut Pca9557<SharedI2cDevice>,
    es7210: Es7210<SharedI2cDevice>,
    speaker_codec: Es8311<SharedI2cDevice>,
) -> Result<(Option<Box<BoardAudio>>, Option<BoardSpeaker>), BoardError> {
    let i2s = i2s_master::I2s::new(pins.i2s0, pins.dma_ch1, playback::shared_tdm_config())
        .map_err(BoardError::I2sConfig)?
        .with_mclk(pins.mclk);
    let tx = i2s
        .i2s_tx
        .with_bclk(pins.bclk)
        .with_ws(pins.ws)
        .with_dout(pins.dout)
        .build();
    let rx = i2s.i2s_rx.with_din(pins.din).build();
    // One cell both audio paths reach: the speaker fills it and the microphone reads it. Made
    // here because this is the only place both drivers are visible — see
    // `virtual_components::reference` for why it has to be shared.
    let reference = reference::share::<{ playback::REFERENCE_SAMPLES }>();
    let transfer = rx
        .read(capture::stream())
        .map_err(|(error, _, _)| BoardError::I2sStart(error))?;
    let audio = Some(Box::new(Es7210Rx::new(
        transfer,
        es7210,
        reference::Side::wired(reference),
    )));
    pca9557.set_output_bit(PA_EN_PIN, true)?;
    let speaker = Some(start_speaker(tx, speaker_codec, reference));
    Ok((audio, speaker))
}

fn startup(
    board: Board<'static>,
    timg0: TIMG0<'static>,
    intr2: FROM_CPU_INTR2<'static>,
    panel: Option<PanelBoot<'static>>,
) -> Startup<'static> {
    (board, TimerGroup::new(timg0), intr2, panel)
}

/// Brings the codec up, and hands it back either way: a part that did not answer keeps its
/// page, and the first tap is the retry. The boot attempts are bounded so a broken part does
/// not hold the panel at boot.
fn probe_es8311(bus: &'static SharedI2cBus) -> Es8311<SharedI2cDevice> {
    let mut codec =
        Es8311::with_alternate(I2cDevice::new(bus), ES8311_I2C_ADDR, ES8311_I2C_ADDR_ALT);
    let mut delay = Delay::new();
    if let Some(reason) = retry(3, 20, &mut delay, |_| codec.ensure_started()) {
        log::warn!("[PLAY] ES8311 deferred, retrying on the first tap: {reason}");
    }
    codec
}

/// The host this board opens setup mode on: it has a panel, so the page is where a person
/// configures it.
pub const SETUP_HOST: SetupHost = SetupHost::Panel;

type BoardAudio = Es7210Rx<Es7210<SharedI2cDevice>, { playback::REFERENCE_SAMPLES }>;
type BoardSpeaker = playback::BoardSpeaker<Es8311<SharedI2cDevice>>;

/// Board-level support for the LCKFB SZPI ESP32-S3 display board.
pub struct Board<'d> {
    screen: Option<Box<Screen>>,
    button: Option<PullButton<'d>>,
    touch: Option<Ft6336<SharedI2cDevice>>,
    motion: Option<Qmi8658<SharedI2cDevice>>,
    audio: Option<Box<BoardAudio>>,
    speaker: Option<BoardSpeaker>,
    camera: Option<Box<dyn FrameSource + Send>>,
    radio: Option<WIFI<'static>>,
    credentials: Option<Box<CredentialStore>>,
    recordings: Option<Box<RecordingStore>>,
    storage: Option<Box<dyn Storage>>,
    diagnostics: Option<Box<dyn DeviceDiagnostics>>,
    #[cfg(feature = "sensors")]
    sensors: Option<SensorSet>,
}

/// Completion of the chip-level wiring, handed to the application entry point: the board,
/// the scheduler's timer and tick, the feed's executor interrupt, and — when this build wires
/// a screen — the panel's bus with the second core it runs on.
pub type Startup<'a> = (
    Board<'a>,
    TimerGroup<'static, TIMG0<'static>>,
    FROM_CPU_INTR2<'static>,
    Option<PanelBoot<'a>>,
);

/// What the panel needs to leave the coordinator's core: the bus, and the boot of the core
/// that answers it.
pub struct PanelBoot<'a> {
    pub bus: PanelBus,
    pub cpu_control: CPU_CTRL<'a>,
}

impl Board<'static> {
    pub fn new(peripherals: Peripherals) -> Result<Startup<'static>, BoardError> {
        #[allow(non_snake_case)]
        let Peripherals {
            I2C0,
            I2S0,
            SPI3,
            LEDC,
            GPIO1,
            GPIO2,
            GPIO12,
            GPIO13,
            GPIO14,
            GPIO38,
            GPIO39,
            GPIO40,
            GPIO41,
            GPIO42,
            GPIO45,
            GPIO0,
            TIMG0,
            FROM_CPU_INTR2,
            CPU_CTRL,
            DMA_CH0,
            DMA_CH1,
            LCD_CAM,
            DMA_CH2,
            GPIO3,
            GPIO4,
            GPIO5,
            GPIO6,
            GPIO7,
            GPIO8,
            GPIO9,
            GPIO15,
            GPIO16,
            GPIO17,
            GPIO18,
            GPIO46,
            WIFI,
            FLASH,
            TSENS,
            SDHOST,
            GPIO47,
            GPIO48,
            GPIO21,
            ..
        } = peripherals;

        let flash = FlashLayout::open(FLASH);
        let credentials = flash.as_ref().and_then(credentials::load).map(Box::new);
        let recordings = flash.as_ref().and_then(recordings::load).map(Box::new);

        let mut backlight = panel_backlight(LEDC, GPIO42)?;
        backlight.set_level_pct(0);

        let (bus, mut pca9557) = open_i2c(I2C0, GPIO1, GPIO2)?;
        let mut delay = Delay::new();

        let (block_spi, dc) = panel_spi(SPI3, DMA_CH0, GPIO41, GPIO40, GPIO39)?;

        let (dvp_peripheral, clock) = Board::new_dvp(camera::CameraPins {
            LCD_CAM,
            DMA_CH2,
            GPIO3,
            GPIO4,
            GPIO5,
            GPIO6,
            GPIO7,
            GPIO8,
            GPIO9,
            GPIO15,
            GPIO16,
            GPIO17,
            GPIO18,
            GPIO46,
        })?;

        pca9557.set_output(DVP_PWDN_BIT)?;

        let (mut screen, panel_bus) = new_screen(block_spi, dc, backlight)?;
        let mut camera = Some(Board::new_camera(
            &mut pca9557,
            bus,
            dvp_peripheral,
            clock,
            &mut frame_arena().0,
        ));
        let (mut button, mut touch, mut motion) = new_inputs(bus, GPIO0, &mut delay);

        let mut es7210 = Es7210::new(I2cDevice::new(bus), ES7210_I2C_ADDR);
        init_capture_codec(&mut es7210, &mut delay);

        let speaker_codec = probe_es8311(bus);

        // The product always wires one codec clock pair; the probe decides only whether the
        // codec is answering, not which I2S direction exists. A part that failed its probe
        // still gets its stream, so the first tap can retry it.
        let (mut audio, mut speaker) = new_audio(
            AudioPins {
                i2s0: I2S0,
                dma_ch1: DMA_CH1,
                mclk: GPIO38,
                bclk: GPIO14,
                ws: GPIO13,
                dout: GPIO45,
                din: GPIO12,
            },
            &mut pca9557,
            es7210,
            speaker_codec,
        )?;

        hardware::identity();
        hardware::Report::of([&mut *screen, &mut button, &mut touch, &mut motion])
            .include(audio.as_deref_mut())
            .include(speaker.as_mut())
            .include(camera.as_mut())
            .finish();

        Ok(startup(
            Self {
                screen: Some(screen),
                button: Some(button),
                touch: Some(touch),
                motion: Some(motion),
                audio,
                speaker,
                camera: camera.map(|camera| Box::new(camera) as Box<dyn FrameSource + Send>),
                radio: Some(WIFI),
                credentials,
                recordings,
                storage: Some(Box::new(SdCard::new(SDHOST, GPIO47, GPIO48, GPIO21))),
                diagnostics: Some(Box::new(iot_chip_esp::diagnostics_sampler(TSENS))),
                #[cfg(feature = "sensors")]
                sensors: Some(sensors::attach(bus)),
            },
            TIMG0,
            FROM_CPU_INTR2,
            Some(PanelBoot {
                bus: panel_bus,
                cpu_control: CPU_CTRL,
            }),
        ))
    }

    pub fn new_motion_only(peripherals: Peripherals) -> Result<Startup<'static>, BoardError> {
        #[allow(non_snake_case)]
        let Peripherals {
            I2C0,
            GPIO1,
            GPIO2,
            TIMG0,
            FROM_CPU_INTR2,
            TSENS,
            ..
        } = peripherals;

        let (bus, _pca9557) = open_i2c(I2C0, GPIO1, GPIO2)?;

        let motion = Qmi8658::new(I2cDevice::new(bus), QMI8658_I2C_ADDR);

        Ok(startup(
            Self {
                screen: None,
                button: None,
                touch: None,
                motion: Some(motion),
                audio: None,
                speaker: None,
                camera: None,
                radio: None,
                credentials: None,
                recordings: None,
                storage: None,
                diagnostics: Some(Box::new(iot_chip_esp::diagnostics_sampler(TSENS))),
                #[cfg(feature = "sensors")]
                sensors: None,
            },
            TIMG0,
            FROM_CPU_INTR2,
            None,
        ))
    }

    pub fn new_audio_only(peripherals: Peripherals) -> Result<Startup<'static>, BoardError> {
        #[allow(non_snake_case)]
        let Peripherals {
            I2C0,
            I2S0,
            GPIO1,
            GPIO2,
            GPIO13,
            GPIO14,
            GPIO38,
            GPIO45,
            TIMG0,
            FROM_CPU_INTR2,
            DMA_CH1,
            TSENS,
            ..
        } = peripherals;

        let (bus, mut pca9557) = open_i2c(I2C0, GPIO1, GPIO2)?;

        let speaker_codec = probe_es8311(bus);

        pca9557.set_output_bit(PA_EN_PIN, true)?;
        let i2s = i2s_master::I2s::new(I2S0, DMA_CH1, playback::shared_tdm_config())
            .map_err(BoardError::I2sConfig)?
            .with_mclk(GPIO38);
        let tx = i2s
            .i2s_tx
            .with_bclk(GPIO14)
            .with_ws(GPIO13)
            .with_dout(GPIO45)
            .build();
        let speaker = Some(start_speaker(
            tx,
            speaker_codec,
            reference::share::<{ playback::REFERENCE_SAMPLES }>(),
        ));

        Ok(startup(
            Self {
                screen: None,
                button: None,
                touch: None,
                motion: None,
                audio: None,
                speaker,
                camera: None,
                radio: None,
                credentials: None,
                recordings: None,
                storage: None,
                diagnostics: Some(Box::new(iot_chip_esp::diagnostics_sampler(TSENS))),
                #[cfg(feature = "sensors")]
                sensors: None,
            },
            TIMG0,
            FROM_CPU_INTR2,
            None,
        ))
    }

    #[cfg(feature = "sensors")]
    pub fn new_sensor_only(peripherals: Peripherals) -> Result<Startup<'static>, BoardError> {
        #[allow(non_snake_case)]
        let Peripherals {
            I2C0,
            GPIO1,
            GPIO2,
            TIMG0,
            FROM_CPU_INTR2,
            TSENS,
            ..
        } = peripherals;

        let mut sensors = sensors::bring_up(I2C0, GPIO1, GPIO2)?;
        hardware::identity();
        sensors.report();

        Ok(startup(
            Self {
                screen: None,
                button: None,
                touch: None,
                motion: None,
                audio: None,
                speaker: None,
                camera: None,
                radio: None,
                credentials: None,
                recordings: None,
                storage: None,
                diagnostics: Some(Box::new(iot_chip_esp::diagnostics_sampler(TSENS))),
                sensors: Some(sensors),
            },
            TIMG0,
            FROM_CPU_INTR2,
            None,
        ))
    }
}

impl Board<'static> {
    /// The IMU driver itself, for a probe that walks configurations.
    pub fn take_motion_driver(&mut self) -> Option<Qmi8658<SharedI2cDevice>> {
        self.motion.take()
    }

    #[cfg(feature = "sensors")]
    pub fn take_sensors(&mut self) -> Option<SensorSet> {
        self.sensors.take()
    }

    /// The saved networks, for the link that keeps them.
    pub fn take_credentials(&mut self) -> Option<Box<CredentialStore>> {
        self.credentials.take()
    }

    /// The saved recordings, for the voice path that writes them.
    pub fn take_recordings(&mut self) -> Option<Box<RecordingStore>> {
        self.recordings.take()
    }

    /// The capture driver itself, for a probe that has to read the canceller's own numbers.
    pub fn take_capture(&mut self) -> Option<Box<dyn EchoCapture>> {
        self.audio.take().map(|audio| audio as Box<dyn EchoCapture>)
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
        self.screen
            .take()
            .map(|screen| vec![WiredSurface::Screen(screen)])
    }
}

impl HasInput for Board<'static> {
    fn take_input(&mut self) -> Option<Vec<PollEntry>> {
        let mut entries = Vec::new();
        if let Some(button) = self.button.take() {
            entries.push(PollEntry::button_named(0, "Boot", button));
        }
        if let Some(touch) = self.touch.take() {
            entries.push(PollEntry::new(
                0,
                DemandKey::INTERACTION,
                Box::new(touch),
                Box::new(PassThrough),
                TOUCH_SCAN_MS,
            ));
        }
        (!entries.is_empty()).then_some(entries)
    }
}

impl HasMotion for Board<'static> {
    fn take_motion(&mut self) -> Option<PollEntry> {
        self.motion.take().map(|motion| {
            PollEntry::new(
                1,
                DemandKey::MOTION,
                Box::new(MotionInput::new(RecoverableQmi::new(motion, Delay::new()))),
                Box::new(PassThrough),
                MOTION_SCAN_MS,
            )
        })
    }

    fn motion_capabilities(&self) -> MotionCapabilities {
        MOTION_CAPABILITIES
    }

    fn motion_configurations(&self) -> &'static [MotionConfig] {
        SUPPORTED_CONFIGS
    }
}

impl HasPlayback for Board<'static> {
    type Speaker = playback::BoardSpeaker<Es8311<SharedI2cDevice>>;

    fn take_playback(&mut self) -> Option<Box<Self::Speaker>> {
        self.speaker.take().map(Box::new)
    }
}

impl HasAudio for Board<'static> {
    fn take_audio(&mut self, sink: &'static dyn CaptureSink) -> Option<PollEntry> {
        self.audio.take().map(|audio| {
            PollEntry::new(
                2,
                DemandKey::AUDIO,
                Box::new(AudioInput::new(*audio, sink)),
                Box::new(PassThrough),
                CAPTURE_MS,
            )
        })
    }
}

impl HasCamera for Board<'static> {
    fn take_camera(&mut self) -> Option<Box<dyn FrameSource + Send>> {
        self.camera.take()
    }
}

impl HasRecording for Board<'static> {
    fn take_recordings(&mut self) -> Option<Box<dyn Recordings>> {
        self.recordings
            .take()
            .map(|store| store as Box<dyn Recordings>)
    }
}

impl HasStorage for Board<'static> {
    fn take_storage(&mut self) -> Box<dyn Storage> {
        self.storage.take().unwrap_or_else(|| Box::new(NoStorage))
    }
}

impl HasWifi for Board<'static> {
    type Station = wifi::EspStation;

    fn take_wifi(&mut self) -> Option<Box<Self::Station>> {
        ungate_radio();
        self.radio.take().and_then(wifi::start)
    }
}
