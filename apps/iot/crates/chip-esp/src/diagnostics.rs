//! The integrated chip's own diagnostics: calibrated die temperature, reset history, revision
//! and (on the S3) how deep the second core's stack has been.

#[cfg(feature = "esp32s3")]
use esp_hal::clock::ll::TsensInstance;
use esp_hal::efuse::chip_revision;
#[cfg(feature = "esp32s3")]
use esp_hal::peripherals::SENS;
use esp_hal::peripherals::TSENS;
#[cfg(feature = "esp32s3")]
use esp_hal::time::{Duration, Instant};
use esp_hal::tsens::{Config, MeasurementRange, TemperatureSensor};
use iot_core::diagnostics::{
    ChipDiagnostics, ChipRevision, DeviceDiagnostics, ResetReason, StackPeak, tenths_from_celsius,
};

use crate::boot;

/// Samples the parts of [`ChipDiagnostics`] this chip can answer.
pub struct ChipDiagnosticsSampler {
    #[cfg(feature = "esp32s3")]
    temperature: Option<S3Temperature>,
    #[cfg(feature = "esp32c6")]
    temperature: Option<TemperatureSensor<'static>>,
    revision: ChipRevision,
}

#[cfg(feature = "esp32s3")]
struct S3Temperature {
    // Keeps the peripheral and clock guards alive and the range DAC configured.
    _sensor: TemperatureSensor<'static>,
    calibration: Option<i16>,
}

/// Powers up the internal temperature sensor; a part without factory calibration still reports
/// the remaining diagnostics, with temperature left absent.
pub fn sampler(tsens: TSENS<'static>) -> ChipDiagnosticsSampler {
    let config = Config::default().with_range(MeasurementRange::Plus20To100C);
    let revision = chip_revision();
    #[cfg(feature = "esp32s3")]
    let temperature = TemperatureSensor::new(tsens, config)
        .ok()
        .map(|sensor| S3Temperature {
            _sensor: sensor,
            calibration: esp_hal::efuse::temperature_sensor_calibration(),
        });
    #[cfg(feature = "esp32c6")]
    let temperature = TemperatureSensor::new(tsens, config).ok();
    ChipDiagnosticsSampler {
        temperature,
        revision: ChipRevision {
            major: revision.major,
            minor: revision.minor,
        },
    }
}

impl DeviceDiagnostics for ChipDiagnosticsSampler {
    fn sample(&mut self) -> ChipDiagnostics {
        let temperature_c10 = self.temperature_celsius().and_then(tenths_from_celsius);
        ChipDiagnostics {
            temperature_c10,
            reset_reason: boot::last_reset_reason(),
            crashed_boots: boot::last_crashed_boots(),
            second_core_stack: second_core_stack(),
            chip_revision: Some(self.revision),
        }
    }
}

impl ChipDiagnosticsSampler {
    /// The reset reason captured when this boot started.
    pub fn reset_reason(&self) -> ResetReason {
        boot::last_reset_reason()
    }

    #[cfg(feature = "esp32s3")]
    fn temperature_celsius(&mut self) -> Option<f32> {
        self.temperature.as_mut().and_then(S3Temperature::celsius)
    }

    #[cfg(feature = "esp32c6")]
    fn temperature_celsius(&mut self) -> Option<f32> {
        self.temperature
            .as_mut()
            .and_then(|sensor| sensor.get_temperature().to_celsius())
    }
}

#[cfg(feature = "esp32s3")]
impl S3Temperature {
    fn celsius(&mut self) -> Option<f32> {
        let calibration = self.calibration?;
        let raw = self.read_raw()?;
        Some(raw_to_celsius(raw, calibration))
    }

    fn read_raw(&mut self) -> Option<u8> {
        let sens = SENS::regs();
        let ctrl = sens.sar_tsens_ctrl();
        // The radio PHY can clear the sensor's power bits after bring-up; restore them and let
        // the analog settle for the same 20k cycles esp-hal waits after power-up.
        sens.sar_peri_clk_gate_conf()
            .modify(|_, w| w.tsens_clk_en().set_bit());
        ctrl.modify(|_, w| {
            w.sar_tsens_dump_out().clear_bit();
            w.sar_tsens_power_up_force().set_bit()
        });
        sens.sar_tsens_ctrl2()
            .modify(|_, w| unsafe { w.sar_tsens_xpd_force().bits(1) });
        ctrl.modify(|_, w| w.sar_tsens_power_up().set_bit());

        let sclk_hz = u64::from(TsensInstance::Tsens.sclk_frequency().max(1));
        let settle_us = (20_000u64 * 1_000_000).div_ceil(sclk_hz);
        let settle_until = Instant::now() + Duration::from_micros(settle_us);
        while Instant::now() < settle_until {}

        ctrl.modify(|_, w| w.sar_tsens_dump_out().set_bit());
        let deadline = Instant::now() + Duration::from_millis(10);
        while ctrl.read().sar_tsens_ready().bit_is_clear() {
            if Instant::now() >= deadline {
                ctrl.modify(|_, w| w.sar_tsens_dump_out().clear_bit());
                return None;
            }
        }
        ctrl.modify(|_, w| w.sar_tsens_dump_out().clear_bit());
        Some(ctrl.read().sar_tsens_out().bits())
    }
}

#[cfg(feature = "esp32s3")]
fn raw_to_celsius(raw: u8, calibration: i16) -> f32 {
    const ADC_STEP: f32 = 0.4386;
    const DAC_STEP: f32 = 27.88;
    const OFFSET: f32 = 20.52;
    const PLUS20_TO_100_OFFSET: i8 = -1;
    f32::from(raw) * ADC_STEP
        - f32::from(PLUS20_TO_100_OFFSET) * DAC_STEP
        - OFFSET
        - f32::from(calibration) / 10.0
}

#[cfg(feature = "esp32s3")]
fn second_core_stack() -> Option<StackPeak> {
    crate::panel_core_stack_peak().map(|(used, total)| StackPeak {
        used: used as u32,
        total: total as u32,
    })
}

#[cfg(feature = "esp32c6")]
fn second_core_stack() -> Option<StackPeak> {
    None
}
