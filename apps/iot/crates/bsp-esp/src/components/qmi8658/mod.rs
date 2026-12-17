use embedded_hal::i2c::I2c;
use iot_core::config::MotionConfig;
use iot_core::drivers::motion::{MotionSample, MotionScale};

use registers::{SCALE, config_for};

mod init;
mod registers;
mod sampling;

#[cfg(test)]
mod tests;

pub use registers::{
    MOTION_CAPABILITIES, QMI8658_CAPABILITIES, QMI8658_I2C_ADDR, SUPPORTED_CONFIGS,
};
pub use sampling::{MOTION_REINIT_MS, RecoverableQmi};

#[derive(Debug)]
pub enum Qmi8658Error<E> {
    Bus(E),
    Identity(u8),
    ResetIncomplete,
    EngineConfig,
    UnsupportedConfig(MotionConfig),
}

impl<E> From<E> for Qmi8658Error<E> {
    fn from(error: E) -> Self {
        Self::Bus(error)
    }
}

pub struct Qmi8658<D> {
    i2c: D,
    addr: u8,
    initialized: bool,
    config: MotionConfig,
    scale: MotionScale,
    last_sample_ms: Option<u64>,
    last_sample: Option<MotionSample>,
    yaw_deg_x10: i16,
    last_status: u8,
    error_logged: bool,
    transactions: u32,
}

impl<D: I2c> Qmi8658<D> {
    /// Boots at [`MotionConfig::PolledRegisters`], the configuration the board's bring-up
    /// validated.
    pub const fn new(i2c: D, addr: u8) -> Self {
        let mut scale = SCALE;
        if let Some(config) = config_for(MotionConfig::PolledRegisters) {
            scale = config.scale;
        }
        Self {
            i2c,
            addr,
            initialized: false,
            config: MotionConfig::PolledRegisters,
            scale,
            last_sample_ms: None,
            last_sample: None,
            yaw_deg_x10: 0,
            last_status: 0,
            error_logged: false,
            transactions: 0,
        }
    }

    /// How many bus transactions this part has issued since boot.
    pub const fn transactions(&self) -> u32 {
        self.transactions
    }

    /// The configuration the part is running right now.
    pub const fn config(&self) -> MotionConfig {
        self.config
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), D::Error> {
        self.transactions = self.transactions.saturating_add(1);
        self.i2c.write(self.addr, bytes)
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, D::Error> {
        let mut value = [0u8; 1];
        self.read_bytes(reg, &mut value)?;
        Ok(value[0])
    }

    fn read_bytes(&mut self, reg: u8, out: &mut [u8]) -> Result<(), D::Error> {
        self.transactions = self.transactions.saturating_add(1);
        self.i2c.write_read(self.addr, &[reg], out)
    }
}

impl<D: I2c> crate::hardware::SelfCheck for Qmi8658<D> {
    fn name(&self) -> &'static str {
        "motion"
    }

    fn id(&self) -> Option<crate::hardware::Address> {
        Some(crate::hardware::Address::new(self.addr))
    }

    fn check(&mut self) -> crate::hardware::Status {
        use crate::hardware::Status;
        match self.validate_id() {
            Err(Qmi8658Error::Bus(_)) => Status::silent(),
            Err(Qmi8658Error::Identity(_)) => Status::refused("not a QMI8658"),
            Err(_) => Status::refused("bring-up failed"),
            Ok(()) if self.initialized => Status::answered(),
            Ok(()) => Status::refused("not configured"),
        }
    }
}
