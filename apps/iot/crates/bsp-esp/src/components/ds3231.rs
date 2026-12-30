use embedded_hal::i2c::I2c;

use crate::hardware::{Address, SelfCheck, Status};

pub const DS3231_I2C_ADDR: u8 = 0x68;

const REG_TIME: u8 = 0x00;
const REG_TEMP: u8 = 0x11;
const REG_STATUS: u8 = 0x0F;
const STATUS_OSF: u8 = 0x80;
const HOUR_12: u8 = 0x40;
const HOUR_PM: u8 = 0x20;
const MONTH_CENTURY: u8 = 0x80;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DateTime {
    /// Full calendar year, 2000..=2199 (the century bit covers 2100 and after).
    pub year: u16,
    pub month: u8,
    /// Day of month, 1..=31.
    pub date: u8,
    /// Day of week, 1..=7 as the chip stores it.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Bus(E),
    InvalidBcd,
    InvalidTime,
}

fn bcd_to_bin(byte: u8, max: u8) -> Option<u8> {
    let tens = byte >> 4;
    let units = byte & 0x0F;
    if tens > 9 || units > 9 {
        return None;
    }
    let value = tens * 10 + units;
    (value <= max).then_some(value)
}

fn bin_to_bcd(value: u8) -> u8 {
    ((value / 10) << 4) | (value % 10)
}

fn decode_hour(register: u8) -> Option<u8> {
    if register & HOUR_12 != 0 {
        let afternoon = register & HOUR_PM != 0;
        let hour12 = bcd_to_bin(register & 0x1F, 12)?;
        if hour12 == 0 {
            return None;
        }
        Some(match (hour12, afternoon) {
            (12, true) => 12,
            (12, false) => 0,
            (hour, true) => hour + 12,
            (hour, false) => hour,
        })
    } else {
        bcd_to_bin(register & 0x3F, 23)
    }
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap =
                (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
            if leap { 29 } else { 28 }
        }
        _ => 0,
    }
}

fn valid_time(time: &DateTime) -> bool {
    (2000..2200).contains(&time.year)
        && (1..=12).contains(&time.month)
        && time.date >= 1
        && time.date <= days_in_month(time.year, time.month)
        && (1..=7).contains(&time.weekday)
        && time.hour <= 23
        && time.minute <= 59
        && time.second <= 59
}

fn encode_time(time: &DateTime) -> [u8; 8] {
    let (century, year) = if time.year >= 2100 {
        (MONTH_CENTURY, (time.year - 2100) as u8)
    } else {
        (0, (time.year - 2000) as u8)
    };
    [
        REG_TIME,
        bin_to_bcd(time.second),
        bin_to_bcd(time.minute),
        bin_to_bcd(time.hour),
        bin_to_bcd(time.weekday),
        bin_to_bcd(time.date),
        bin_to_bcd(time.month) | century,
        bin_to_bcd(year),
    ]
}

fn decode_time(bytes: &[u8; 7]) -> Option<DateTime> {
    let second = bcd_to_bin(bytes[0] & 0x7F, 59)?;
    let minute = bcd_to_bin(bytes[1] & 0x7F, 59)?;
    let hour = decode_hour(bytes[2])?;
    let weekday = bcd_to_bin(bytes[3] & 0x07, 7)?;
    let date = bcd_to_bin(bytes[4] & 0x3F, 31)?;
    let month = bcd_to_bin(bytes[5] & 0x1F, 12)?;
    let year_bcd = bcd_to_bin(bytes[6], 99)?;
    if weekday == 0 || date == 0 || month == 0 {
        return None;
    }
    let century = if bytes[5] & MONTH_CENTURY != 0 {
        100
    } else {
        0
    };
    let time = DateTime {
        year: 2000 + u16::from(year_bcd) + century,
        month,
        date,
        weekday,
        hour,
        minute,
        second,
    };
    valid_time(&time).then_some(time)
}

pub struct Ds3231<D: I2c> {
    i2c: D,
    addr: u8,
}

impl<D: I2c> Ds3231<D> {
    pub fn new(i2c: D, addr: u8) -> Self {
        Self { i2c, addr }
    }

    pub fn read_time(&mut self) -> Result<DateTime, Error<D::Error>> {
        let mut bytes = [0u8; 7];
        self.i2c
            .write_read(self.addr, &[REG_TIME], &mut bytes)
            .map_err(Error::Bus)?;
        decode_time(&bytes).ok_or(Error::InvalidBcd)
    }

    pub fn set_time(&mut self, time: &DateTime) -> Result<(), Error<D::Error>> {
        if !valid_time(time) {
            return Err(Error::InvalidTime);
        }
        let bytes = encode_time(time);
        self.i2c.write(self.addr, &bytes).map_err(Error::Bus)
    }

    pub fn status(&mut self) -> Result<u8, D::Error> {
        let mut status = [0u8; 1];
        self.i2c.write_read(self.addr, &[REG_STATUS], &mut status)?;
        Ok(status[0])
    }

    pub fn oscillator_stopped(&mut self) -> Result<bool, D::Error> {
        Ok(self.status()? & STATUS_OSF != 0)
    }

    pub fn clear_oscillator_flag(&mut self) -> Result<(), D::Error> {
        let status = self.status()?;
        self.i2c
            .write(self.addr, &[REG_STATUS, status & !STATUS_OSF])
    }

    /// Signed temperature in hundredths of a degree Celsius, from the 0.25 °C pair.
    pub fn temperature_centi_c(&mut self) -> Result<i32, D::Error> {
        let mut bytes = [0u8; 2];
        self.i2c.write_read(self.addr, &[REG_TEMP], &mut bytes)?;
        let raw = i16::from_be_bytes(bytes) >> 6;
        Ok(i32::from(raw) * 25)
    }
}

impl<D: I2c> SelfCheck for Ds3231<D> {
    fn name(&self) -> &'static str {
        "ds3231"
    }

    fn id(&self) -> Option<Address> {
        Some(Address::new(self.addr))
    }

    fn check(&mut self) -> Status {
        match self.status() {
            Ok(status) if status & STATUS_OSF != 0 => Status::refused("oscillator stopped"),
            Ok(_) => Status::answered(),
            Err(_) => Status::silent(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::mock_i2c::{MockI2c, NACK, Unresponsive};

    type Mock = MockI2c<32>;

    fn seeded(time_bytes: [u8; 7]) -> Mock {
        Mock::new(|registers| registers[..7].copy_from_slice(&time_bytes))
    }

    fn sample() -> DateTime {
        DateTime {
            year: 2026,
            month: 12,
            date: 30,
            weekday: 3,
            hour: 23,
            minute: 59,
            second: 58,
        }
    }

    #[test]
    fn write_then_read_round_trips_a_24_hour_time() {
        let mut rtc = Ds3231::new(Mock::new(|_| {}), DS3231_I2C_ADDR);
        let time = sample();
        rtc.set_time(&time).expect("write");
        assert_eq!(rtc.read_time().expect("read"), time);
        assert_eq!(rtc.i2c.registers[2], 0x23);
        assert_eq!(rtc.i2c.registers[5], 0x12);
    }

    #[test]
    fn century_bit_carries_years_from_2100() {
        let mut rtc = Ds3231::new(
            seeded([0x00, 0x30, 0x12, 0x01, 0x15, 0x81, 0x05]),
            DS3231_I2C_ADDR,
        );
        let time = rtc.read_time().expect("read");
        assert_eq!((time.year, time.month), (2105, 1));
        let mut target = sample();
        target.year = 2101;
        rtc.set_time(&target).expect("write");
        assert_eq!(rtc.i2c.registers[5] & MONTH_CENTURY, MONTH_CENTURY);
        assert_eq!(rtc.i2c.registers[5] & 0x1F, 0x12);
        assert_eq!(rtc.i2c.registers[6], 0x01);
        assert_eq!(rtc.read_time().expect("read").year, 2101);
    }

    #[test]
    fn twelve_hour_pm_maps_to_24_hour_and_noon_is_noon() {
        let cases = [
            (0x40 | 0x12, 0), // 12 AM
            (0x40 | 0x01, 1),
            (0x40 | 0x20 | 0x12, 12), // 12 PM
            (0x40 | 0x20 | 0x01, 13),
            (0x40 | 0x20 | 0x11, 23),
        ];
        for (register, expected) in cases {
            let mut rtc = Ds3231::new(
                seeded([0x00, 0x00, register, 0x01, 0x01, 0x01, 0x26]),
                DS3231_I2C_ADDR,
            );
            assert_eq!(
                rtc.read_time().expect("read").hour,
                expected,
                "{register:#04x}"
            );
        }
    }

    #[test]
    fn invalid_bcd_digits_and_ranges_are_rejected() {
        for broken in [
            [0x6A, 0x00, 0x00, 0x01, 0x01, 0x01, 0x26],
            [0x00, 0x60, 0x00, 0x01, 0x01, 0x01, 0x26],
            [0x00, 0x00, 0x24, 0x01, 0x01, 0x01, 0x26],
            [0x00, 0x00, 0x00, 0x00, 0x01, 0x01, 0x26],
            [0x00, 0x00, 0x00, 0x08, 0x01, 0x01, 0x26],
            [0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x26],
            [0x00, 0x00, 0x00, 0x01, 0x32, 0x01, 0x26],
            [0x00, 0x00, 0x00, 0x01, 0x01, 0x13, 0x26],
            [0x00, 0x00, 0x00, 0x01, 0x01, 0x01, 0x9A],
        ] {
            let mut rtc = Ds3231::new(seeded(broken), DS3231_I2C_ADDR);
            assert_eq!(rtc.read_time(), Err(Error::InvalidBcd), "{broken:?}");
        }
        let mut rtc = Ds3231::new(Mock::new(|_| {}), DS3231_I2C_ADDR);
        let mut bad = sample();
        bad.hour = 24;
        assert_eq!(rtc.set_time(&bad), Err(Error::InvalidTime));
        bad = sample();
        bad.year = 1999;
        assert_eq!(rtc.set_time(&bad), Err(Error::InvalidTime));
        bad = sample();
        bad.date = 31;
        bad.month = 2;
        assert_eq!(rtc.set_time(&bad), Err(Error::InvalidTime));
    }

    #[test]
    fn oscillator_stop_flag_turns_check_into_refused() {
        let mut rtc = Ds3231::new(
            Mock::new(|r| r[REG_STATUS as usize] = 0x80),
            DS3231_I2C_ADDR,
        );
        assert!(rtc.oscillator_stopped().expect("status"));
        assert_eq!(rtc.check(), Status::refused("oscillator stopped"));
        rtc.clear_oscillator_flag().expect("clear");
        assert_eq!(rtc.read_status_raw(), 0x00);
        assert_eq!(rtc.check(), Status::answered());
    }

    #[test]
    fn temperature_is_signed_quarters_converted_to_hundredths() {
        let mut rtc = Ds3231::new(Mock::new(|_| {}), DS3231_I2C_ADDR);
        rtc.i2c.registers[REG_TEMP as usize] = 0x1A;
        rtc.i2c.registers[REG_TEMP as usize + 1] = 0x40;
        assert_eq!(rtc.temperature_centi_c().expect("temp"), 2625);
        rtc.i2c.registers[REG_TEMP as usize] = 0xEC;
        rtc.i2c.registers[REG_TEMP as usize + 1] = 0x00;
        assert_eq!(rtc.temperature_centi_c().expect("temp"), -2000);
    }

    #[test]
    fn transfer_failure_is_a_bus_error_and_silent_check() {
        let mut rtc = Ds3231::new(Unresponsive, DS3231_I2C_ADDR);
        assert_eq!(rtc.read_time(), Err(Error::Bus(NACK)));
        assert_eq!(rtc.check(), Status::silent());
        assert_eq!(rtc.id(), Some(Address::new(DS3231_I2C_ADDR)));
    }

    impl Ds3231<Mock> {
        fn read_status_raw(&mut self) -> u8 {
            self.i2c.registers[REG_STATUS as usize]
        }
    }
}
