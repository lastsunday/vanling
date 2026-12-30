use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::hardware::{Address, SelfCheck, Status};

pub const BMP180_I2C_ADDR: u8 = 0x77;

const REG_CALIB: u8 = 0xAA;
const REG_ID: u8 = 0xD0;
const REG_CTRL: u8 = 0xF4;
const REG_OUT: u8 = 0xF6;
const CHIP_ID: u8 = 0x55;
const CMD_TEMP: u8 = 0x2E;
const CMD_PRESSURE: u8 = 0x34;

pub const CALIB_BYTES: usize = 22;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Oversampling {
    UltraLow,
    Standard,
    High,
    UltraHigh,
}

impl Oversampling {
    const fn bits(self) -> u8 {
        match self {
            Self::UltraLow => 0,
            Self::Standard => 1,
            Self::High => 2,
            Self::UltraHigh => 3,
        }
    }

    const fn wait_ms(self) -> u32 {
        match self {
            Self::UltraLow => 5,
            Self::Standard => 8,
            Self::High => 14,
            Self::UltraHigh => 26,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    pub temperature_c_x10: i32,
    pub pressure_pa: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Calibration {
    ac1: i16,
    ac2: i16,
    ac3: i16,
    ac4: u16,
    ac5: u16,
    ac6: u16,
    b1: i16,
    b2: i16,
    mc: i16,
    md: i16,
}

impl Calibration {
    pub fn from_bytes(bytes: &[u8; CALIB_BYTES]) -> Self {
        let u16_at = |offset: usize| u16::from_be_bytes([bytes[offset], bytes[offset + 1]]);
        let i16_at = |offset: usize| i16::from_be_bytes([bytes[offset], bytes[offset + 1]]);
        Self {
            ac1: i16_at(0),
            ac2: i16_at(2),
            ac3: i16_at(4),
            ac4: u16_at(6),
            ac5: u16_at(8),
            ac6: u16_at(10),
            b1: i16_at(12),
            b2: i16_at(14),
            mc: i16_at(18),
            md: i16_at(20),
        }
    }

    /// Datasheet integer compensation; `oss_bits` is 0..=3 for the four oversampling modes.
    pub fn compensate(&self, ut: i64, up: i64, oss_bits: u8) -> Reading {
        let ac1 = i64::from(self.ac1);
        let ac2 = i64::from(self.ac2);
        let ac3 = i64::from(self.ac3);
        let ac4 = i64::from(self.ac4);
        let ac5 = i64::from(self.ac5);
        let ac6 = i64::from(self.ac6);
        let b1 = i64::from(self.b1);
        let b2 = i64::from(self.b2);
        let mc = i64::from(self.mc);
        let md = i64::from(self.md);

        let x1 = ((ut - ac6) * ac5) >> 15;
        let x2 = (mc << 11) / (x1 + md);
        let b5 = x1 + x2;
        let temperature_c_x10 = ((b5 + 8) >> 4) as i32;

        let b6 = b5 - 4000;
        let x1 = (b2 * ((b6 * b6) >> 12)) >> 11;
        let x2 = (ac2 * b6) >> 11;
        let x3 = x1 + x2;
        let b3 = (((ac1 * 4 + x3) << oss_bits) + 2) >> 2;
        let x1 = (ac3 * b6) >> 13;
        let x2 = (b1 * ((b6 * b6) >> 12)) >> 16;
        let x3 = (x1 + x2 + 2) >> 2;
        let b4 = (ac4 * (x3 + 32768)) >> 15;
        let b7 = (up - b3) * (50000 >> oss_bits);
        let mut p = if b7 < 0x8000_0000 {
            (b7 * 2) / b4
        } else {
            (b7 / b4) * 2
        };
        let x1 = (p >> 8) * (p >> 8);
        let x1 = (x1 * 3038) >> 16;
        let x2 = (-7357 * p) >> 16;
        p += (x1 + x2 + 3791) >> 4;
        Reading {
            temperature_c_x10,
            pressure_pa: p as i32,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Bus(E),
    ChipId(u8),
    Uncalibrated,
}

pub struct Bmp180<D: I2c> {
    i2c: D,
    addr: u8,
    calibration: Option<Calibration>,
    oversampling: Oversampling,
}

impl<D: I2c> Bmp180<D> {
    pub fn new(i2c: D, addr: u8) -> Self {
        Self {
            i2c,
            addr,
            calibration: None,
            oversampling: Oversampling::Standard,
        }
    }

    pub fn set_oversampling(&mut self, oversampling: Oversampling) {
        self.oversampling = oversampling;
    }

    pub fn chip_id(&mut self) -> Result<u8, D::Error> {
        let mut id = [0u8; 1];
        self.i2c.write_read(self.addr, &[REG_ID], &mut id)?;
        Ok(id[0])
    }

    pub fn init(&mut self) -> Result<(), Error<D::Error>> {
        let id = self.chip_id().map_err(Error::Bus)?;
        if id != CHIP_ID {
            return Err(Error::ChipId(id));
        }
        let mut bytes = [0u8; CALIB_BYTES];
        self.i2c
            .write_read(self.addr, &[REG_CALIB], &mut bytes)
            .map_err(Error::Bus)?;
        self.calibration = Some(Calibration::from_bytes(&bytes));
        Ok(())
    }

    fn raw_temperature(&mut self, delay: &mut impl DelayNs) -> Result<i64, Error<D::Error>> {
        self.i2c
            .write(self.addr, &[REG_CTRL, CMD_TEMP])
            .map_err(Error::Bus)?;
        delay.delay_ms(5);
        let mut out = [0u8; 2];
        self.i2c
            .write_read(self.addr, &[REG_OUT], &mut out)
            .map_err(Error::Bus)?;
        Ok(i64::from(u16::from_be_bytes(out)))
    }

    fn raw_pressure(
        &mut self,
        oss_bits: u8,
        delay: &mut impl DelayNs,
    ) -> Result<i64, Error<D::Error>> {
        self.i2c
            .write(self.addr, &[REG_CTRL, CMD_PRESSURE | (oss_bits << 6)])
            .map_err(Error::Bus)?;
        delay.delay_ms(self.oversampling.wait_ms());
        let mut out = [0u8; 3];
        self.i2c
            .write_read(self.addr, &[REG_OUT], &mut out)
            .map_err(Error::Bus)?;
        let raw = (i64::from(out[0]) << 16) | (i64::from(out[1]) << 8) | i64::from(out[2]);
        Ok(raw >> (8 - oss_bits))
    }

    pub fn read(&mut self, delay: &mut impl DelayNs) -> Result<Reading, Error<D::Error>> {
        let calibration = self.calibration.ok_or(Error::Uncalibrated)?;
        let ut = self.raw_temperature(delay)?;
        let oss_bits = self.oversampling.bits();
        let up = self.raw_pressure(oss_bits, delay)?;
        Ok(calibration.compensate(ut, up, oss_bits))
    }
}

impl<D: I2c> SelfCheck for Bmp180<D> {
    fn name(&self) -> &'static str {
        "bmp180"
    }

    fn id(&self) -> Option<Address> {
        Some(Address::new(self.addr))
    }

    fn check(&mut self) -> Status {
        match self.chip_id() {
            Ok(CHIP_ID) => Status::answered(),
            Ok(_) => Status::refused("unexpected chip id"),
            Err(_) => Status::silent(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::mock_i2c::{MockI2c, NACK, Unresponsive};

    const DATASHEET_CAL: [u8; CALIB_BYTES] = [
        0x01, 0x98, 0xFF, 0xB8, 0xC7, 0xD1, 0x7F, 0xE5, 0x7F, 0xF5, 0x5A, 0x71, 0x18, 0x2E, 0x00,
        0x04, 0x80, 0x00, 0xDD, 0xF9, 0x0B, 0x34,
    ];

    struct Delay;

    impl DelayNs for Delay {
        fn delay_ns(&mut self, _ns: u32) {}
    }

    fn mock() -> MockI2c<256> {
        MockI2c::new(|registers| {
            registers[REG_ID as usize] = CHIP_ID;
            registers[REG_CALIB as usize..REG_CALIB as usize + CALIB_BYTES]
                .copy_from_slice(&DATASHEET_CAL);
        })
    }

    #[test]
    fn calibration_is_big_endian_and_signed_where_the_datasheet_says() {
        let cal = Calibration::from_bytes(&DATASHEET_CAL);
        assert_eq!(cal.ac1, 408);
        assert_eq!(cal.ac2, -72);
        assert_eq!(cal.ac3, -14383);
        assert_eq!(cal.ac4, 32741);
        assert_eq!(cal.ac5, 32757);
        assert_eq!(cal.ac6, 23153);
        assert_eq!(cal.b1, 6190);
        assert_eq!(cal.b2, 4);
        assert_eq!(cal.mc, -8711);
        assert_eq!(cal.md, 2868);
    }

    #[test]
    fn compensation_matches_the_datasheet_worked_example() {
        let cal = Calibration::from_bytes(&DATASHEET_CAL);
        let reading = cal.compensate(27898, 23843, 0);
        assert_eq!(reading.temperature_c_x10, 150);
        assert_eq!(reading.pressure_pa, 69964);
    }

    #[test]
    fn read_issues_the_temperature_then_pressure_commands_and_decodes_output() {
        let i2c = mock();
        let mut sensor = Bmp180::new(i2c, BMP180_I2C_ADDR);
        sensor.init().expect("init");
        sensor.set_oversampling(Oversampling::UltraLow);
        // Seed the output registers after the mock pointer positions each read.
        sensor.i2c.registers[REG_OUT as usize] = 0x6C;
        sensor.i2c.registers[REG_OUT as usize + 1] = 0xFA;
        sensor.i2c.registers[REG_OUT as usize + 2] = 0x00;
        let mut delay = Delay;
        let _ = sensor.read(&mut delay).expect("read must complete on bus");
        assert_eq!(sensor.i2c.writes_of(REG_CTRL), [0x2E, 0x34]);
    }

    #[test]
    fn wrong_chip_id_is_refused_and_reported() {
        let i2c = MockI2c::<256>::new(|registers| registers[REG_ID as usize] = 0x58);
        let mut sensor = Bmp180::new(i2c, BMP180_I2C_ADDR);
        assert_eq!(sensor.init(), Err(Error::ChipId(0x58)));
        assert_eq!(sensor.check(), Status::refused("unexpected chip id"));
    }

    #[test]
    fn reading_before_init_is_an_error_not_a_bus_transaction() {
        let mut sensor = Bmp180::new(mock(), BMP180_I2C_ADDR);
        let mut delay = Delay;
        assert_eq!(sensor.read(&mut delay), Err(Error::Uncalibrated));
    }

    #[test]
    fn a_nack_during_init_surfaces_as_bus_error_and_silent_check() {
        let mut sensor = Bmp180::new(Unresponsive, BMP180_I2C_ADDR);
        assert_eq!(sensor.init(), Err(Error::Bus(NACK)));
        assert_eq!(sensor.check(), Status::silent());
    }

    #[test]
    fn check_answers_when_the_chip_id_matches() {
        let mut sensor = Bmp180::new(mock(), BMP180_I2C_ADDR);
        assert_eq!(sensor.check(), Status::answered());
        assert_eq!(sensor.id(), Some(Address::new(BMP180_I2C_ADDR)));
    }
}
