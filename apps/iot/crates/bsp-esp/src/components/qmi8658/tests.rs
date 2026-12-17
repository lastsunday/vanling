use super::registers::*;
use super::sampling::integrate_yaw;
use super::*;
use alloc::vec;
use alloc::vec::Vec;
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::{ErrorType, I2c, Operation};
use iot_core::config::MotionConfig;
use iot_core::drivers::motion::{
    MotionCapabilities, MotionError, MotionEvent, MotionSample, MotionSource,
};

const fn register(reg: u8) -> usize {
    reg as usize
}

struct MockState {
    registers: [u8; 0x61],
    pointer: u8,
    completes_reset: bool,
    completes_commands: bool,
    history: Vec<(u8, u8)>,
    calibrations: Vec<[u8; 8]>,
}

impl MockState {
    fn new() -> Self {
        let mut state = Self {
            registers: [0u8; 0x61],
            pointer: 0,
            completes_reset: true,
            completes_commands: true,
            history: Vec::new(),
            calibrations: Vec::new(),
        };
        state.registers[register(REG_WHO_AM_I)] = WHO_AM_I_VALUE;
        state.registers[register(REG_STATUS0)] = DATA_READY_MASK;
        state.registers[register(REG_CTRL7)] = CTRL7_VALUE;
        state.registers[register(REG_CTRL8)] = CTRL8_VALUE;
        state.set_raw(REG_AX_L, [0, 0, 8192, 0, 0, 0]);
        state
    }

    fn set_raw(&mut self, reg: u8, values: [i16; 6]) {
        for (offset, value) in values.iter().enumerate() {
            let bytes = value.to_le_bytes();
            self.registers[reg as usize + offset * 2] = bytes[0];
            self.registers[reg as usize + offset * 2 + 1] = bytes[1];
        }
    }

    fn control_writes(&self, reg: u8) -> Vec<u8> {
        self.history
            .iter()
            .filter(|&&(written, _)| written == reg)
            .map(|&(_, value)| value)
            .collect()
    }
}

struct MockI2c {
    state: MockState,
}

impl MockI2c {
    fn new() -> Self {
        Self {
            state: MockState::new(),
        }
    }

    fn apply(&mut self, write: &[u8]) {
        match write {
            [reg] => self.state.pointer = *reg,
            [reg, value] => {
                self.state.registers[register(*reg)] = *value;
                self.state.history.push((*reg, *value));
                if *reg == REG_RESET && self.state.completes_reset {
                    self.state.registers[register(REG_RESET_FLAG)] = RESET_FLAG_READY;
                }
                if *reg == REG_CTRL9 && *value != CTRL_CMD_ACK && self.state.completes_commands {
                    self.state.registers[register(REG_STATUSINT)] |= STATUSINT_CMD_DONE;
                } else if *reg == REG_CTRL9 {
                    self.state.registers[register(REG_STATUSINT)] &= !STATUSINT_CMD_DONE;
                }
            }
            [reg, values @ ..] => {
                self.state.history.push((*reg, values[0]));
                if values.len() == 8 {
                    let mut parameters = [0u8; 8];
                    parameters.copy_from_slice(values);
                    self.state.calibrations.push(parameters);
                }
                for (offset, value) in values.iter().enumerate() {
                    self.state.registers[(*reg as usize + offset).min(0x60)] = *value;
                }
            }
            [] => {}
        }
    }
}

impl ErrorType for MockI2c {
    type Error = core::convert::Infallible;
}

impl I2c for MockI2c {
    fn read(&mut self, _address: u8, read: &mut [u8]) -> Result<(), Self::Error> {
        self.state.history.push((self.state.pointer, READ));
        for (offset, byte) in read.iter_mut().enumerate() {
            *byte = self.state.registers[(self.state.pointer as usize + offset).min(0x60)];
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
                Operation::Write(write) => self.apply(write),
            }
        }
        Ok(())
    }
}

fn driver(i2c: MockI2c) -> Qmi8658<MockI2c> {
    Qmi8658::new(i2c, QMI8658_I2C_ADDR)
}

const READ: u8 = u8::MAX;

fn writes(history: &[(u8, u8)]) -> Vec<(u8, u8)> {
    history
        .iter()
        .copied()
        .filter(|&(_, value)| value != READ)
        .collect()
}

fn settle(driver: &mut Qmi8658<MockI2c>) {
    let mut delay = NoDelay;
    driver.init(&mut delay).expect("init");
}

struct NoDelay;

impl DelayNs for NoDelay {
    fn delay_ns(&mut self, _ns: u32) {}
    fn delay_us(&mut self, _us: u32) {}
    fn delay_ms(&mut self, _ms: u32) {}
}

#[test]
fn init_enables_the_sensors_at_the_documented_ranges() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let state = &driver.i2c.state;
    assert_eq!(state.registers[register(REG_CTRL1)], CTRL1_VALUE);
    assert_eq!(state.registers[register(REG_CTRL2)], CTRL2_VALUE);
    assert_eq!(state.registers[register(REG_CTRL3)], CTRL3_VALUE);
    assert_eq!(state.registers[register(REG_CTRL7)], CTRL7_VALUE);
}

#[test]
fn the_supported_list_is_exactly_what_can_be_configured() {
    for config in SUPPORTED_CONFIGS {
        assert!(
            config_for(*config).is_some(),
            "{config:?} is offered as configurable and has no encoding"
        );
    }
    // Everything else on the ladder is refused, so the two lists cannot drift apart
    // silently.
    for config in [MotionConfig::WakeDetector, MotionConfig::Fifo] {
        assert!(
            !SUPPORTED_CONFIGS.contains(&config),
            "{config:?} is not configurable and must not be walked"
        );
    }
}

#[test]
fn a_poll_reports_the_bus_traffic_it_actually_caused() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);

    let before = driver.transactions();
    let _ = driver.read_sample(1_000);
    let first_poll = driver.transactions() - before;

    let _ = driver.read_sample(1_020);
    let second_poll = driver.transactions() - before - first_poll;

    assert!(
        first_poll > 0,
        "a poll that reaches the bus must be counted"
    );
    assert_eq!(
        first_poll, second_poll,
        "the same poll costs the same twice over, so a cost report can divide by the cadence"
    );
}

#[test]
fn bring_up_traffic_is_counted_separately_from_polling() {
    let mut driver = driver(MockI2c::new());
    let before = driver.transactions();
    settle(&mut driver);
    let after_bring_up = driver.transactions() - before;
    assert!(after_bring_up > 0, "bringing the part up talks to it");

    let polls = 4u32;
    for index in 0..polls {
        let _ = driver.read_sample(u64::from(index) * 20);
    }
    let polling = driver.transactions() - before - after_bring_up;
    assert_eq!(polling % polls, 0, "four identical polls");
}

#[test]
fn a_configuration_this_driver_cannot_reach_is_refused_before_anything_is_written() {
    for config in [MotionConfig::WakeDetector, MotionConfig::Fifo] {
        let mut driver = driver(MockI2c::new());
        let mut delay = NoDelay;
        assert!(
            matches!(
                driver.init_at(config, &mut delay),
                Err(Qmi8658Error::UnsupportedConfig(wanted)) if wanted == config
            ),
            "{config:?} must be refused, not approximated"
        );
        assert!(
            driver.i2c.state.history.is_empty(),
            "{config:?} must not reach the bus"
        );
        assert_eq!(driver.config(), MotionConfig::PolledRegisters);
    }
}

#[test]
fn the_registers_configuration_reproduces_the_bring_up_configuration_byte_for_byte() {
    let Some(config) = config_for(MotionConfig::PolledRegisters) else {
        panic!("PolledRegisters is the configuration the board validated");
    };
    assert_eq!(config.ctrl2, CTRL2_VALUE);
    assert_eq!(config.ctrl3, CTRL3_VALUE);
    assert_eq!(config.ctrl5, CTRL5_VALUE);
    assert_eq!(config.ctrl7, CTRL7_VALUE);
    assert_eq!(config.scale, SCALE);
}

#[test]
fn the_filters_configuration_keeps_the_axes_and_the_rate_and_adds_the_filters() {
    let plain = config_for(MotionConfig::PolledRegisters).expect("PolledRegisters");
    let filtered = config_for(MotionConfig::FilteredRegisters).expect("FilteredRegisters");

    assert_eq!(filtered.ctrl2, plain.ctrl2);
    assert_eq!(filtered.ctrl3, plain.ctrl3);
    assert_eq!(filtered.odr_hz_x10, plain.odr_hz_x10);
    assert_eq!(filtered.scale, plain.scale);
    assert_eq!(plain.ctrl5 & 1, 0, "accelerometer filter off below");
    assert_eq!(
        filtered.ctrl5 & 1,
        1,
        "accelerometer filter on at FilteredRegisters"
    );
    assert_eq!(
        filtered.ctrl5 & 1 << 4,
        1 << 4,
        "gyro filter on at FilteredRegisters"
    );
}

#[test]
fn entering_a_configuration_leaves_a_part_that_answers_polls() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let mut delay = NoDelay;

    driver
        .enter(MotionConfig::FilteredRegisters, &mut delay)
        .expect("FilteredRegisters is reachable");

    // The mock reports data ready continuously, so reaching the read at all is the
    // assertion: `enter` returning means the part was polled, not merely written to.
    assert!(
        driver.read_sample(1_000).is_ok(),
        "a part left quiet by a configuration switch reads as free, not as misconfigured"
    );
}

#[test]
fn entering_a_configuration_does_not_soft_reset_the_part() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let resets_before = driver.i2c.state.control_writes(REG_RESET).len();

    let mut delay = NoDelay;
    driver
        .enter(MotionConfig::FilteredRegisters, &mut delay)
        .expect("FilteredRegisters is reachable");

    assert_eq!(
        driver.i2c.state.control_writes(REG_RESET).len(),
        resets_before,
        "a configuration change paid for a soft reset the part did not need"
    );
    assert_eq!(
        driver.i2c.state.registers[register(REG_CTRL5)],
        0x11,
        "and the configuration it did apply still has to land"
    );
    assert_eq!(driver.config(), MotionConfig::FilteredRegisters);
}

#[test]
fn entering_a_configuration_drops_the_state_that_described_the_stream_before_it() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    driver.last_sample = Some(MotionSample::from_raw([1, 2, 3], [4, 5, 6], SCALE, 0, 0));
    driver.last_sample_ms = Some(1_000);
    driver.yaw_deg_x10 = 900;
    driver.last_status = STATUS1_NO_MOTION;

    let mut delay = NoDelay;
    driver
        .enter(MotionConfig::FilteredRegisters, &mut delay)
        .expect("FilteredRegisters is reachable");

    assert!(driver.last_sample.is_none());
    assert_eq!(driver.last_sample_ms, None);
    assert_eq!(driver.yaw_deg_x10, 0);
    assert_eq!(driver.last_status, 0);
}

#[test]
fn entering_the_configuration_the_part_is_already_in_writes_nothing() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let writes_before = writes(&driver.i2c.state.history).len();

    let mut delay = NoDelay;
    driver
        .enter(MotionConfig::PolledRegisters, &mut delay)
        .expect("already in it");

    assert_eq!(
        writes(&driver.i2c.state.history).len(),
        writes_before,
        "a demand that resolves back to the boot configuration must not cost a switch"
    );
}

#[test]
fn entering_the_boot_configuration_of_a_part_that_never_ran_still_brings_it_up() {
    let mut driver = driver(MockI2c::new());
    assert!(
        !driver.initialized,
        "the driver starts before the part has been brought up"
    );

    let mut delay = NoDelay;
    driver
        .enter(MotionConfig::PolledRegisters, &mut delay)
        .expect("the configuration it was constructed for is reachable");

    assert!(
        driver.initialized,
        "matching the target configuration is not the same as running in it"
    );
    assert!(driver.read_sample(1_000).is_ok());
}

#[test]
fn switching_configuration_takes_effect_on_the_part_and_in_what_the_driver_reports() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let mut delay = NoDelay;
    driver
        .set_config(MotionConfig::FilteredRegisters, &mut delay)
        .expect("FilteredRegisters is reachable");

    assert_eq!(driver.config(), MotionConfig::FilteredRegisters);
    assert_eq!(driver.i2c.state.registers[register(REG_CTRL2)], CTRL2_VALUE);
    assert_eq!(driver.i2c.state.registers[register(REG_CTRL5)], 0x11);
}

#[test]
fn a_switch_drops_the_state_that_described_the_stream_before_it() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    driver.last_sample = Some(MotionSample::from_raw([1, 2, 3], [4, 5, 6], SCALE, 0, 0));
    driver.last_sample_ms = Some(1_000);
    driver.yaw_deg_x10 = 900;
    driver.last_status = STATUS1_NO_MOTION;

    let mut delay = NoDelay;
    driver
        .set_config(MotionConfig::FilteredRegisters, &mut delay)
        .expect("FilteredRegisters is reachable");

    assert_eq!(driver.last_sample, None);
    assert_eq!(driver.last_sample_ms, None);
    assert_eq!(driver.yaw_deg_x10, 0);
    assert_eq!(driver.last_status, 0);
}

#[test]
fn an_engine_window_follows_the_rate_the_part_was_told_to_run_at() {
    assert_eq!(odr_samples(NO_MOTION_WINDOW_MS, ODR_HZ_X10), 72);
    assert_eq!(odr_samples(NO_MOTION_WINDOW_MS, ODR_HZ_X10 / 4), 18);
    assert_eq!(odr_samples(NO_MOTION_WINDOW_MS, ODR_HZ_X10 * 2), 143);
}

#[test]
fn a_recovery_after_a_failed_boot_lands_on_the_demanded_configuration() {
    let mut i2c = MockI2c::new();
    i2c.state.completes_reset = false;
    let mut driver = driver(i2c);
    let mut delay = NoDelay;
    assert!(
        driver
            .init_at(MotionConfig::FilteredRegisters, &mut delay)
            .is_err()
    );

    driver.i2c.state.completes_reset = true;
    driver
        .init_at(MotionConfig::FilteredRegisters, &mut delay)
        .expect("the part answers this time");

    assert_eq!(driver.config(), MotionConfig::FilteredRegisters);
}

#[test]
fn the_accelerometer_low_pass_is_disabled_and_gyro_filter_is_not() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let ctrl5 = driver.i2c.state.registers[register(REG_CTRL5)];
    assert_eq!(ctrl5, CTRL5_VALUE);
    assert_eq!(ctrl5 & (1 << 4), 0);
    assert_eq!(ctrl5 & 1, 0);
}

#[test]
fn init_arms_only_no_motion_over_the_statusint_handshake() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let ctrl8 = driver.i2c.state.registers[register(REG_CTRL8)];
    assert_eq!(ctrl8 & CTRL8_NO_MOTION_EN, CTRL8_NO_MOTION_EN);
    assert_eq!(ctrl8 & CTRL8_STATUSINT_HANDSHAKE, CTRL8_STATUSINT_HANDSHAKE);
    assert_eq!(ctrl8 & 1 << 0, 0);
    assert_eq!(ctrl8 & (1 << 1 | 1 << 3 | 1 << 4), 0);
}

#[test]
fn init_pushes_both_parameter_sets_of_the_no_motion_engine() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let state = &driver.i2c.state;
    assert_eq!(
        state.control_writes(REG_CTRL9),
        vec![
            CTRL_CMD_CONFIGURE_MOTION,
            CTRL_CMD_ACK,
            CTRL_CMD_CONFIGURE_MOTION,
            CTRL_CMD_ACK,
        ]
    );
    assert_eq!(
        state.registers[register(REG_STATUSINT)] & STATUSINT_CMD_DONE,
        0
    );
    assert_eq!(state.registers[register(REG_CAL1_L + 7)], CAL_SET_SECOND);
    assert_eq!(
        state.calibrations,
        vec![
            [
                ANY_MOTION_THR,
                ANY_MOTION_THR,
                ANY_MOTION_THR,
                NO_MOTION_THR,
                NO_MOTION_THR,
                NO_MOTION_THR,
                MOTION_MODE_CTRL,
                CAL_SET_FIRST,
            ],
            // Table 34, motion second set: AnyMotionWindow, NoMotionWindow
            // (80 ms = 72 samples each), SigMotionWait 0x0000, SigMotionConfirm
            // 0x0000, NA, 2nd command.
            [
                odr_samples(ANY_MOTION_WINDOW_MS, ODR_HZ_X10) as u8,
                odr_samples(NO_MOTION_WINDOW_MS, ODR_HZ_X10) as u8,
                SIG_MOTION_WAIT_WINDOW as u8,
                (SIG_MOTION_WAIT_WINDOW >> 8) as u8,
                SIG_MOTION_CONFIRM_WINDOW as u8,
                (SIG_MOTION_CONFIRM_WINDOW >> 8) as u8,
                0,
                CAL_SET_SECOND,
            ],
        ]
    );
}

#[test]
fn an_unreported_reset_stops_configuration() {
    let mut i2c = MockI2c::new();
    i2c.state.completes_reset = false;
    let mut driver = driver(i2c);
    let mut delay = NoDelay;
    assert!(matches!(
        driver.init(&mut delay),
        Err(Qmi8658Error::ResetIncomplete)
    ));
    assert_eq!(
        writes(&driver.i2c.state.history),
        vec![(REG_RESET, RESET_VALUE)],
        "configuration must not run on a part that never reported a reset"
    );
}

#[test]
fn the_reset_flag_is_read_before_anything_overwrites_it() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let trace = &driver.i2c.state.history;
    let reset_flag_read = trace
        .iter()
        .position(|&(reg, value)| reg == REG_RESET_FLAG && value == READ)
        .expect("0x4D is read back to confirm the reset");
    let first_configure = trace
        .iter()
        .position(|&(reg, value)| reg == REG_CTRL1 && value != READ)
        .expect("CTRL1 is configured");
    assert!(
        reset_flag_read < first_configure,
        "0x4D must be read straight after the reset, before any later \
         operation can overwrite it"
    );
}

#[test]
fn init_arms_the_engines_only_after_every_command_lands() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let history = &driver.i2c.state.history;
    let armed = history
        .iter()
        .position(|&(reg, value)| reg == REG_CTRL8 && value == CTRL8_VALUE)
        .expect("engines armed");
    let last_command = history
        .iter()
        .rposition(|&(reg, _)| reg == REG_CTRL9)
        .expect("commands issued");
    assert!(armed > last_command);
}

#[test]
fn a_mismatched_identity_stops_configuration() {
    let mut i2c = MockI2c::new();
    i2c.state.registers[register(REG_WHO_AM_I)] = 0x00;
    let mut driver = driver(i2c);
    let mut delay = NoDelay;
    assert!(matches!(
        driver.init(&mut delay),
        Err(Qmi8658Error::Identity(0x00))
    ));
    assert!(
        writes(&driver.i2c.state.history).is_empty(),
        "nothing is written to a part that is not there"
    );
}

#[test]
fn a_silent_handshake_fails_configuration_instead_of_hanging() {
    let mut i2c = MockI2c::new();
    i2c.state.completes_commands = false;
    let mut driver = driver(i2c);
    let mut delay = NoDelay;
    assert!(matches!(
        driver.init(&mut delay),
        Err(Qmi8658Error::EngineConfig)
    ));
}

#[test]
fn polling_before_initialization_reports_not_ready() {
    let mut driver = driver(MockI2c::new());
    assert!(matches!(
        MotionSource::sample(&mut driver, 0),
        Err(MotionError::NotReady)
    ));
}

#[test]
fn a_not_ready_poll_touches_nothing_until_the_reinit_window_elapses() {
    let mut wrapped = RecoverableQmi::new(driver(MockI2c::new()), NoDelay);
    for now_ms in [0, MOTION_REINIT_MS / 2] {
        assert!(matches!(
            MotionSource::sample(&mut wrapped, now_ms),
            Err(MotionError::NotReady)
        ));
    }
    assert!(
        writes(&wrapped.inner.i2c.state.history).is_empty(),
        "a poll before the reinit window must not touch the bus"
    );
}

#[test]
fn a_not_ready_poll_reinit_succeeds_once_the_window_elapses() {
    let mut wrapped = RecoverableQmi::new(driver(MockI2c::new()), NoDelay);
    assert!(matches!(
        MotionSource::sample(&mut wrapped, 0),
        Err(MotionError::NotReady)
    ));
    let reading = MotionSource::sample(&mut wrapped, MOTION_REINIT_MS)
        .expect("reinit read")
        .expect("data ready");
    assert!(
        reading.sample.valid,
        "a recovered part publishes a real frame, not a fault"
    );
    assert!(wrapped.inner.initialized);
}

#[test]
fn a_wedged_part_retries_only_once_per_window_and_heals() {
    let init_attempts = |i2c: &MockI2c| {
        i2c.state
            .history
            .iter()
            .filter(|&&(reg, _)| reg == REG_RESET)
            .count()
    };
    let mut i2c = MockI2c::new();
    i2c.state.completes_reset = false;
    let mut wrapped = RecoverableQmi::new(driver(i2c), NoDelay);

    assert!(matches!(
        MotionSource::sample(&mut wrapped, 0),
        Err(MotionError::NotReady)
    ));
    assert_eq!(init_attempts(&wrapped.inner.i2c), 0);

    assert!(matches!(
        MotionSource::sample(&mut wrapped, MOTION_REINIT_MS),
        Err(MotionError::NotReady)
    ));
    assert_eq!(
        init_attempts(&wrapped.inner.i2c),
        1,
        "the first window boundary attempts a reinit"
    );

    assert!(matches!(
        MotionSource::sample(&mut wrapped, MOTION_REINIT_MS + 500),
        Err(MotionError::NotReady)
    ));
    assert_eq!(
        init_attempts(&wrapped.inner.i2c),
        1,
        "a poll inside the window must not re-attempt"
    );

    assert!(matches!(
        MotionSource::sample(&mut wrapped, MOTION_REINIT_MS * 2),
        Err(MotionError::NotReady)
    ));
    assert_eq!(init_attempts(&wrapped.inner.i2c), 2);

    wrapped.inner.i2c.state.completes_reset = true;
    wrapped.inner.i2c.state.registers[register(REG_RESET_FLAG)] = RESET_FLAG_READY;
    let reading = MotionSource::sample(&mut wrapped, MOTION_REINIT_MS * 3)
        .expect("recovered read")
        .expect("data ready");
    assert!(reading.sample.valid);
}

#[test]
fn the_engine_flags_survive_the_no_motion_detector() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    driver.i2c.state.registers[register(REG_STATUS1)] = STATUS1_NO_MOTION;
    let reading = driver.read_sample(20).expect("read").expect("data ready");
    assert_eq!(reading.hardware.iter().last(), Some(MotionEvent::Still));
    assert!(reading.sample.valid);
}

#[test]
fn a_tap_bit_is_no_longer_decoded() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    driver.i2c.state.registers[register(REG_STATUS1)] = STATUS1_NO_MOTION | 1 << 1;
    let reading = driver.read_sample(20).expect("read").expect("data ready");
    assert_eq!(reading.hardware.iter().last(), Some(MotionEvent::Still));
    assert_eq!(
        reading.sample.status,
        STATUS1_NO_MOTION | 1 << 1,
        "the raw flag still rides the frame for `ST`"
    );
}

#[test]
fn a_still_bit_held_across_polls_reports_the_transition_once() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    driver.i2c.state.registers[register(REG_STATUS1)] = STATUS1_NO_MOTION;
    let first = driver.read_sample(20).expect("read").expect("first");
    let second = driver.read_sample(40).expect("read").expect("second");
    assert_eq!(first.hardware.iter().last(), Some(MotionEvent::Still));
    assert_eq!(second.hardware.iter().last(), None);
}

#[test]
fn a_still_bit_clearing_and_re_asserting_reports_each_transition() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    driver.i2c.state.registers[register(REG_STATUS1)] = STATUS1_NO_MOTION;
    let _ = driver.read_sample(20).expect("set");
    driver.i2c.state.registers[register(REG_STATUS1)] = 0;
    assert_eq!(
        driver
            .read_sample(40)
            .expect("cleared")
            .expect("frame")
            .hardware
            .iter()
            .last(),
        None
    );
    driver.i2c.state.registers[register(REG_STATUS1)] = STATUS1_NO_MOTION;
    let reasserted = driver.read_sample(60).expect("reassert").expect("frame");
    assert_eq!(reasserted.hardware.iter().last(), Some(MotionEvent::Still));
}

#[test]
fn the_status_register_travels_with_the_frame_it_was_decoded_from() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let status = STATUS1_NO_MOTION | 0x01;
    driver.i2c.state.registers[register(REG_STATUS1)] = status;
    let reading = driver.read_sample(20).expect("read").expect("data ready");
    assert_eq!(reading.sample.status, status);
}

#[test]
fn an_engine_flag_still_publishes_when_the_data_path_has_not_moved() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let _ = driver.read_sample(20).expect("first frame");
    driver.i2c.state.registers[register(REG_STATUS0)] = 0;
    driver.i2c.state.registers[register(REG_STATUS1)] = STATUS1_NO_MOTION;
    let reading = driver.read_sample(40).expect("read").expect("engine event");
    assert_eq!(reading.hardware.iter().last(), Some(MotionEvent::Still));
    assert_eq!(
        reading.sample.status, STATUS1_NO_MOTION,
        "an event published without a fresh data path still has to report the status it was decoded from"
    );
}

#[test]
fn a_quiet_poll_with_nothing_to_report_yields_no_frame() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let _ = driver.read_sample(20).expect("first frame");
    driver.i2c.state.registers[register(REG_STATUS0)] = 0;
    assert!(driver.read_sample(40).expect("read").is_none());
}

#[test]
fn a_frame_reports_one_g_along_z_within_range() {
    let mut driver = driver(MockI2c::new());
    settle(&mut driver);
    let reading = driver.read_sample(20).expect("read").expect("data ready");
    assert_eq!(reading.sample.accel_mg, [0, 0, 1000]);
    assert!(reading.sample.valid);
}

#[test]
fn the_driver_claims_only_what_its_own_engines_compute() {
    assert!(QMI8658_CAPABILITIES.contains(MotionCapabilities::TELEMETRY));
    assert!(QMI8658_CAPABILITIES.contains(MotionCapabilities::STILL));
    assert!(!QMI8658_CAPABILITIES.contains(MotionCapabilities::TAP));
    assert!(!QMI8658_CAPABILITIES.contains(MotionCapabilities::SHAKE));
    assert!(!QMI8658_CAPABILITIES.contains(MotionCapabilities::STEP));
}

#[test]
fn the_stack_capabilities_add_the_core_side_classifier() {
    assert!(MOTION_CAPABILITIES.contains(MotionCapabilities::TELEMETRY));
    assert!(MOTION_CAPABILITIES.contains(MotionCapabilities::TAP));
    assert!(MOTION_CAPABILITIES.contains(MotionCapabilities::SHAKE));
    assert!(MOTION_CAPABILITIES.contains(MotionCapabilities::POSTURE));
    assert!(!MOTION_CAPABILITIES.contains(MotionCapabilities::STEP));
}

#[test]
fn yaw_integration_follows_the_elapsed_time_and_wraps_at_a_half_turn() {
    assert_eq!(integrate_yaw(0, 1_000, 1_000), 1_000);
    assert_eq!(integrate_yaw(0, -1_000, 1_000), -1_000);
    assert_eq!(integrate_yaw(1_700, 1_000, 1_000), -900);
    assert_eq!(integrate_yaw(-1_700, -1_000, 1_000), 900);
    assert_eq!(integrate_yaw(1_790, 1_000, 100), -1_710);
    assert_eq!(integrate_yaw(0, 1_000, 5_000), 1_000);
}

#[test]
fn a_self_check_names_the_part_and_the_address_it_answers_on() {
    use crate::hardware::{Address, SelfCheck};

    let motion = Qmi8658::new(MockI2c::new(), QMI8658_I2C_ADDR);
    assert_eq!(motion.name(), "motion");
    assert_eq!(motion.id(), Some(Address::new(QMI8658_I2C_ADDR)));
}

#[test]
fn a_self_check_asks_the_identity_then_the_drivers_own_state() {
    use crate::hardware::{SelfCheck, Status};

    let mut motion = Qmi8658::new(MockI2c::new(), QMI8658_I2C_ADDR);
    assert_eq!(motion.check(), Status::refused("not configured"));

    motion.initialized = true;
    assert_eq!(motion.check(), Status::answered());

    motion.i2c.state.registers[register(REG_WHO_AM_I)] = 0x00;
    assert_eq!(motion.check(), Status::refused("not a QMI8658"));
}
