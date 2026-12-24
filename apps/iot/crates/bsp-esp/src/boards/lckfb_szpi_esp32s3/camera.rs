//! The camera wiring: the DVP peripheral, the sensor, and the frame arena they share with
//! the panel.

use super::*;

use esp_hal::lcd_cam::LcdCam;
use esp_hal::lcd_cam::cam::{Camera, ConfigError};
use esp_hal::peripherals::{
    DMA_CH2, GPIO3, GPIO4, GPIO5, GPIO6, GPIO7, GPIO8, GPIO9, GPIO15, GPIO16, GPIO17, GPIO18,
    GPIO46, LCD_CAM, TIMG0,
};

use crate::components::gc2145::{EXTRACT_RATIO, FORMAT_RGB565, GC2145_I2C_ADDR, Gc2145};
use crate::virtual_components::camera::{self as dvp, FrameRing, Gc2145Capture, SensorStart};

type BoardCamera = Gc2145Capture<Gc2145<SharedI2cDevice>>;

fn start_sensor(sensor: &mut Gc2145<SharedI2cDevice>, reset: bool) -> Result<(), &'static str> {
    let mut delay = Delay::new();
    let started = if reset {
        sensor.reinit(&mut delay)
    } else {
        sensor.init(&mut delay)
    };
    started.map_err(|_| "the sensor did not answer")?;
    sensor
        .set_window(
            dvp::FRAME_WIDTH,
            dvp::FRAME_HEIGHT,
            EXTRACT_RATIO,
            &mut delay,
        )
        .map_err(|_| "the sensor would not set its window")?;
    sensor
        .set_hmirror(true)
        .map_err(|_| "the sensor would not mirror")?;
    let chip_id = sensor
        .read_id()
        .map_err(|_| "the sensor id would not read")?;
    log::info!("[CAM] sensor id {chip_id:#06x}");
    if let Ok(geometry) = sensor.read_window_geometry() {
        let format = sensor.read_format().unwrap_or_default();
        log::info!(
            "[CAM] sensor reports {}x{} out, read {}x{} at {},{} ratio {}:{}, format \
             0x{format:02x} (RGB565 is 0x{FORMAT_RGB565:02x})",
            geometry.out_width,
            geometry.out_height,
            geometry.win_width,
            geometry.win_height,
            geometry.row_start,
            geometry.col_start,
            geometry.subsample >> 4,
            geometry.subsample & 0x0f,
        );
        log::debug!(
            "[CAM] decim regs: 0x99=0x{:02x} 0x9a=0x{:02x} bins={:02x?} crop={}",
            geometry.subsample,
            geometry.subsample_mode,
            geometry.sub_bins,
            u8::from(geometry.crop_enabled),
        );
    }
    if let Ok(colour) = sensor.read_colour() {
        log::info!(
            "[CAM] colour: gain 0x{:02x}, awb r/g/b 0x{:02x}/0x{:02x}/0x{:02x}, \
             saturation auto 0x{:02x} cb/cr 0x{:02x}/0x{:02x}",
            colour.global,
            colour.red,
            colour.green,
            colour.blue,
            colour.auto_saturation,
            colour.cb,
            colour.cr,
        );
    }
    Ok(())
}

impl SensorStart for Gc2145<SharedI2cDevice> {
    fn bring_up(&mut self) -> Result<(), &'static str> {
        start_sensor(self, false)
    }

    fn restart(&mut self) -> Result<(), &'static str> {
        // The reset, the power-on table and the mirror stay in the part; the window is what
        // has to be written before it streams again. No settle: the read-back in `bring_up`
        // is the only caller that needs one.
        self.restart_window(dvp::FRAME_WIDTH, dvp::FRAME_HEIGHT, EXTRACT_RATIO)
            .map_err(|_| "the sensor would not set its window")
    }

    fn recover(&mut self) -> Result<(), &'static str> {
        start_sensor(self, true)
    }
}

const PANEL_BYTES: usize = LCD_WIDTH as usize * LCD_HEIGHT as usize * 2;

const _: () = assert!(
    dvp::FRAME_WIDTH == LCD_WIDTH,
    "the camera's frame is not the panel's width"
);
const _: () = assert!(
    dvp::FRAME_HEIGHT == LCD_HEIGHT,
    "the camera's frame is not the panel's height"
);
const _: () = assert!(
    dvp::RING_BYTES == PANEL_BYTES,
    "the camera's ring is not exactly the panel's frame buffer"
);

#[repr(C, align(32))]
pub(super) struct FrameArena(pub(super) [u8; PANEL_BYTES]);

// `static mut` because the ring reaches the DMA as a raw pointer, the only way to express a DMA
// buffer in this HAL. Safety rests on what `FrameRing::new` guarantees plus there being exactly one
// camera, derived here and nowhere else.
static mut FRAME_ARENA: FrameArena = FrameArena([0; PANEL_BYTES]);

pub(crate) fn frame_arena() -> &'static mut FrameArena {
    let placed = core::ptr::addr_of!(FRAME_ARENA);
    // SAFETY: a read of the placement, not of the contents — the bytes stay untouched, and
    // `repr(align)` says how the array is declared, not where it ended up: a build that moved
    // it would still compile and would fail at boot instead.
    let address = unsafe { (*placed).0.as_ptr() as usize };
    assert_eq!(
        address % dvp::DMA_ALIGNMENT_BYTES,
        0,
        "the frame arena is not {}-byte aligned, so the peripheral would pad every chunk and \
         shift the frame",
        dvp::DMA_ALIGNMENT_BYTES
    );
    // SAFETY: the region is a private static named nowhere else, and this is the only place
    // that turns it into a mutable reference — so exactly one caller holds it for as long as
    // it lives, and nothing else aliases it.
    unsafe { &mut *core::ptr::addr_of_mut!(FRAME_ARENA) }
}

/// What the probe is handed: its own panel, the capture, and the timer `start_rtos` takes.
pub type CameraOnly = (St7789, BoardCamera, TimerGroup<'static, TIMG0<'static>>);

/// Bring-up failure.
#[derive(Debug)]
pub enum CameraError {
    Board(BoardError),
    CameraConfig(ConfigError),
}

impl From<BoardError> for CameraError {
    fn from(error: BoardError) -> Self {
        Self::Board(error)
    }
}

impl From<ConfigError> for CameraError {
    fn from(error: ConfigError) -> Self {
        Self::CameraConfig(error)
    }
}

#[allow(non_snake_case)]
pub(super) struct CameraPins {
    pub LCD_CAM: LCD_CAM<'static>,
    pub DMA_CH2: DMA_CH2<'static>,
    pub GPIO3: GPIO3<'static>,
    pub GPIO4: GPIO4<'static>,
    pub GPIO5: GPIO5<'static>,
    pub GPIO6: GPIO6<'static>,
    pub GPIO7: GPIO7<'static>,
    pub GPIO8: GPIO8<'static>,
    pub GPIO9: GPIO9<'static>,
    pub GPIO15: GPIO15<'static>,
    pub GPIO16: GPIO16<'static>,
    pub GPIO17: GPIO17<'static>,
    pub GPIO18: GPIO18<'static>,
    pub GPIO46: GPIO46<'static>,
}

impl Board<'static> {
    #[inline(never)]
    pub(super) fn new_dvp(
        pins: CameraPins,
    ) -> Result<(Camera<'static>, dvp::MasterClock), BoardError> {
        // 5 mA is ample for a clock input and the quietest the pad offers: this square wave's
        // harmonics are what lands on 2.4 GHz. `@/records/iot/camera.md`.
        let clock = dvp::MasterClock::new(Output::new(
            pins.GPIO5,
            Level::Low,
            OutputConfig::default().with_drive_strength(DriveStrength::_5mA),
        ));
        let camera = Camera::new(LcdCam::new(pins.LCD_CAM).cam, pins.DMA_CH2, dvp::config())
            .map_err(BoardError::CameraConfig)?
            .with_pixel_clock(pins.GPIO7)
            .with_vsync(pins.GPIO3)
            .with_h_enable(pins.GPIO46)
            .with_data0(pins.GPIO16)
            .with_data1(pins.GPIO18)
            .with_data2(pins.GPIO8)
            .with_data3(pins.GPIO17)
            .with_data4(pins.GPIO15)
            .with_data5(pins.GPIO6)
            .with_data6(pins.GPIO4)
            .with_data7(pins.GPIO9);
        Ok((camera, clock))
    }

    pub(super) fn new_sensor_capture(
        dvp_peripheral: Camera<'static>,
        clock: dvp::MasterClock,
        bus: &'static SharedI2cBus,
        arena: &mut [u8],
    ) -> BoardCamera {
        let sensor = Gc2145::new(I2cDevice::new(bus), GC2145_I2C_ADDR);

        // SAFETY: `arena` is the board's frame buffer — one region, nothing else names it, and
        // it cannot move or be freed while the ring is in use.
        let start = match unsafe { FrameRing::new(arena.as_mut_ptr()) } {
            Ok(ring) => dvp_peripheral.receive(ring),
            Err(error) => {
                log::error!("[CAM] frame ring could not be laid out: {error:?}");
                return Gc2145Capture::without_path(sensor, clock);
            }
        };
        // `receive` is reported into the capture rather than returned: a path that did not
        // start keeps its page and is tried again from there.
        dvp::report_peripheral_config("after receive");
        Gc2145Capture::pending(start, sensor, clock)
    }

    pub(super) fn new_camera(
        pca9557: &mut Pca9557<SharedI2cDevice>,
        bus: &'static SharedI2cBus,
        dvp_peripheral: Camera<'static>,
        clock: dvp::MasterClock,
        arena: &mut [u8],
    ) -> BoardCamera {
        if let Err(error) = pca9557.set_output(0) {
            log::warn!("[CAM] the power pin did not answer, retrying from the page: {error:?}");
        }
        Self::new_sensor_capture(dvp_peripheral, clock, bus, arena)
    }

    /// Brings up the DVP peripheral, the sensor on the shared I²C bus, and the panel — and
    /// nothing else, so the probe owns the display outright.
    pub fn new_camera_only(peripherals: Peripherals) -> Result<CameraOnly, CameraError> {
        #[allow(non_snake_case)]
        let Peripherals {
            I2C0,
            SPI3,
            LEDC,
            GPIO1,
            GPIO2,
            GPIO39,
            GPIO40,
            GPIO41,
            GPIO42,
            TIMG0,
            DMA_CH0,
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
            ..
        } = peripherals;

        let (bus, mut pca9557) = bring_up_i2c(
            i2c_master::I2c::new(I2C0, i2c_master::Config::default())
                .map_err(BoardError::I2cConfig)?
                .with_sda(GPIO1)
                .with_scl(GPIO2),
        )?;

        let (block_spi, dc) = panel_spi(SPI3, DMA_CH0, GPIO41, GPIO40, GPIO39)?;
        pca9557.set_output(0).map_err(BoardError::from)?;
        let panel = St7789::new(block_spi, dc, dvp::FRAME_WIDTH, dvp::FRAME_HEIGHT)
            .map_err(BoardError::from)?;
        let _backlight = panel_backlight(LEDC, GPIO42)?;

        let (dvp_peripheral, clock) = Self::new_dvp(CameraPins {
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

        let capture = Self::new_sensor_capture(dvp_peripheral, clock, bus, &mut frame_arena().0);
        Ok((panel, capture, TimerGroup::new(TIMG0)))
    }
}
