use embedded_hal::i2c::I2c;

use super::register_seq;
use register_seq::{Step, merge, write};

/// Datasheet 2.1: the seven-bit write address.
pub const ES8311_I2C_ADDR: u8 = 0x18;
/// The same part with its address pin strapped high.
pub const ES8311_I2C_ADDR_ALT: u8 = 0x19;

const REG_RESET: u8 = 0x00;
const REG_CLK_ENABLE: u8 = 0x01;
const REG_CLK_DIV_MULT: u8 = 0x02;
const REG_CLK_ADC: u8 = 0x03;
const REG_CLK_DAC_OSR: u8 = 0x04;
const REG_CLK_ADC_DAC_DIV: u8 = 0x05;
const REG_CLK_BCLK: u8 = 0x06;
const REG_CLK_LRCK_H: u8 = 0x07;
const REG_CLK_LRCK_L: u8 = 0x08;
const REG_SDP_DAC: u8 = 0x09;
const REG_SYSTEM_0B: u8 = 0x0B;
const REG_SYSTEM_0C: u8 = 0x0C;
const REG_SYSTEM_0D: u8 = 0x0D;
const REG_SYSTEM_0E: u8 = 0x0E;
const REG_SYSTEM_10: u8 = 0x10;
const REG_SYSTEM_11: u8 = 0x11;
const REG_SYSTEM_12: u8 = 0x12;
const REG_SYSTEM_13: u8 = 0x13;
const REG_SYSTEM_14: u8 = 0x14;
const REG_ADC_15: u8 = 0x15;
const REG_ADC_16: u8 = 0x16;
const REG_ADC_17: u8 = 0x17;
const REG_ADC_1B: u8 = 0x1B;
const REG_ADC_1C: u8 = 0x1C;
const REG_DAC_MUTE: u8 = 0x31;
const REG_DAC_VOLUME: u8 = 0x32;
const REG_DAC_RAMP: u8 = 0x37;
const REG_GPIO: u8 = 0x44;
const REG_GP: u8 = 0x45;
const REG_CHIP_ID1: u8 = 0xFD;
const REG_CHIP_ID2: u8 = 0xFE;

/// The clock and rate this part is configured from the table's row for.
pub use super::audio_clock::{MCLK_HZ, SAMPLE_RATE_HZ};

const RESET_DIGITAL: u8 = 0x80;
const MASTER_BIT: u8 = 0x40;

const CLOCKS_ALL_RUN: u8 = 0x3F;
const MCLK_SOURCE_MASK: u8 = 0x80;
const MCLK_INVERT_MASK: u8 = 0x40;
const BCLK_INVERT_MASK: u8 = 0x20;
const BCLK_DIV_MASK: u8 = 0x1F;
const CLOCK_FIELD_MASK: u8 = 0xF0;

// The 12288000/48000 row of the reference driver's clock table: pre-divider 1, pre-multiplier
// 1, ADC and DAC divide 1, no fractional part, LRCK 0x00:0xFF, BCLK divide 4, OSR 0x10 on both
// converters. With a 12.288 MHz MCLK that is exactly 48 kHz, the same row the capture half uses.
const COEFF_48K: Coeff = Coeff {
    pre_div: 1,
    pre_multi: 1,
    adc_div: 1,
    dac_div: 1,
    fs_mode: 0,
    lrck_h: 0,
    lrck_l: 0xFF,
    bclk_div: 4,
    adc_osr: 0x10,
    dac_osr: 0x10,
};

struct Coeff {
    pre_div: u8,
    pre_multi: u8,
    adc_div: u8,
    dac_div: u8,
    fs_mode: u8,
    lrck_h: u8,
    lrck_l: u8,
    bclk_div: u8,
    adc_osr: u8,
    dac_osr: u8,
}

impl Coeff {
    const fn div_mult(self) -> u8 {
        let multiplier = match self.pre_multi {
            1 => 0,
            2 => 1,
            4 => 2,
            _ => 3,
        };
        ((self.pre_div - 1) << 5) | (multiplier << 3)
    }

    const fn adc_dac_div(self) -> u8 {
        ((self.adc_div - 1) << 4) | (self.dac_div - 1)
    }

    const fn adc(self) -> u8 {
        (self.fs_mode << 6) | self.adc_osr
    }

    const fn dac_osr(self) -> u8 {
        self.dac_osr
    }

    const fn bclk(self) -> u8 {
        if self.bclk_div < 19 {
            self.bclk_div - 1
        } else {
            self.bclk_div
        }
    }
}

// The serial ports: bit 6 is the run bit, bits 3-2 the word width (0b11 = 16 bit, what the
// host emits), bits 1-0 the frame (0b00 = standard I2S, Philips mode). A width left at its
// power-on value is not to be trusted: a DAC told 24 bit treats each 16-bit host frame as a
// different word and holds its output silent. Writes are masked because the DAC is the only
// port this board runs, and a whole-byte write would carry the ADC's power-on bits into it.
const SDP_RUN_MASK: u8 = 0x40;
const SDP_WIDTH_MASK: u8 = 0x0C;
const SDP_16_BIT: u8 = 0x0C;
const SDP_FRAME_MASK: u8 = 0x03;
const SDP_I2S: u8 = 0x00;

/// DAC volume: 0x00 is −95.5 dB, 0xBF is 0 dB, 0xFF is +32 dB, in 0.5 dB steps. The page's
/// top stops at −6 dB because the DAC's unity step drives the small power amp into clipping on
/// full-scale tones; the bring-up's audible default sits inside that range.
pub const DAC_VOLUME_MIN: u8 = 0x5B;
pub const DAC_VOLUME_MAX: u8 = 0xB3;
/// Sixty per cent: −23.5 dB on the −50…−6 dB segment, the level the bring-up keeps until the
/// page moves the slider.
pub const DAC_VOLUME_60: u8 = volume_level(60);

const fn volume_level(percent: u8) -> u8 {
    let percent = if percent > 100 { 100 } else { percent } as u32;
    let span = (DAC_VOLUME_MAX - DAC_VOLUME_MIN) as u32;
    (DAC_VOLUME_MIN as u32 + (percent * span + 50) / 100) as u8
}

const DAC_MUTE_FIELD: u8 = 0x60;
const DAC_MUTED: u8 = 0x60;

/// The chip ID as the part reports it. Checked rather than trusted: the address is the one
/// thing on this bus a board can get wrong silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChipId {
    pub first: u8,
    pub second: u8,
}

impl ChipId {
    pub const EXPECTED: Self = Self {
        first: 0x83,
        second: 0x11,
    };

    pub fn is_expected(self) -> bool {
        self == Self::EXPECTED
    }
}

const BRING_UP_NOISE_IMMUNITY: &[Step] = &[write(REG_GPIO, 0x08), write(REG_GPIO, 0x08)];

const BRING_UP_POWER_ON: &[Step] = &[
    write(REG_CLK_ENABLE, 0x30),
    write(REG_CLK_DIV_MULT, 0x00),
    write(REG_CLK_ADC, 0x10),
    write(REG_ADC_16, 0x24),
    write(REG_CLK_DAC_OSR, 0x10),
    write(REG_CLK_ADC_DAC_DIV, 0x00),
    write(REG_SYSTEM_0B, 0x00),
    write(REG_SYSTEM_0C, 0x00),
    write(REG_SYSTEM_10, 0x1F),
    write(REG_SYSTEM_11, 0x7F),
];

const BRING_UP_SLAVE: &[Step] = &[
    write(REG_RESET, RESET_DIGITAL),
    merge(REG_RESET, MASTER_BIT, 0x00),
    write(REG_CLK_ENABLE, CLOCKS_ALL_RUN),
];

const BRING_UP_CLOCKS: &[Step] = &[
    merge(REG_CLK_ENABLE, MCLK_SOURCE_MASK, 0x00),
    merge(REG_CLK_ENABLE, MCLK_INVERT_MASK, 0x00),
    merge(REG_CLK_DIV_MULT, 0x07, COEFF_48K.div_mult()),
    write(REG_CLK_ADC_DAC_DIV, COEFF_48K.adc_dac_div()),
    merge(REG_CLK_ADC, CLOCK_FIELD_MASK, COEFF_48K.adc()),
    merge(REG_CLK_DAC_OSR, CLOCK_FIELD_MASK, COEFF_48K.dac_osr()),
    merge(REG_CLK_LRCK_H, 0xC0, COEFF_48K.lrck_h),
    write(REG_CLK_LRCK_L, COEFF_48K.lrck_l),
    merge(REG_CLK_BCLK, BCLK_DIV_MASK, COEFF_48K.bclk()),
    merge(REG_CLK_BCLK, BCLK_INVERT_MASK, 0x00),
];

// The DAC's serial port in standard I2S, the mixed-signal and gain defaults, and the analog
// power-up. The frame is merged so the run state and width the bring-up has not committed to
// stay as the part holds them; `START` pins the width to 16 bit as the port leaves reset.
const BRING_UP_DAC: &[Step] = &[
    merge(REG_SDP_DAC, SDP_FRAME_MASK, SDP_I2S),
    write(REG_SYSTEM_13, 0x10),
    write(REG_ADC_1B, 0x0A),
    write(REG_ADC_1C, 0x6A),
];

const BRING_UP: &[&[Step]] = &[
    BRING_UP_NOISE_IMMUNITY,
    BRING_UP_POWER_ON,
    BRING_UP_SLAVE,
    BRING_UP_CLOCKS,
    BRING_UP_DAC,
];

const START: &[Step] = &[
    merge(
        REG_SDP_DAC,
        SDP_RUN_MASK | SDP_FRAME_MASK | SDP_WIDTH_MASK,
        SDP_16_BIT,
    ),
    write(REG_ADC_17, 0xBF),
    write(REG_SYSTEM_0E, 0x02),
    write(REG_SYSTEM_12, 0x00),
    write(REG_SYSTEM_14, 0x1A),
    write(REG_SYSTEM_0D, 0x01),
    write(REG_ADC_15, 0x40),
    write(REG_DAC_RAMP, 0x08),
    write(REG_GP, 0x00),
    write(REG_GPIO, 0x58),
    merge(REG_DAC_MUTE, DAC_MUTE_FIELD, 0x00),
];

/// What playback needs from a codec driver: the mute latch and nothing else.
pub trait Mute {
    type MuteError;

    fn set_muted(&mut self, muted: bool) -> Result<(), Self::MuteError>;
}

impl<D: I2c> Mute for Es8311<D> {
    type MuteError = Es8311Error<D::Error>;

    fn set_muted(&mut self, muted: bool) -> Result<(), Es8311Error<D::Error>> {
        Es8311::write_mute_latch(self, muted)
    }
}

/// What playback needs from the codec: the mute latch, and a bring-up it can retry.
pub trait StartableCodec: Mute {
    /// Brings the part up if it is not running, trying the alternate address when the primary
    /// does not answer. The returned words are the page's, naming behaviour, not internals.
    fn ensure_started(&mut self) -> Result<(), &'static str>;

    /// Whether the part answered its bring-up and is running.
    fn online(&self) -> bool;

    /// The board's words for why the part is not running, when it is not.
    fn fault(&self) -> Option<&'static str>;

    /// Sets the output level in percent; a part with no level control keeps its own.
    fn set_volume(&mut self, percent: u8) -> Result<(), &'static str> {
        let _ = percent;
        Ok(())
    }
}

impl<D: I2c> StartableCodec for Es8311<D> {
    fn ensure_started(&mut self) -> Result<(), &'static str> {
        if self.running {
            return Ok(());
        }
        let original = self.addr;
        for addr in core::iter::once(original).chain(self.alternate) {
            self.addr = addr;
            if !self.chip_id().is_ok_and(ChipId::is_expected) {
                continue;
            }
            return match self.init() {
                Ok(()) => {
                    if self.fault.is_some() {
                        log::info!("[PLAY] codec answered after retry");
                    }
                    self.fault = None;
                    Ok(())
                }
                Err(_) => {
                    self.addr = original;
                    if self.fault.is_none() {
                        log::warn!(
                            "[PLAY] codec answered but its bring-up did not, retrying later"
                        );
                    }
                    self.fault = Some("the codec answered but its bring-up did not");
                    Err("the codec answered but its bring-up did not")
                }
            };
        }
        self.addr = original;
        if self.fault.is_none() {
            log::warn!("[PLAY] codec did not answer on I2C, retrying later");
        }
        self.fault = Some("the codec did not answer on I2C");
        Err("the codec did not answer on I2C")
    }

    fn online(&self) -> bool {
        self.running
    }

    fn fault(&self) -> Option<&'static str> {
        self.fault
    }

    fn set_volume(&mut self, percent: u8) -> Result<(), &'static str> {
        Es8311::write_volume(self, percent).map_err(|_| "the codec stopped answering on I2C")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Es8311Error<E> {
    Bus(E),
}

impl<E> From<E> for Es8311Error<E> {
    fn from(error: E) -> Self {
        Self::Bus(error)
    }
}

pub struct Es8311<D> {
    i2c: D,
    addr: u8,
    /// The same part with its address pin strapped the other way, for a board that does not
    /// know which strap it got until one of them answers.
    alternate: Option<u8>,
    running: bool,
    /// The page's level, kept so a bring-up or retry restores it instead of the default.
    volume: u8,
    /// Why the last bring-up attempt failed, kept so a page can name it without trying again.
    fault: Option<&'static str>,
}

impl<D: I2c> Es8311<D> {
    pub const fn new(i2c: D, addr: u8) -> Self {
        Self {
            i2c,
            addr,
            alternate: None,
            running: false,
            volume: 60,
            fault: None,
        }
    }

    /// A part whose address strap is not known in advance: the bring-up tries `addr` and
    /// then `alternate`, and keeps whichever one answers.
    pub const fn with_alternate(i2c: D, addr: u8, alternate: u8) -> Self {
        Self {
            i2c,
            addr,
            alternate: Some(alternate),
            running: false,
            volume: 60,
            fault: None,
        }
    }

    /// Reads the part's ID registers.
    pub fn chip_id(&mut self) -> Result<ChipId, Es8311Error<D::Error>> {
        Ok(ChipId {
            first: register_seq::read_reg(&mut self.i2c, self.addr, REG_CHIP_ID1)?,
            second: register_seq::read_reg(&mut self.i2c, self.addr, REG_CHIP_ID2)?,
        })
    }

    /// Brings the part up and starts its DAC.
    pub fn init(&mut self) -> Result<(), Es8311Error<D::Error>> {
        if self.running {
            return Ok(());
        }
        register_seq::run(&mut self.i2c, self.addr, BRING_UP)?;
        self.start()?;
        self.running = true;
        Ok(())
    }

    /// Releases the DAC out of reset at the page's saved level, unmuted.
    pub fn start(&mut self) -> Result<(), Es8311Error<D::Error>> {
        register_seq::run(&mut self.i2c, self.addr, &[START])?;
        let volume = self.volume;
        self.write_volume(volume)
    }

    /// Sets the DAC level as a percentage of the codec's usable range, and keeps it so the
    /// next bring-up or retry comes back at the same level.
    pub fn write_volume(&mut self, percent: u8) -> Result<(), Es8311Error<D::Error>> {
        let percent = percent.min(100);
        self.volume = percent;
        let level = volume_level(percent);
        Ok(register_seq::run(
            &mut self.i2c,
            self.addr,
            &[&[write(REG_DAC_VOLUME, level)]],
        )?)
    }

    /// Latches the DAC output quiet, or audible again.
    pub fn write_mute_latch(&mut self, muted: bool) -> Result<(), Es8311Error<D::Error>> {
        let value = if muted { DAC_MUTED } else { 0x00 };
        Ok(register_seq::update(
            &mut self.i2c,
            self.addr,
            merge(REG_DAC_MUTE, DAC_MUTE_FIELD, value),
        )?)
    }
}

impl<D: I2c> crate::hardware::Named for Es8311<D> {
    const NAME: &'static str = "speaker";
}

impl<D: I2c> crate::hardware::SelfCheck for Es8311<D> {
    fn name(&self) -> &'static str {
        "speaker"
    }

    fn id(&self) -> Option<crate::hardware::Address> {
        Some(crate::hardware::Address::new(self.addr))
    }

    fn check(&mut self) -> crate::hardware::Status {
        use crate::hardware::Status;
        match self.chip_id() {
            Err(_) => Status::silent(),
            Ok(id) if !id.is_expected() => Status::refused("not an ES8311"),
            Ok(_) if !self.running => Status::refused("not running"),
            Ok(_) => Status::answered(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::components::mock_i2c::{MockI2c, NACK, Unresponsive};

    type Mock = MockI2c<0xFF>;

    fn mock() -> Mock {
        Mock::new(|registers| {
            registers[REG_RESET as usize] = 0x00;
            registers[REG_CLK_ENABLE as usize] = 0x00;
            registers[REG_SDP_DAC as usize] = 0x83;
            registers[REG_DAC_MUTE as usize] = 0x01;
            registers[REG_CLK_ADC as usize] = 0x80;
            registers[REG_CLK_DAC_OSR as usize] = 0x80;
            registers[REG_CLK_BCLK as usize] = 0xE0;
            registers[REG_CLK_LRCK_H as usize] = 0xC0;
            registers[REG_CHIP_ID1 as usize] = 0x83;
            registers[REG_CHIP_ID2 as usize] = 0x11;
        })
    }

    fn codec() -> Es8311<Mock> {
        Es8311::new(mock(), ES8311_I2C_ADDR)
    }

    fn settle() -> Es8311<Mock> {
        let mut codec = codec();
        codec.init().expect("init");
        codec
    }

    #[test]
    fn a_codec_that_nacked_its_bring_up_starts_on_a_later_attempt() {
        let mut codec = codec();
        codec.i2c.fail_at = Some(0);
        assert_eq!(
            codec.ensure_started(),
            Err("the codec answered but its bring-up did not")
        );
        assert!(!codec.online());
        assert_eq!(
            codec.fault(),
            Some("the codec answered but its bring-up did not")
        );

        codec.i2c.fail_at = None;
        codec.ensure_started().expect("the retry starts the part");
        assert!(codec.online());
        assert_eq!(codec.fault(), None);
    }

    #[test]
    fn a_silent_part_is_named_as_not_answering() {
        let mut codec = Es8311::new(Unresponsive, ES8311_I2C_ADDR);
        assert_eq!(
            codec.ensure_started(),
            Err("the codec did not answer on I2C")
        );
        assert_eq!(codec.fault(), Some("the codec did not answer on I2C"));
        assert!(!codec.online());
    }

    #[test]
    fn the_noise_immunity_write_is_issued_twice() {
        let codec = settle();
        assert_eq!(codec.i2c.trace[0], (REG_GPIO, 0x08));
        assert_eq!(codec.i2c.trace[1], (REG_GPIO, 0x08));
    }

    #[test]
    fn the_part_runs_as_a_slave_of_the_host_clocks() {
        let codec = settle();
        for value in codec.i2c.writes_of(REG_RESET) {
            assert_eq!(value & MASTER_BIT, 0x00, "the part was left a clock master");
            assert_eq!(value & RESET_DIGITAL, RESET_DIGITAL);
        }
    }

    #[test]
    fn the_clock_manager_keeps_every_gate_open_through_the_row_write() {
        let codec = settle();
        assert_eq!(
            codec.i2c.writes_of(REG_CLK_ENABLE).last().copied(),
            Some(CLOCKS_ALL_RUN)
        );
    }

    #[test]
    fn the_row_produces_12_288_mhz_over_256_at_48_khz() {
        assert_eq!(
            MCLK_HZ / (u32::from(COEFF_48K.lrck_l) + 1),
            SAMPLE_RATE_HZ,
            "the LRCK divider does not turn this MCLK into the board's sample rate"
        );
        assert_eq!(COEFF_48K.div_mult() & 0x07, 0x00);
        assert_eq!(COEFF_48K.adc_dac_div(), 0x00);
        assert_eq!(COEFF_48K.bclk(), 3);
    }

    #[test]
    fn the_row_lands_the_bytes_the_reference_driver_writes() {
        let codec = settle();
        assert_eq!(codec.i2c.writes_of(REG_CLK_ADC).last().copied(), Some(0x10));
        assert_eq!(
            codec.i2c.writes_of(REG_CLK_DAC_OSR).last().copied(),
            Some(0x10)
        );
        assert_eq!(
            codec.i2c.writes_of(REG_CLK_BCLK).last().copied(),
            Some(0xC3),
            "the BCLK write either lost a bit the divider sits under or inverted BCLK"
        );
    }

    #[test]
    fn the_dac_port_starts_in_standard_i2s_16_bit_with_its_run_bit_clear() {
        let codec = settle();
        let port = *codec.i2c.writes_of(REG_SDP_DAC).last().expect("port write");
        assert_eq!(port & SDP_FRAME_MASK, SDP_I2S);
        assert_eq!(
            port & SDP_WIDTH_MASK,
            SDP_16_BIT,
            "the DAC port was left at a word width that swallows the host's 16-bit frames"
        );
        assert_eq!(port & SDP_RUN_MASK, 0x00, "the DAC port was left in reset");
    }

    #[test]
    fn a_volume_percentage_slides_inside_the_usable_range() {
        let mut codec = settle();
        codec.write_volume(0).expect("volume");
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_VOLUME).last().copied(),
            Some(DAC_VOLUME_MIN)
        );
        codec.write_volume(60).expect("volume");
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_VOLUME).last().copied(),
            Some(DAC_VOLUME_60)
        );
        codec.write_volume(100).expect("volume");
        // Percent maps onto −50 dB … −6 dB: the top leaves the power amp its headroom, so the
        // slider's last step is loud without asking the codec for unity.
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_VOLUME).last().copied(),
            Some(DAC_VOLUME_MAX)
        );
        assert!(DAC_VOLUME_MAX < 0xBF, "the top of the slider reached unity");
        codec.write_volume(200).expect("volume");
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_VOLUME).last().copied(),
            Some(DAC_VOLUME_MAX),
            "anything past 100% has to clamp at the top of the usable range"
        );
    }

    #[test]
    fn a_level_set_before_a_bring_up_survives_it() {
        let mut codec = codec();
        codec.write_volume(30).expect("volume");
        codec.init().expect("init");
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_VOLUME).last().copied(),
            Some(volume_level(30)),
            "the bring-up reset the page's level to the default"
        );
    }

    #[test]
    fn the_start_sequence_runs_the_dac_quiet_and_unmuted() {
        let codec = settle();
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_VOLUME).last().copied(),
            Some(DAC_VOLUME_60)
        );
        let mute = *codec
            .i2c
            .writes_of(REG_DAC_MUTE)
            .last()
            .expect("mute write");
        assert_eq!(
            mute & DAC_MUTE_FIELD,
            0x00,
            "the bring-up left the DAC muted"
        );
        assert_eq!(
            mute & 0x01,
            0x01,
            "the bring-up cleared a bit it did not own"
        );
    }

    #[test]
    fn init_is_idempotent() {
        let mut codec = codec();
        codec.init().expect("init");
        let after_init = codec.i2c.trace.len();
        codec.init().expect("second init");
        assert_eq!(
            codec.i2c.trace.len(),
            after_init,
            "init reset a running part"
        );
    }

    #[test]
    fn muting_latches_the_soft_mute_and_unmuting_releases_only_it() {
        let mut codec = settle();
        codec.set_muted(true).expect("mute");
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_MUTE).last().copied(),
            Some(0x01 | DAC_MUTED)
        );
        codec.set_muted(false).expect("unmute");
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_MUTE).last().copied(),
            Some(0x01),
            "unmuting cleared a bit the latch does not own"
        );
    }

    #[test]
    fn a_mute_does_not_disturb_a_running_sound() {
        let mut codec = settle();
        let volume_before = codec.i2c.writes_of(REG_DAC_VOLUME).last().copied();
        codec.set_muted(true).expect("mute");
        assert_eq!(
            codec.i2c.writes_of(REG_DAC_VOLUME).last().copied(),
            volume_before
        );
    }

    #[test]
    fn a_wrong_chip_id_is_reported_rather_than_accepted() {
        let mut codec = codec();
        assert!(codec.chip_id().expect("id").is_expected());
        codec.i2c.registers[REG_CHIP_ID2 as usize] = 0x12;
        assert!(!codec.chip_id().expect("id").is_expected());
    }

    #[test]
    fn a_bus_error_during_the_sequence_is_reported() {
        let mut codec = codec();
        codec.i2c.fail_at = Some(0);
        assert_eq!(codec.init(), Err(Es8311Error::Bus(NACK)));
    }

    #[test]
    fn a_bus_error_while_latching_the_mute_is_reported() {
        let mut codec = settle();
        let writes = codec.i2c.trace.len();
        codec.i2c.fail_at = Some(writes);
        assert_eq!(codec.set_muted(true), Err(Es8311Error::Bus(NACK)));
    }

    #[test]
    fn a_self_check_names_the_part_and_the_address_it_answers_on() {
        use crate::hardware::{Address, SelfCheck};

        let codec = codec();
        assert_eq!(codec.name(), "speaker");
        assert_eq!(codec.id(), Some(Address::new(ES8311_I2C_ADDR)));
    }

    #[test]
    fn a_self_check_tells_a_wrong_chip_from_a_silent_one() {
        use crate::hardware::{SelfCheck, Status};

        assert_eq!(codec().check(), Status::refused("not running"));
        assert_eq!(settle().check(), Status::answered());

        let mut wrong = Es8311::new(
            Mock::new(|registers| {
                registers[REG_CHIP_ID1 as usize] = 0x00;
                registers[REG_CHIP_ID2 as usize] = 0x00;
            }),
            ES8311_I2C_ADDR,
        );
        assert_eq!(wrong.check(), Status::refused("not an ES8311"));

        let mut absent = Es8311::new(Unresponsive, ES8311_I2C_ADDR);
        assert_eq!(absent.check(), Status::silent());
    }
}
