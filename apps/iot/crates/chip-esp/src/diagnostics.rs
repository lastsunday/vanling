//! The integrated chip's own diagnostics: calibrated die temperature, reset history, revision
//! and (on the S3) how deep the second core's stack has been.

use esp_hal::efuse::chip_revision;
use esp_hal::peripherals::TSENS;
use esp_hal::tsens::{Config, MeasurementRange, TemperatureSensor};
use iot_core::diagnostics::{
    ChipDiagnostics, ChipRevision, DeviceDiagnostics, ResetReason, StackPeak, tenths_from_celsius,
};

use crate::boot;

/// Samples the parts of [`ChipDiagnostics`] this chip can answer.
pub struct ChipDiagnosticsSampler {
    temperature: Option<TemperatureSensor<'static>>,
    revision: ChipRevision,
}

/// Powers up the internal temperature sensor; a part without factory calibration still reports
/// the remaining diagnostics, with temperature left absent.
pub fn sampler(tsens: TSENS<'static>) -> ChipDiagnosticsSampler {
    let config = Config::default().with_range(MeasurementRange::Plus20To100C);
    let revision = chip_revision();
    ChipDiagnosticsSampler {
        temperature: TemperatureSensor::new(tsens, config).ok(),
        revision: ChipRevision {
            major: revision.major,
            minor: revision.minor,
        },
    }
}

impl DeviceDiagnostics for ChipDiagnosticsSampler {
    fn sample(&mut self) -> ChipDiagnostics {
        let temperature_c10 = self
            .temperature
            .as_mut()
            .and_then(|sensor| sensor.get_temperature().to_celsius())
            .and_then(tenths_from_celsius);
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
