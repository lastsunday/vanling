/// Register map, configuration encodings and capabilities of the QMI8658.
use iot_core::config::MotionConfig;
use iot_core::drivers::motion::{MotionCapabilities, MotionScale, RECOGNIZER_CAPABILITIES};

pub const QMI8658_I2C_ADDR: u8 = 0x6A;

pub(super) const REG_WHO_AM_I: u8 = 0x00;
pub(super) const REG_CTRL1: u8 = 0x02;
pub(super) const REG_CTRL2: u8 = 0x03;
pub(super) const REG_CTRL3: u8 = 0x04;
pub(super) const REG_CTRL5: u8 = 0x06;
pub(super) const REG_CTRL7: u8 = 0x08;
pub(super) const REG_CTRL8: u8 = 0x09;
pub(super) const REG_CTRL9: u8 = 0x0A;
pub(super) const REG_CAL1_L: u8 = 0x0B;
pub(super) const REG_STATUSINT: u8 = 0x2D;
pub(super) const REG_STATUS0: u8 = 0x2E;
pub(super) const REG_STATUS1: u8 = 0x2F;
pub(super) const REG_AX_L: u8 = 0x35;
pub(super) const REG_RESET: u8 = 0x60;
// §5.9 and §7.4 disagree on the reset byte — the register table says 0xB0, the prose 0x0B.
// Table 27 describes the register, so 0xB0; the 0x4D flag makes a wrong byte never report a reset.
pub(super) const RESET_VALUE: u8 = 0xB0;
pub(super) const REG_RESET_FLAG: u8 = 0x4D;
pub(super) const RESET_FLAG_READY: u8 = 0x80;

pub(super) const WHO_AM_I_VALUE: u8 = 0x05;
pub(super) const CTRL1_VALUE: u8 = 0x40;
pub(super) const CTRL2_VALUE: u8 = 0x13;
pub(super) const CTRL3_VALUE: u8 = 0x53;
// Datasheet Table 22: both filters clear. The accelerometer keeps its full 896.8 Hz bandwidth
// for the knock's broadband transient, and the recognizer's bars (peak 250 mG / quiet 150 mG)
// were calibrated on this unfiltered stream; the gyro filter is off because nothing reads it.
pub(super) const CTRL5_VALUE: u8 = 0x00;
pub(super) const CTRL7_VALUE: u8 = 0x03;

pub(super) const CTRL8_NO_MOTION_EN: u8 = 1 << 2;
pub(super) const CTRL8_STATUSINT_HANDSHAKE: u8 = 1 << 7;
pub(super) const CTRL8_VALUE: u8 = CTRL8_NO_MOTION_EN | CTRL8_STATUSINT_HANDSHAKE;

pub(super) const STATUS1_NO_MOTION: u8 = 1 << 6;
pub(super) const STATUSINT_CMD_DONE: u8 = 1 << 7;

pub(super) const CTRL_CMD_ACK: u8 = 0x00;
pub(super) const CTRL_CMD_CONFIGURE_MOTION: u8 = 0x0E;

pub(super) const CMD_DONE_ATTEMPTS: u16 = 1_000;
pub(super) const CMD_DONE_POLL_US: u32 = 1_000;
// Datasheet 7.4 puts the reset's worst case at 15 ms, so the budget is that plus margin: too
// short leaves the part mid-reset at the first configuration write, too long just delays boot.
pub(super) const RESET_POLL_ATTEMPTS: u8 = 100;
pub(super) const RESET_POLL_US: u32 = 200;

// Both sensors enabled and note 13 makes the gyro set the rate for both, so `0b0011` is the
// 6DOF ODR of 896.8 Hz. The index is pinned so a retuned ODR cannot rescale every window silently.
pub(super) const ODR_INDEX: u8 = 0b0011;
pub(super) const ODR_HZ_X10: u32 = 8_968;
const _: () = assert!(CTRL2_VALUE & 0x0F == ODR_INDEX && CTRL3_VALUE & 0x0F == ODR_INDEX);

pub(super) const fn odr_samples(ms: u16, odr_hz_x10: u32) -> u16 {
    ((ms as u32 * odr_hz_x10 + 5_000) / 10_000) as u16
}

pub(super) const NO_MOTION_THR: u8 = 0x08;
pub(super) const NO_MOTION_WINDOW_MS: u16 = 80;
pub(super) const MOTION_MODE_CTRL: u8 = 0b1111_0111;
pub(super) const ANY_MOTION_THR: u8 = 0x00;
pub(super) const ANY_MOTION_WINDOW_MS: u16 = 80;
pub(super) const SIG_MOTION_WAIT_WINDOW: u16 = 0;
pub(super) const SIG_MOTION_CONFIRM_WINDOW: u16 = 0;

pub(super) const ACCEL_LSB_PER_G: i32 = 16_384 >> ((CTRL2_VALUE >> 4) & 0x07);
pub(super) const GYRO_LSB_PER_DPS: i32 = 2_048 >> ((CTRL3_VALUE >> 4) & 0x07);
const _: () = assert!(ACCEL_LSB_PER_G == 8_192 && GYRO_LSB_PER_DPS == 64);
const _: () = assert!(CTRL2_VALUE & 0x80 == 0 && CTRL3_VALUE & 0x80 == 0);
pub(super) const SCALE: MotionScale = MotionScale::from_ranges(ACCEL_LSB_PER_G, GYRO_LSB_PER_DPS);
pub(super) const DATA_BYTES: usize = 12;
pub(super) const DATA_READY_MASK: u8 = 0x03;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct SensorConfig {
    pub(super) ctrl2: u8,
    pub(super) ctrl3: u8,
    pub(super) ctrl5: u8,
    pub(super) ctrl7: u8,
    pub(super) odr_hz_x10: u32,
    pub(super) scale: MotionScale,
}

// The register set a configuration needs, or `None` where this driver cannot reach it without
// guessing: `WakeDetector` changes CTRL7's power fields and needs an unpublished ODR table;
// `Fifo` shares 0x0B with motion calibration. Refusing is the point.
pub(super) const fn config_for(config: MotionConfig) -> Option<SensorConfig> {
    let both_sensors = SensorConfig {
        ctrl2: CTRL2_VALUE,
        ctrl3: CTRL3_VALUE,
        ctrl5: CTRL5_VALUE,
        ctrl7: CTRL7_VALUE,
        odr_hz_x10: ODR_HZ_X10,
        scale: SCALE,
    };

    match config {
        MotionConfig::PolledRegisters => Some(both_sensors),
        MotionConfig::FilteredRegisters => Some(SensorConfig {
            ctrl5: 0x11,
            ..both_sensors
        }),
        MotionConfig::WakeDetector | MotionConfig::Fifo => None,
    }
}

/// Every configuration at which this driver can leave the chip, low to high.
pub const SUPPORTED_CONFIGS: &[MotionConfig] = &[
    MotionConfig::PolledRegisters,
    MotionConfig::FilteredRegisters,
];

const _: () = {
    assert!(config_for(MotionConfig::PolledRegisters).is_some());
    assert!(config_for(MotionConfig::FilteredRegisters).is_some());
    assert!(config_for(MotionConfig::WakeDetector).is_none());
    assert!(config_for(MotionConfig::Fifo).is_none());
};

pub const QMI8658_CAPABILITIES: MotionCapabilities =
    MotionCapabilities::TELEMETRY.union(MotionCapabilities::STILL);

/// What the whole motion stack can report for this board.
pub const MOTION_CAPABILITIES: MotionCapabilities =
    QMI8658_CAPABILITIES.union(RECOGNIZER_CAPABILITIES);

pub(super) const CAL_SET_FIRST: u8 = 0x01;
pub(super) const CAL_SET_SECOND: u8 = 0x02;
