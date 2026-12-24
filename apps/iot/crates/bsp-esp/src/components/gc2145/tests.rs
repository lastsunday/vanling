use super::registers::*;
use super::*;
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;
use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};

struct MockPart {
    page: u8,
    pointer: u8,
    registers: BTreeMap<(u8, u8), u8>,
    history: Vec<(u8, u8, u8)>,
    silent: bool,
}

impl MockPart {
    fn new() -> Self {
        let mut part = Self {
            page: PAGE_0,
            pointer: 0,
            registers: BTreeMap::new(),
            history: Vec::new(),
            silent: false,
        };
        part.seed_identity();
        part
    }

    fn seed_identity(&mut self) {
        self.registers
            .insert((PAGE_2, CHIP_ID_HIGH), (CHIP_ID >> 8) as u8);
        self.registers.insert((PAGE_2, CHIP_ID_LOW), CHIP_ID as u8);
    }

    fn get(&self, reg: u8) -> u8 {
        self.registers
            .get(&(self.page, reg))
            .copied()
            .unwrap_or_default()
    }

    fn pair(&self, high: u8, low: u8) -> u16 {
        u16::from(self.get(high)) << 8 | u16::from(self.get(low))
    }

    fn set(&mut self, reg: u8, value: u8) {
        self.history.push((self.page, reg, value));
        if reg == PAGE_SELECT {
            self.page = value & 0x07;
        }
        self.registers.insert((self.page, reg), value);
    }
}

struct MockI2c {
    part: MockPart,
}

impl ErrorType for MockI2c {
    type Error = ErrorKind;
}

impl I2c for MockI2c {
    fn read(&mut self, _address: u8, read: &mut [u8]) -> Result<(), Self::Error> {
        if self.part.silent {
            return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
        }
        let value = self.part.get(self.part.pointer);
        read.fill(value);
        Ok(())
    }

    fn write(&mut self, _address: u8, write: &[u8]) -> Result<(), Self::Error> {
        match write {
            [reg] => self.part.pointer = *reg,
            [reg, value] => {
                let (reg, value) = (*reg, *value);
                self.part.set(reg, value);
            }
            _ => {}
        }
        Ok(())
    }

    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        for operation in operations {
            match operation {
                Operation::Read(read) => self.read(address, read)?,
                Operation::Write(write) => self.write(address, write)?,
            }
        }
        Ok(())
    }
}

struct MockDelay {
    waited_ms: Vec<u32>,
}

impl MockDelay {
    fn new() -> Self {
        Self {
            waited_ms: Vec::new(),
        }
    }
}

impl DelayNs for MockDelay {
    fn delay_ns(&mut self, ns: u32) {
        self.waited_ms.push(ns / 1_000_000);
    }
}

fn sensor() -> Gc2145<MockI2c> {
    Gc2145::new(
        MockI2c {
            part: MockPart::new(),
        },
        GC2145_I2C_ADDR,
    )
}

fn table_entry(reg: u8) -> Option<u8> {
    let mut page = PAGE_0;
    let mut found = None;
    for (r, v) in POWER_ON_REGS {
        if *r == PAGE_SELECT && v & !PAGE_RESET_BIT <= 0x03 {
            page = v & 0x03;
            continue;
        }
        if *r == reg && page == PAGE_0 {
            found = Some(*v);
        }
    }
    found
}

#[test]
fn power_on_table_pins_the_entries_that_decide_the_picture() {
    assert_eq!(table_entry(REG_OUTPUT_FORMAT), Some(0x02));

    assert_eq!(
        (
            u16::from(table_entry(REG_OUT_WIN_WIDTH_HIGH).unwrap()) << 8
                | u16::from(table_entry(REG_OUT_WIN_WIDTH_LOW).unwrap()),
            u16::from(table_entry(REG_OUT_WIN_HEIGHT_HIGH).unwrap()) << 8
                | u16::from(table_entry(REG_OUT_WIN_HEIGHT_LOW).unwrap()),
        ),
        (POWER_ON_OUT_WIDTH, POWER_ON_OUT_HEIGHT)
    );

    assert_eq!(table_entry(0x12), Some(0x2e), "SH delay");
    assert_eq!(table_entry(0x1c), Some(0x07), "TX width / space width");
    assert_eq!(table_entry(0x1e), Some(0x88), "analog mode 1");
    assert_eq!(table_entry(0x21), Some(0x40), "analog mode 3");

    assert_eq!(table_entry(REG_ANALOG_MODE), Some(0x14));
    assert_eq!(
        table_entry(0xfa),
        Some(0x00),
        "the last 0xfa write leaves the output clock undivided"
    );
}

#[test]
fn the_frame_rate_steps_are_written_twice_and_the_second_set_wins() {
    // Walked with the driver's own page rule rather than through `table_entry`, which
    // returns the last write per page already and so cannot show that there were two.
    let mut page = PAGE_0;
    let mut writes: BTreeMap<(u8, u8), Vec<u8>> = BTreeMap::new();
    for (reg, value) in POWER_ON_REGS {
        if *reg == PAGE_SELECT {
            page = *value & 0x03;
            continue;
        }
        writes.entry((page, *reg)).or_default().push(*value);
    }
    let steps = |reg: u8| writes.get(&(PAGE_1, reg)).cloned().unwrap_or_default();

    for (reg, first, second) in [
        (0x27, 0x03, 0x01),
        (0x28, 0x96, 0xe6),
        (0x29, 0x03, 0x01),
        (0x2a, 0x96, 0xe6),
        (0x2b, 0x03, 0x01),
        (0x2c, 0x96, 0xe6),
        (0x2d, 0x04, 0x04),
        (0x2e, 0x62, 0x62),
    ] {
        assert_eq!(
            steps(reg),
            vec![first, second],
            "page-1 0x{reg:02x} is a frame-rate step, written twice"
        );
    }
    assert_eq!(
        (
            writes.get(&(PAGE_0, REG_EXPOSURE_HIGH)),
            writes.get(&(PAGE_0, REG_EXPOSURE_LOW)),
        ),
        (Some(&vec![0x04]), Some(&vec![0x62])),
        "exposure is page 0's 0x03/0x04, written once — not the page-1 ladder above"
    );
}

#[test]
fn the_table_selects_a_page_before_its_first_write() {
    let mut selected = false;
    for (reg, _) in POWER_ON_REGS {
        if *reg == PAGE_SELECT {
            selected = true;
            continue;
        }
        assert!(selected, "a register write landed with no page selected");
    }
    assert!(!POWER_ON_REGS.is_empty(), "the table is empty");
}

#[test]
fn init_resets_replays_the_table_and_merges_the_format() {
    let mut sensor = sensor();
    let mut delay = MockDelay::new();
    sensor.init(&mut delay).expect("init");

    let history = &sensor.i2c.part.history;
    let reset_at = history
        .iter()
        .position(|&(_, reg, value)| reg == PAGE_SELECT && value == PAGE_RESET_BIT | PAGE_0)
        .expect("the part must be reset");
    let first_table_write = history
        .iter()
        .position(|&(_, reg, _)| reg != PAGE_SELECT)
        .expect("the table must be replayed");
    assert!(
        reset_at < first_table_write,
        "the reset has to come before the table"
    );
    assert!(history.len() >= POWER_ON_REGS.len());

    assert_eq!(sensor.read_format().expect("format"), FORMAT_RGB565);
    assert_eq!(POWER_ON_OUT_WIDTH * EXTRACT_RATIO, ARRAY_WIDTH);
    assert_eq!(POWER_ON_OUT_HEIGHT * EXTRACT_RATIO, ARRAY_HEIGHT);
    assert_eq!(delay.waited_ms, vec![RESET_SETTLE_MS, TABLE_SETTLE_MS]);
}

#[test]
fn init_is_idempotent() {
    let mut sensor = sensor();
    let mut delay = MockDelay::new();
    sensor.init(&mut delay).expect("init");
    let after_first = sensor.i2c.part.history.len();

    sensor.init(&mut delay).expect("second init");
    assert_eq!(sensor.i2c.part.history.len(), after_first);
}

#[test]
fn reinit_replays_the_reset_and_power_on_table_on_a_running_part() {
    let mut sensor = sensor();
    let mut delay = MockDelay::new();
    sensor.init(&mut delay).expect("init");
    let after_first = sensor.i2c.part.history.len();

    sensor.reinit(&mut delay).expect("reinit");
    let replay = &sensor.i2c.part.history[after_first..];
    let reset_at = replay
        .iter()
        .position(|&(_, reg, value)| reg == PAGE_SELECT && value == PAGE_RESET_BIT | PAGE_0)
        .expect("the part must be reset again");
    let first_table_write = replay
        .iter()
        .position(|&(_, reg, _)| reg != PAGE_SELECT)
        .expect("the table must be replayed");
    assert!(reset_at < first_table_write);
    assert!(replay.len() >= POWER_ON_REGS.len());
    assert_eq!(sensor.read_format().expect("format"), FORMAT_RGB565);
}

#[test]
fn the_colour_registers_read_back_across_their_two_pages() {
    let mut sensor = sensor();
    let mut delay = MockDelay::new();
    sensor.init(&mut delay).expect("init");
    {
        let part = &mut sensor.i2c.part;
        part.page = PAGE_0;
        part.set(REG_GLOBAL_GAIN, 0x55);
        part.set(REG_AWB_R_GAIN, 0x4a);
        part.set(REG_AWB_G_GAIN, 0x40);
        part.set(REG_AWB_B_GAIN, 0x36);
        part.page = PAGE_2;
        part.set(REG_AUTO_SATURATION, 0x40);
        part.set(REG_SATURATION_CB, 0x30);
        part.set(REG_SATURATION_CR, 0x2a);
    }

    let colour = sensor.read_colour().expect("reads");
    assert_eq!(
        colour,
        ColourGain {
            global: 0x55,
            red: 0x4a,
            green: 0x40,
            blue: 0x36,
            auto_saturation: 0x40,
            cb: 0x30,
            cr: 0x2a,
        }
    );
    assert_eq!(
        sensor.i2c.part.page, PAGE_0,
        "the read must hand the part back on page 0, where the window writes land"
    );
}
#[test]
fn set_window_programs_the_registers_the_picture_depends_on() {
    let mut sensor = sensor();
    let mut delay = MockDelay::new();
    sensor
        .set_window(
            POWER_ON_OUT_WIDTH,
            POWER_ON_OUT_HEIGHT,
            EXTRACT_RATIO,
            &mut delay,
        )
        .expect("set_window");

    let part = &sensor.i2c.part;
    assert_eq!(
        part.pair(REG_OUT_WIN_WIDTH_HIGH, REG_OUT_WIN_WIDTH_LOW),
        POWER_ON_OUT_WIDTH
    );
    assert_eq!(
        part.pair(REG_OUT_WIN_HEIGHT_HIGH, REG_OUT_WIN_HEIGHT_LOW),
        POWER_ON_OUT_HEIGHT
    );
    assert_eq!(part.pair(REG_ROW_START_HIGH, REG_ROW_START_LOW), 0);
    assert_eq!(part.pair(REG_COL_START_HIGH, REG_COL_START_LOW), 0);
    assert_eq!(
        part.pair(REG_WIN_HEIGHT_HIGH, REG_WIN_HEIGHT_LOW),
        POWER_ON_OUT_HEIGHT * EXTRACT_RATIO + WIN_HEIGHT_MARGIN
    );
    assert_eq!(
        part.pair(REG_WIN_WIDTH_HIGH, REG_WIN_WIDTH_LOW),
        POWER_ON_OUT_WIDTH * EXTRACT_RATIO + WIN_WIDTH_MARGIN
    );
    assert_eq!(part.get(REG_SUBSAMPLE), 0x55);
    assert_eq!(part.get(REG_SUBSAMPLE_MODE), SUBSAMPLE_MODE_PLAIN);
    assert_eq!(part.get(REG_CROP_ENABLE), 0x01);
    for reg in REG_SUB_ROW_N1..=REG_SUB_COL_N4 {
        assert_eq!(part.get(reg), 0x00, "bin register 0x{reg:02x}");
    }
    assert_eq!(part.get(REG_SCALAR_MODE), 0x00);
    assert_eq!(delay.waited_ms, vec![WINDOW_SETTLE_MS]);
}

#[test]
fn a_restart_writes_the_window_without_holding_the_clock() {
    let mut sensor = sensor();
    sensor
        .restart_window(POWER_ON_OUT_WIDTH, POWER_ON_OUT_HEIGHT, EXTRACT_RATIO)
        .expect("restart_window");

    let part = &sensor.i2c.part;
    assert_eq!(
        part.pair(REG_OUT_WIN_WIDTH_HIGH, REG_OUT_WIN_WIDTH_LOW),
        POWER_ON_OUT_WIDTH
    );
    assert_eq!(part.get(REG_SUBSAMPLE), 0x55);
    assert_eq!(part.get(REG_CROP_ENABLE), 0x01);
}

#[test]
fn reading_the_geometry_back_returns_what_was_programmed() {
    let mut sensor = sensor();
    let mut delay = MockDelay::new();
    sensor
        .set_window(
            POWER_ON_OUT_WIDTH,
            POWER_ON_OUT_HEIGHT,
            EXTRACT_RATIO,
            &mut delay,
        )
        .expect("set_window");

    let geometry = sensor.read_window_geometry().expect("geometry");
    assert_eq!(
        (geometry.out_width, geometry.out_height),
        (POWER_ON_OUT_WIDTH, POWER_ON_OUT_HEIGHT)
    );
    assert_eq!((geometry.row_start, geometry.col_start), (0, 0));
    assert_eq!(
        (geometry.win_width, geometry.win_height),
        (
            POWER_ON_OUT_WIDTH * EXTRACT_RATIO + WIN_WIDTH_MARGIN,
            POWER_ON_OUT_HEIGHT * EXTRACT_RATIO + WIN_HEIGHT_MARGIN
        )
    );
    assert_eq!(geometry.subsample, 0x55);
    assert_eq!(geometry.subsample_mode, SUBSAMPLE_MODE_PLAIN);
    assert_eq!(geometry.sub_bins, SUBSAMPLE_BINS);
    assert_eq!(geometry.scalar, 0x00);
    assert!(geometry.crop_enabled);
}

#[test]
fn a_window_the_part_cannot_produce_is_refused() {
    for (width, height, ratio) in [(0, 240, 5), (320, 0, 5), (640, 480, 5), (320, 240, 0)] {
        let mut sensor = sensor();
        let mut delay = MockDelay::new();
        let outcome = sensor.set_window(width, height, ratio, &mut delay);
        assert!(
            matches!(outcome, Err(Gc2145Error::WindowOutOfRange)),
            "{width}x{height} at ratio {ratio} must be refused, got {outcome:?}"
        );
        assert!(
            sensor.i2c.part.history.is_empty(),
            "a refused window must not reach the bus"
        );
    }
}

#[test]
fn probe_separates_absent_from_wrong() {
    let mut absent = sensor();
    absent.i2c.part.silent = true;
    assert!(matches!(absent.probe(), Err(Gc2145Error::Absent)));

    let mut wrong = sensor();
    wrong.i2c.part.registers.insert((PAGE_2, CHIP_ID_LOW), 0x46);
    assert!(matches!(
        wrong.probe(),
        Err(Gc2145Error::WrongChip { found: 0x2146 })
    ));

    assert!(sensor().probe().is_ok());
}

#[test]
fn the_control_bits_are_merged_not_overwritten() {
    let mut sensor = sensor();
    sensor
        .i2c
        .part
        .registers
        .insert((PAGE_0, REG_ANALOG_MODE), 0x02);
    sensor.set_hmirror(true).expect("mirror on");
    assert_eq!(sensor.i2c.part.get(REG_ANALOG_MODE), 0x03);
    sensor.set_hmirror(false).expect("mirror off");
    assert_eq!(sensor.i2c.part.get(REG_ANALOG_MODE), 0x02);

    sensor
        .i2c
        .part
        .registers
        .insert((PAGE_0, REG_OUTPUT_FORMAT), 0xf2);
    sensor.set_format().expect("format");
    assert_eq!(sensor.i2c.part.get(REG_OUTPUT_FORMAT), 0xe6);
}

#[test]
fn a_self_check_names_the_part_and_the_address_it_answers_on() {
    use crate::hardware::{Address, SelfCheck};

    let camera = sensor();
    assert_eq!(camera.name(), "camera");
    assert_eq!(camera.id(), Some(Address::new(GC2145_I2C_ADDR)));
}

#[test]
fn a_self_check_tells_a_wrong_chip_from_a_silent_one() {
    use crate::hardware::{SelfCheck, Status};

    assert_eq!(sensor().check(), Status::answered());

    let mut wrong = sensor();
    wrong
        .i2c
        .part
        .registers
        .insert((PAGE_2, CHIP_ID_HIGH), 0x00);
    wrong.i2c.part.registers.insert((PAGE_2, CHIP_ID_LOW), 0x00);
    assert_eq!(wrong.check(), Status::refused("not a GC2145"));

    let mut silent = sensor();
    silent.i2c.part.silent = true;
    assert_eq!(silent.check(), Status::silent());
}
