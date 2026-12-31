use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

use crate::hardware::{Address, SelfCheck, Status};

pub const PCF8591_I2C_ADDR: u8 = 0x48;

/// Bit 6 enables the analog output and, per the datasheet, keeps the internal oscillator
/// running; after power-on reset both are off, so without it the ADC stays at 0x80.
const CONTROL_DAC_ENABLE: u8 = 0x40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channel {
    Ain0,
    Ain1,
    Ain2,
    Ain3,
}

impl Channel {
    const fn bits(self) -> u8 {
        match self {
            Self::Ain0 => 0,
            Self::Ain1 => 1,
            Self::Ain2 => 2,
            Self::Ain3 => 3,
        }
    }
}

pub struct Pcf8591<D: I2c> {
    i2c: D,
    addr: u8,
}

impl<D: I2c> Pcf8591<D> {
    pub fn new(i2c: D, addr: u8) -> Self {
        Self { i2c, addr }
    }

    /// Selects one input and returns the fresh conversion. A single-byte read flushes the
    /// previous result and starts the new conversion; the chip needs ~100 µs, so wait before
    /// the second single-byte read collects it.
    pub fn read_adc(&mut self, channel: Channel, delay: &mut impl DelayNs) -> Result<u8, D::Error> {
        self.i2c
            .write(self.addr, &[CONTROL_DAC_ENABLE | channel.bits()])?;
        let mut flushed = [0u8; 1];
        self.i2c.read(self.addr, &mut flushed)?;
        delay.delay_ms(1);
        let mut value = [0u8; 1];
        self.i2c.read(self.addr, &mut value)?;
        Ok(value[0])
    }

    /// Reads all four inputs in channel order; any bus error aborts the rest so the caller
    /// keeps no partial sample.
    pub fn read_all(&mut self, delay: &mut impl DelayNs) -> Result<[u8; 4], D::Error> {
        Ok([
            self.read_adc(Channel::Ain0, delay)?,
            self.read_adc(Channel::Ain1, delay)?,
            self.read_adc(Channel::Ain2, delay)?,
            self.read_adc(Channel::Ain3, delay)?,
        ])
    }

    pub fn write_dac(&mut self, value: u8) -> Result<(), D::Error> {
        self.i2c.write(self.addr, &[CONTROL_DAC_ENABLE, value])
    }
}

impl<D: I2c> SelfCheck for Pcf8591<D> {
    fn name(&self) -> &'static str {
        "pcf8591"
    }

    fn id(&self) -> Option<Address> {
        Some(Address::new(self.addr))
    }

    fn check(&mut self) -> Status {
        match self
            .i2c
            .write(self.addr, &[CONTROL_DAC_ENABLE | Channel::Ain0.bits()])
        {
            Ok(()) => Status::answered(),
            Err(_) => Status::silent(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::mock_i2c::NACK;
    use alloc::vec;
    use alloc::vec::Vec;
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

    struct Delay;

    impl DelayNs for Delay {
        fn delay_ns(&mut self, _ns: u32) {}
    }

    struct Recording {
        writes: Vec<Vec<u8>>,
        reads: Vec<usize>,
        replies: [u8; 2],
        consumed: usize,
        fail: bool,
    }

    impl Recording {
        fn replying(replies: [u8; 2]) -> Self {
            Self {
                writes: Vec::new(),
                reads: Vec::new(),
                replies,
                consumed: 0,
                fail: false,
            }
        }
    }

    impl ErrorType for Recording {
        type Error = ErrorKind;
    }

    impl I2c for Recording {
        fn transaction(
            &mut self,
            _address: u8,
            operations: &mut [Operation<'_>],
        ) -> Result<(), Self::Error> {
            if self.fail {
                return Err(NACK);
            }
            for operation in operations {
                match operation {
                    Operation::Write(bytes) => self.writes.push(bytes.to_vec()),
                    Operation::Read(buffer) => {
                        self.reads.push(buffer.len());
                        for slot in buffer.iter_mut() {
                            *slot = self.replies[self.consumed.min(1)];
                            self.consumed += 1;
                        }
                    }
                }
            }
            Ok(())
        }
    }

    /// Datasheet behaviour for one reading: the control write picks the channel, the first
    /// byte read returns the previous conversion and starts the next one, and conversions only
    /// advance while bit 6 keeps the oscillator running.
    struct EmulatedPcf {
        inputs: [u8; 4],
        control: u8,
        converted: u8,
        dac: Option<u8>,
    }

    impl EmulatedPcf {
        fn new(inputs: [u8; 4]) -> Self {
            Self {
                inputs,
                control: 0,
                converted: 0x80,
                dac: None,
            }
        }

        fn convert(&mut self) {
            self.converted = if self.control & CONTROL_DAC_ENABLE != 0 {
                self.inputs[usize::from(self.control & 3)]
            } else {
                0x80
            };
        }
    }

    impl ErrorType for EmulatedPcf {
        type Error = ErrorKind;
    }

    impl I2c for EmulatedPcf {
        fn transaction(
            &mut self,
            _address: u8,
            operations: &mut [Operation<'_>],
        ) -> Result<(), Self::Error> {
            for operation in operations {
                match operation {
                    Operation::Write(bytes) => {
                        if let Some((&control, rest)) = bytes.split_first() {
                            self.control = control;
                            if let Some(&value) = rest.first() {
                                self.dac = Some(value);
                            }
                        }
                    }
                    Operation::Read(buffer) => {
                        for slot in buffer.iter_mut() {
                            *slot = self.converted;
                            self.convert();
                        }
                    }
                }
            }
            Ok(())
        }
    }

    #[test]
    fn a_stateful_chip_follows_each_input_and_needs_the_oscillator_bit() {
        let mut adc = Pcf8591::new(EmulatedPcf::new([0x11, 0x22, 0x33, 0x44]), PCF8591_I2C_ADDR);
        assert_eq!(
            adc.read_all(&mut Delay).expect("read"),
            [0x11, 0x22, 0x33, 0x44]
        );
        adc.i2c.inputs[0] = 0x99;
        assert_eq!(
            adc.read_adc(Channel::Ain0, &mut Delay).expect("read"),
            0x99,
            "turning the potentiometer moves the reading"
        );
        assert_eq!(adc.i2c.dac, None);

        let mut stopped =
            Pcf8591::new(EmulatedPcf::new([0x11, 0x22, 0x33, 0x44]), PCF8591_I2C_ADDR);
        stopped
            .i2c
            .transaction(0x48, &mut [Operation::Write(&[0x00])])
            .expect("write");
        let mut values = [0u8; 2];
        stopped
            .i2c
            .transaction(0x48, &mut [Operation::Read(&mut values)])
            .expect("read");
        assert_eq!(
            values,
            [0x80, 0x80],
            "without bit 6 the chip stays at the power-up value"
        );
    }

    #[test]
    fn each_channel_selects_its_own_control_bits_and_returns_the_second_read() {
        for (index, channel) in [Channel::Ain0, Channel::Ain1, Channel::Ain2, Channel::Ain3]
            .into_iter()
            .enumerate()
        {
            let mut adc = Pcf8591::new(Recording::replying([0xAA, 0x55]), PCF8591_I2C_ADDR);
            assert_eq!(adc.read_adc(channel, &mut Delay).expect("read"), 0x55);
            assert_eq!(adc.i2c.writes, vec![vec![0x40 | index as u8]]);
            assert_eq!(adc.i2c.reads, vec![1, 1]);
        }
    }

    #[test]
    fn first_read_is_discarded_as_the_previous_conversion() {
        let mut adc = Pcf8591::new(Recording::replying([0xA5, 0x5A]), PCF8591_I2C_ADDR);
        assert_eq!(adc.read_adc(Channel::Ain2, &mut Delay).expect("read"), 0x5A);
        assert_eq!(adc.i2c.reads, vec![1, 1]);
        assert_eq!(adc.i2c.writes, vec![vec![0x42]]);
    }

    #[test]
    fn read_all_selects_all_four_channels_in_order() {
        let mut adc = Pcf8591::new(Recording::replying([0xA5, 0x5A]), PCF8591_I2C_ADDR);
        assert_eq!(adc.read_all(&mut Delay).expect("read"), [0x5A; 4]);
        assert_eq!(
            adc.i2c.writes,
            vec![vec![0x40], vec![0x41], vec![0x42], vec![0x43]]
        );
        assert_eq!(adc.i2c.reads, vec![1; 8]);
    }

    #[test]
    fn dac_write_sends_the_enable_bit_and_the_value() {
        let mut adc = Pcf8591::new(Recording::replying([0, 0]), PCF8591_I2C_ADDR);
        adc.write_dac(0x80).expect("write");
        assert_eq!(adc.i2c.writes, vec![vec![0x40, 0x80]]);
    }

    #[test]
    fn a_nack_reports_silent_and_propagates_the_bus_error() {
        let mut adc = Pcf8591::new(Recording::replying([0, 0]), PCF8591_I2C_ADDR);
        adc.i2c.fail = true;
        assert_eq!(adc.read_adc(Channel::Ain0, &mut Delay), Err(NACK));
        assert_eq!(adc.check(), Status::silent());
        assert_eq!(adc.id(), Some(Address::new(PCF8591_I2C_ADDR)));
    }

    #[test]
    fn check_answers_when_the_device_acks() {
        let mut adc = Pcf8591::new(Recording::replying([0, 0]), PCF8591_I2C_ADDR);
        assert_eq!(adc.check(), Status::answered());
    }
}
