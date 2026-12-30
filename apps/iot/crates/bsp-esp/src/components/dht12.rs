use embedded_hal::i2c::I2c;

use crate::hardware::{Address, SelfCheck, Status};

pub const DHT12_I2C_ADDR: u8 = 0x5C;

const REG_DATA: u8 = 0x00;
const SIGN: u8 = 0x80;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    pub humidity_rh_x10: u16,
    pub temperature_c_x10: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Bus(E),
    Checksum,
    InvalidData,
}

pub struct Dht12<D: I2c> {
    i2c: D,
    addr: u8,
}

impl<D: I2c> Dht12<D> {
    pub fn new(i2c: D, addr: u8) -> Self {
        Self { i2c, addr }
    }

    pub fn read(&mut self) -> Result<Reading, Error<D::Error>> {
        let mut bytes = [0u8; 5];
        self.i2c
            .write_read(self.addr, &[REG_DATA], &mut bytes)
            .map_err(Error::Bus)?;
        decode(&bytes)
    }
}

fn decode<E>(bytes: &[u8; 5]) -> Result<Reading, Error<E>> {
    let sum = bytes[0]
        .wrapping_add(bytes[1])
        .wrapping_add(bytes[2])
        .wrapping_add(bytes[3]);
    if sum != bytes[4] {
        return Err(Error::Checksum);
    }
    if bytes[1] > 9 || bytes[3] > 9 {
        return Err(Error::InvalidData);
    }
    let humidity_rh_x10 = u16::from(bytes[0]) * 10 + u16::from(bytes[1]);
    if humidity_rh_x10 > 1000 {
        return Err(Error::InvalidData);
    }
    let magnitude = i32::from(bytes[2] & !SIGN) * 10 + i32::from(bytes[3]);
    let temperature_c_x10 = if bytes[2] & SIGN != 0 {
        -magnitude
    } else {
        magnitude
    };
    Ok(Reading {
        humidity_rh_x10,
        temperature_c_x10,
    })
}

impl<D: I2c> SelfCheck for Dht12<D> {
    fn name(&self) -> &'static str {
        "dht12"
    }

    fn id(&self) -> Option<Address> {
        Some(Address::new(self.addr))
    }

    fn check(&mut self) -> Status {
        match self.read() {
            Ok(_) => Status::answered(),
            Err(Error::Checksum) => Status::refused("checksum mismatch"),
            Err(Error::InvalidData) => Status::refused("invalid data"),
            Err(Error::Bus(_)) => Status::silent(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::mock_i2c::{MockI2c, NACK, Unresponsive};

    fn with_data(data: [u8; 5]) -> Dht12<MockI2c<8>> {
        let i2c = MockI2c::new(|registers| registers[..5].copy_from_slice(&data));
        Dht12::new(i2c, DHT12_I2C_ADDR)
    }

    fn frame(data: [u8; 4]) -> [u8; 5] {
        let sum = data[0]
            .wrapping_add(data[1])
            .wrapping_add(data[2])
            .wrapping_add(data[3]);
        [data[0], data[1], data[2], data[3], sum]
    }

    #[test]
    fn positive_reading_decodes_integer_and_decimal_parts() {
        let mut dht = with_data(frame([45, 6, 23, 4]));
        let reading = dht.read().expect("read");
        assert_eq!(reading.humidity_rh_x10, 456);
        assert_eq!(reading.temperature_c_x10, 234);
    }

    #[test]
    fn sign_bit_makes_the_whole_temperature_negative() {
        let mut dht = with_data(frame([45, 6, SIGN | 10, 5]));
        let reading = dht.read().expect("read");
        assert_eq!(reading.humidity_rh_x10, 456);
        assert_eq!(reading.temperature_c_x10, -105);
    }

    #[test]
    fn checksum_mismatch_is_refused() {
        let mut payload = frame([45, 6, 23, 4]);
        payload[4] = payload[4].wrapping_add(1);
        let mut dht = with_data(payload);
        assert_eq!(dht.read(), Err(Error::Checksum));
        assert_eq!(dht.check(), Status::refused("checksum mismatch"));
    }

    #[test]
    fn decimal_digits_above_nine_are_rejected() {
        for (humidity_dec, temp_dec) in [(10, 4), (6, 10)] {
            let mut dht = with_data(frame([45, humidity_dec, 23, temp_dec]));
            assert_eq!(dht.read(), Err(Error::InvalidData));
            assert_eq!(dht.check(), Status::refused("invalid data"));
        }
    }

    #[test]
    fn humidity_above_full_scale_is_rejected() {
        let mut dht = with_data(frame([100, 1, 23, 4]));
        assert_eq!(dht.read(), Err(Error::InvalidData));
    }

    #[test]
    fn bus_failure_is_silent_and_keeps_the_address() {
        let mut dht = Dht12::new(Unresponsive, DHT12_I2C_ADDR);
        assert_eq!(dht.read(), Err(Error::Bus(NACK)));
        assert_eq!(dht.check(), Status::silent());
        assert_eq!(dht.id(), Some(Address::new(DHT12_I2C_ADDR)));
    }

    #[test]
    fn check_answers_on_a_valid_frame() {
        let mut dht = with_data(frame([45, 6, 23, 4]));
        assert_eq!(dht.check(), Status::answered());
    }
}
