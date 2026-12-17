use super::Qmi8658;
use super::registers::*;
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
use iot_core::config::MotionConfig;
use iot_core::drivers::motion::{
    MotionError, MotionEvent, MotionEvents, MotionReading, MotionSample, MotionSource,
};

impl<D: I2c> Qmi8658<D> {
    pub fn read_sample(&mut self, now_ms: u64) -> Result<Option<MotionReading>, MotionError> {
        if !self.initialized {
            return Err(MotionError::NotReady);
        }
        let bus = |_| MotionError::Bus;

        let mut events = MotionEvents::new();
        let status = self.decode_events(&mut events).map_err(bus)?;

        if self.read_reg(REG_STATUS0).map_err(bus)? & DATA_READY_MASK != DATA_READY_MASK {
            return match (events.is_empty(), self.last_sample) {
                (true, _) => Ok(None),
                (false, Some(sample)) => Ok(Some(MotionReading {
                    sample: MotionSample { status, ..sample },
                    hardware: events,
                })),
                (false, None) => Ok(Some(MotionReading {
                    sample: MotionSample {
                        status,
                        ..MotionSample::error()
                    },
                    hardware: events,
                })),
            };
        }

        let mut data = [0u8; DATA_BYTES];
        self.read_bytes(REG_AX_L, &mut data).map_err(bus)?;
        let raw_accel = [
            i16::from_le_bytes([data[0], data[1]]),
            i16::from_le_bytes([data[2], data[3]]),
            i16::from_le_bytes([data[4], data[5]]),
        ];
        let raw_gyro = [
            i16::from_le_bytes([data[6], data[7]]),
            i16::from_le_bytes([data[8], data[9]]),
            i16::from_le_bytes([data[10], data[11]]),
        ];
        let elapsed_ms = self
            .last_sample_ms
            .map(|previous| now_ms.saturating_sub(previous))
            .unwrap_or_default();
        let sample =
            MotionSample::from_raw(raw_accel, raw_gyro, self.scale, status, self.yaw_deg_x10);
        self.yaw_deg_x10 = integrate_yaw(self.yaw_deg_x10, sample.gyro_dps_x10[2], elapsed_ms);
        self.last_sample_ms = Some(now_ms);
        self.last_sample = Some(sample);
        Ok(Some(MotionReading {
            sample,
            hardware: events,
        }))
    }

    fn decode_events(&mut self, events: &mut MotionEvents) -> Result<u8, D::Error> {
        let status = self.read_reg(REG_STATUS1)?;
        if status & STATUS1_NO_MOTION != 0 && self.last_status & STATUS1_NO_MOTION == 0 {
            events.push(MotionEvent::Still);
        }
        self.last_status = status;
        Ok(status)
    }
}

impl<D: I2c> MotionSource for Qmi8658<D> {
    fn configure_for(
        &mut self,
        wanted: Option<MotionConfig>,
    ) -> Result<Option<MotionConfig>, MotionConfig> {
        match wanted {
            None => Ok(None),
            Some(wanted) if self.config == wanted && self.initialized => Ok(Some(wanted)),
            Some(wanted) => Err(wanted),
        }
    }

    fn sample(&mut self, now_ms: u64) -> Result<Option<MotionReading>, MotionError> {
        let result = self.read_sample(now_ms);
        if let Err(error) = result {
            if !self.error_logged {
                log::warn!("[MOTION] QMI8658 poll failed: {error:?}");
                self.error_logged = true;
            }
            return Err(error);
        }
        self.error_logged = false;
        result
    }
}

pub const MOTION_REINIT_MS: u64 = 1_000;

/// Poll-side recovery when boot init did not complete: re-attempts `init` at
/// [`MOTION_REINIT_MS`] cadence so a cold-boot NACK heals within the first seconds.
pub struct RecoverableQmi<D, Del> {
    pub(super) inner: Qmi8658<D>,
    delay: Del,
    last_init_ms: u64,
}

impl<D, Del> RecoverableQmi<D, Del> {
    pub const fn new(inner: Qmi8658<D>, delay: Del) -> Self {
        Self {
            inner,
            delay,
            last_init_ms: 0,
        }
    }
}

impl<D: I2c, Del: DelayNs> MotionSource for RecoverableQmi<D, Del> {
    fn configure_for(
        &mut self,
        wanted: Option<MotionConfig>,
    ) -> Result<Option<MotionConfig>, MotionConfig> {
        match wanted {
            None => Ok(None),
            Some(wanted) => self.inner.enter(wanted, &mut self.delay).map(Some),
        }
    }

    fn sample(&mut self, now_ms: u64) -> Result<Option<MotionReading>, MotionError> {
        let first = self.inner.sample(now_ms);
        if !matches!(first, Err(MotionError::NotReady)) {
            return first;
        }
        if now_ms.wrapping_sub(self.last_init_ms) < MOTION_REINIT_MS {
            return first;
        }
        self.last_init_ms = now_ms;
        if self.inner.init(&mut self.delay).is_ok() {
            self.inner.sample(now_ms)
        } else {
            first
        }
    }
}

pub(super) fn integrate_yaw(current: i16, gyro_z_dps_x10: i32, elapsed_ms: u64) -> i16 {
    let delta = (i64::from(gyro_z_dps_x10) * elapsed_ms.min(1_000) as i64 / 1_000) as i32;
    let mut yaw = i32::from(current) + delta;
    yaw = yaw.rem_euclid(3_600);
    if yaw > 1_800 {
        yaw -= 3_600;
    }
    yaw as i16
}
