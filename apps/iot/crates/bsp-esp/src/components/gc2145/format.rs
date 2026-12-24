use super::registers::*;
use super::{ColourGain, Gc2145, Gc2145Error};
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

impl<D: I2c> Gc2145<D> {
    /// Re-runs the reset and power-on table after the part stopped streaming while powered.
    pub fn reinit(&mut self, delay: &mut impl DelayNs) -> Result<(), Gc2145Error<D::Error>> {
        self.running = false;
        self.init(delay)
    }

    /// Whether a GC2145 answers at `addr`.
    pub fn probe(&mut self) -> Result<(), Gc2145Error<D::Error>> {
        match self.read_id() {
            Ok(CHIP_ID) => Ok(()),
            Ok(found) => Err(Gc2145Error::WrongChip { found }),
            Err(_) => Err(Gc2145Error::Absent),
        }
    }

    /// Brings the part up: reset, the power-on table, then RGB565.
    pub fn init(&mut self, delay: &mut impl DelayNs) -> Result<(), Gc2145Error<D::Error>> {
        if self.running {
            return Ok(());
        }
        self.probe()?;
        self.write_reg(PAGE_SELECT, PAGE_RESET_BIT | PAGE_0)?;
        delay.delay_ms(RESET_SETTLE_MS);
        for (reg, value) in POWER_ON_REGS {
            self.write_reg(*reg, *value)?;
        }
        delay.delay_ms(TABLE_SETTLE_MS);
        self.set_format()?;
        self.running = true;
        Ok(())
    }

    /// Switches the output to RGB565, leaving the rest of the format register alone.
    pub fn set_format(&mut self) -> Result<(), Gc2145Error<D::Error>> {
        self.select_page(PAGE_0)?;
        let current = self.read_reg(REG_OUTPUT_FORMAT)?;
        self.write_reg(
            REG_OUTPUT_FORMAT,
            (current & !OUTPUT_FORMAT_FIELD) | FORMAT_RGB565,
        )?;
        Ok(())
    }

    /// Mirrors horizontally, read-modify-written so it leaves the vertical flip alone.
    pub fn set_hmirror(&mut self, enable: bool) -> Result<(), Gc2145Error<D::Error>> {
        self.select_page(PAGE_0)?;
        let current = self.read_reg(REG_ANALOG_MODE)?;
        self.write_reg(
            REG_ANALOG_MODE,
            if enable {
                current | MIRROR_BIT
            } else {
                current & !MIRROR_BIT
            },
        )?;
        Ok(())
    }

    /// The identity pair as the part reports it, so a caller can log what answered.
    pub fn read_id(&mut self) -> Result<u16, Gc2145Error<D::Error>> {
        self.select_page(PAGE_2)?;
        let high = self.read_reg(CHIP_ID_HIGH)?;
        let low = self.read_reg(CHIP_ID_LOW)?;
        Ok(u16::from(high) << 8 | u16::from(low))
    }

    /// The format register's data-mode field, so a write that did not land is visible here.
    pub fn read_format(&mut self) -> Result<u8, Gc2145Error<D::Error>> {
        self.select_page(PAGE_0)?;
        Ok(self.read_reg(REG_OUTPUT_FORMAT)? & OUTPUT_FORMAT_FIELD)
    }

    /// Reads the gain and saturation registers, leaving the part on page 0.
    pub fn read_colour(&mut self) -> Result<ColourGain, Gc2145Error<D::Error>> {
        self.select_page(PAGE_2)?;
        let auto_saturation = self.read_reg(REG_AUTO_SATURATION)?;
        let cb = self.read_reg(REG_SATURATION_CB)?;
        let cr = self.read_reg(REG_SATURATION_CR)?;
        self.select_page(PAGE_0)?;
        Ok(ColourGain {
            global: self.read_reg(REG_GLOBAL_GAIN)?,
            red: self.read_reg(REG_AWB_R_GAIN)?,
            green: self.read_reg(REG_AWB_G_GAIN)?,
            blue: self.read_reg(REG_AWB_B_GAIN)?,
            auto_saturation,
            cb,
            cr,
        })
    }
}
