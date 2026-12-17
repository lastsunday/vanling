use super::registers::*;
use super::{Qmi8658, Qmi8658Error};
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
use iot_core::config::MotionConfig;

impl<D: I2c> Qmi8658<D> {
    pub fn init(&mut self, delay: &mut impl DelayNs) -> Result<(), Qmi8658Error<D::Error>> {
        let config = self.config;
        self.init_at(config, delay)
    }

    pub fn init_at(
        &mut self,
        config: MotionConfig,
        delay: &mut impl DelayNs,
    ) -> Result<(), Qmi8658Error<D::Error>> {
        let Some(register_set) = config_for(config) else {
            return Err(Qmi8658Error::UnsupportedConfig(config));
        };
        if self.initialized && self.config == config {
            return Ok(());
        }
        self.validate_id()?;
        self.write(&[REG_RESET, RESET_VALUE])
            .map_err(Qmi8658Error::Bus)?;
        self.await_reset(delay)?;
        self.configure(&register_set, delay)?;
        self.config = config;
        self.scale = register_set.scale;
        self.initialized = true;
        self.last_sample = None;
        self.last_sample_ms = None;
        self.yaw_deg_x10 = 0;
        self.last_status = 0;
        Ok(())
    }

    /// Reconfigures a running part under the same rules as `init_at`: a sample straddling the
    /// switch is discarded rather than converted.
    pub fn set_config(
        &mut self,
        config: MotionConfig,
        delay: &mut impl DelayNs,
    ) -> Result<(), Qmi8658Error<D::Error>> {
        if self.initialized && self.config == config {
            return Ok(());
        }
        self.initialized = false;
        self.init_at(config, delay)
    }

    fn await_reset(&mut self, delay: &mut impl DelayNs) -> Result<(), Qmi8658Error<D::Error>> {
        for _ in 0..RESET_POLL_ATTEMPTS {
            if self.read_reg(REG_RESET_FLAG)? & RESET_FLAG_READY != 0 {
                return Ok(());
            }
            delay.delay_us(RESET_POLL_US);
        }
        Err(Qmi8658Error::ResetIncomplete)
    }

    pub(super) fn validate_id(&mut self) -> Result<(), Qmi8658Error<D::Error>> {
        match self.read_reg(REG_WHO_AM_I) {
            Ok(id) if id == WHO_AM_I_VALUE => Ok(()),
            Ok(id) => Err(Qmi8658Error::Identity(id)),
            Err(error) => Err(Qmi8658Error::Bus(error)),
        }
    }

    fn configure(
        &mut self,
        config: &SensorConfig,
        delay: &mut impl DelayNs,
    ) -> Result<(), Qmi8658Error<D::Error>> {
        let bus = |error: D::Error| Qmi8658Error::Bus(error);
        for (reg, value) in [
            (REG_CTRL1, CTRL1_VALUE),
            (REG_CTRL2, config.ctrl2),
            (REG_CTRL3, config.ctrl3),
            (REG_CTRL5, config.ctrl5),
        ] {
            self.write(&[reg, value]).map_err(bus)?;
        }
        self.write(&[REG_CTRL7, 0x00]).map_err(bus)?;
        self.write(&[REG_CTRL8, CTRL8_STATUSINT_HANDSHAKE])
            .map_err(bus)?;

        let no_motion_window = odr_samples(NO_MOTION_WINDOW_MS, config.odr_hz_x10) as u8;
        let any_motion_window = odr_samples(ANY_MOTION_WINDOW_MS, config.odr_hz_x10) as u8;

        let motion_first = [
            ANY_MOTION_THR,
            ANY_MOTION_THR,
            ANY_MOTION_THR,
            NO_MOTION_THR,
            NO_MOTION_THR,
            NO_MOTION_THR,
            MOTION_MODE_CTRL,
            CAL_SET_FIRST,
        ];
        let motion_second = [
            any_motion_window,
            no_motion_window,
            SIG_MOTION_WAIT_WINDOW as u8,
            (SIG_MOTION_WAIT_WINDOW >> 8) as u8,
            SIG_MOTION_CONFIRM_WINDOW as u8,
            (SIG_MOTION_CONFIRM_WINDOW >> 8) as u8,
            0x00,
            CAL_SET_SECOND,
        ];
        self.submit_calibration(&motion_first, CTRL_CMD_CONFIGURE_MOTION, delay)?;
        self.submit_calibration(&motion_second, CTRL_CMD_CONFIGURE_MOTION, delay)?;

        self.write(&[REG_CTRL8, CTRL8_VALUE]).map_err(bus)?;
        self.write(&[REG_CTRL7, config.ctrl7]).map_err(bus)?;
        Ok(())
    }

    fn submit_calibration(
        &mut self,
        parameters: &[u8; 8],
        command: u8,
        delay: &mut impl DelayNs,
    ) -> Result<(), Qmi8658Error<D::Error>> {
        let bus = |error: D::Error| Qmi8658Error::Bus(error);
        let mut burst = [REG_CAL1_L; 9];
        burst[1..].copy_from_slice(parameters);
        self.write(&burst).map_err(bus)?;
        self.write(&[REG_CTRL9, command]).map_err(bus)?;
        self.await_cmd_done(delay)?;
        self.write(&[REG_CTRL9, CTRL_CMD_ACK]).map_err(bus)?;
        Ok(())
    }

    fn await_cmd_done(&mut self, delay: &mut impl DelayNs) -> Result<(), Qmi8658Error<D::Error>> {
        for _ in 0..CMD_DONE_ATTEMPTS {
            if self.read_reg(REG_STATUSINT)? & STATUSINT_CMD_DONE != 0 {
                return Ok(());
            }
            delay.delay_us(CMD_DONE_POLL_US);
        }
        Err(Qmi8658Error::EngineConfig)
    }
}

impl<D: I2c> Qmi8658<D> {
    /// Enters `wanted` without the soft reset a full bring-up needs.
    pub fn enter(
        &mut self,
        wanted: MotionConfig,
        delay: &mut impl DelayNs,
    ) -> Result<MotionConfig, MotionConfig> {
        if self.config == wanted && self.initialized {
            return Ok(wanted);
        }
        let Some(register_set) = config_for(wanted) else {
            return Err(wanted);
        };
        if !self.initialized {
            return self
                .set_config(wanted, delay)
                .map_err(|_| wanted)
                .map(|()| wanted);
        }
        self.configure(&register_set, delay).map_err(|_| wanted)?;
        self.config = wanted;
        self.scale = register_set.scale;
        self.last_sample = None;
        self.last_sample_ms = None;
        self.yaw_deg_x10 = 0;
        self.last_status = 0;
        Ok(wanted)
    }
}
