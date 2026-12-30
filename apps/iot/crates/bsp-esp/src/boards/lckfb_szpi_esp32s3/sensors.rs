use core::cell::RefCell;

use embassy_embedded_hal::shared_bus::blocking::i2c::I2cDevice;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embedded_hal::i2c::I2c;
use esp_hal::peripherals::{GPIO1, GPIO2, I2C0};
use esp_hal::time::Rate;

use super::{BoardError, SharedI2cBus, SharedI2cDevice};
use crate::components::bmp180::{BMP180_I2C_ADDR, Bmp180};
use crate::components::dht12::{DHT12_I2C_ADDR, Dht12, Error as DhtError};
use crate::components::ds3231::{DS3231_I2C_ADDR, DateTime, Ds3231, Error as RtcError};
use crate::components::pcf8591::{Channel, PCF8591_I2C_ADDR, Pcf8591};
use crate::hardware::Report;

/// PCF8591 is a standard-mode part, so the product's shared bus runs at 100 kHz whenever
/// the sensor feature is wired.
pub const SENSOR_I2C_FREQ_HZ: u32 = 100_000;

const SCAN_START: u8 = 0x08;
const SCAN_END: u8 = 0x77;
const BMP_ADDRS: [u8; 2] = [BMP180_I2C_ADDR, 0x76];
const PCF_ADDRS: [u8; 8] = [0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F];

const BMP_SLOTS: usize = 2;
const DHT_SLOT: usize = 2;
const RTC_SLOT: usize = 3;
const PCF_BASE: usize = 4;
pub const MAX_SENSORS: usize = PCF_BASE + 8;

/// One physical sensor's latest answer. Absent slots stay in the list so consumers can tell
/// "supported but no hardware" from "reading failed".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SensorKind {
    Bmp180,
    Dht12,
    Ds3231,
    Pcf8591,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SensorState {
    Absent,
    Ready,
    Invalid,
    Fault,
}

impl SensorState {
    pub const fn code(self) -> u8 {
        match self {
            Self::Absent => 0,
            Self::Ready => 1,
            Self::Invalid => 2,
            Self::Fault => 3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CivilDateTime {
    pub year: u16,
    pub month: u8,
    pub date: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SensorReading {
    pub kind: SensorKind,
    pub address: u8,
    pub state: SensorState,
    pub temperature_c_x10: Option<i32>,
    pub humidity_rh_x10: Option<u16>,
    pub pressure_pa: Option<i32>,
    pub raw_adc: Option<u8>,
    pub clock: Option<CivilDateTime>,
}

impl SensorReading {
    const fn empty(kind: SensorKind, address: u8) -> Self {
        Self {
            kind,
            address,
            state: SensorState::Absent,
            temperature_c_x10: None,
            humidity_rh_x10: None,
            pressure_pa: None,
            raw_adc: None,
            clock: None,
        }
    }

    fn clear(&mut self) {
        self.temperature_c_x10 = None;
        self.humidity_rh_x10 = None;
        self.pressure_pa = None;
        self.raw_adc = None;
        self.clock = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SensorReadings {
    entries: [SensorReading; MAX_SENSORS],
    len: u8,
}

impl Default for SensorReadings {
    fn default() -> Self {
        Self {
            entries: [SensorReading::empty(SensorKind::Bmp180, 0); MAX_SENSORS],
            len: MAX_SENSORS as u8,
        }
    }
}

impl SensorReadings {
    pub fn entries(&self) -> &[SensorReading] {
        &self.entries[..usize::from(self.len).min(MAX_SENSORS)]
    }
}

static SENSOR_I2C_BUS: esp_hal::__macro_implementation::static_cell::StaticCell<SharedI2cBus> =
    esp_hal::__macro_implementation::static_cell::StaticCell::new();

pub struct SensorSet {
    pub bmp180: Bmp180<SharedI2cDevice>,
    bmp180_76: Bmp180<SharedI2cDevice>,
    pub ds3231: Ds3231<SharedI2cDevice>,
    pub pcf8591: Pcf8591<SharedI2cDevice>,
    pub dht12: Dht12<SharedI2cDevice>,
    bus: &'static SharedI2cBus,
    bmp_ready: [bool; BMP_SLOTS],
    misses: [u8; MAX_SENSORS],
    logged: [Option<SensorState>; MAX_SENSORS],
    entries: [SensorReading; MAX_SENSORS],
}

impl SensorSet {
    pub fn report(&mut self) {
        let parts: [&mut dyn crate::hardware::SelfCheck; 4] = [
            &mut self.bmp180,
            &mut self.ds3231,
            &mut self.pcf8591,
            &mut self.dht12,
        ];
        Report::of(parts).finish();
    }

    fn from_bus(bus: &'static SharedI2cBus) -> Self {
        Self {
            bmp180: Bmp180::new(I2cDevice::new(bus), BMP180_I2C_ADDR),
            bmp180_76: Bmp180::new(I2cDevice::new(bus), BMP_ADDRS[1]),
            ds3231: Ds3231::new(I2cDevice::new(bus), DS3231_I2C_ADDR),
            pcf8591: Pcf8591::new(I2cDevice::new(bus), PCF8591_I2C_ADDR),
            dht12: Dht12::new(I2cDevice::new(bus), DHT12_I2C_ADDR),
            bus,
            bmp_ready: [false; BMP_SLOTS],
            // A missing part is reported absent from the first poll; a part that fails later
            // needs two consecutive misses so a single transient stays a fault.
            misses: [1; MAX_SENSORS],
            logged: [None; MAX_SENSORS],
            entries: [SensorReading::empty(SensorKind::Bmp180, 0); MAX_SENSORS],
        }
    }

    fn slot_reading(&mut self, slot: usize, mut reading: SensorReading) {
        match reading.state {
            SensorState::Fault => {
                self.misses[slot] = self.misses[slot].saturating_add(1);
                if self.misses[slot] >= 2 {
                    reading.state = SensorState::Absent;
                }
            }
            SensorState::Absent => {
                self.misses[slot] = self.misses[slot].saturating_add(1);
            }
            _ => self.misses[slot] = 0,
        }
        if reading.state != SensorState::Ready {
            reading.clear();
        }
        if self.logged[slot] != Some(reading.state) {
            log_state(reading);
            self.logged[slot] = Some(reading.state);
        }
        self.entries[slot] = reading;
    }

    /// Probes every supported address and reads the parts that answer. Absent addresses keep
    /// being retried, so reconnecting a module needs no reboot. DHT12 is read at most once per
    /// call; callers keep at least two seconds between calls.
    pub fn poll(&mut self, delay: &mut impl embedded_hal::delay::DelayNs) -> SensorReadings {
        let bus = self.bus;
        let mut out = SensorReadings::default();

        for (index, address) in BMP_ADDRS.into_iter().enumerate() {
            let slot = index;
            let mut reading = SensorReading::empty(SensorKind::Bmp180, address);
            let ready = &mut self.bmp_ready[index];
            let device = if index == 0 {
                &mut self.bmp180
            } else {
                &mut self.bmp180_76
            };
            if !*ready {
                *ready = device.init().is_ok();
            }
            if *ready {
                match device.read(delay) {
                    Ok(value) => {
                        reading.state = SensorState::Ready;
                        reading.temperature_c_x10 = Some(value.temperature_c_x10);
                        reading.pressure_pa = Some(value.pressure_pa);
                    }
                    Err(_) => {
                        *ready = false;
                        reading.state = SensorState::Fault;
                    }
                }
            } else {
                reading.state = SensorState::Absent;
            }
            self.slot_reading(slot, reading);
            out.entries[slot] = self.last_reading(slot);
        }

        let mut dht = Dht12::new(I2cDevice::new(bus), DHT12_I2C_ADDR);
        let mut reading = SensorReading::empty(SensorKind::Dht12, DHT12_I2C_ADDR);
        match dht.read() {
            Ok(value) => {
                reading.state = SensorState::Ready;
                reading.temperature_c_x10 = Some(value.temperature_c_x10);
                reading.humidity_rh_x10 = Some(value.humidity_rh_x10);
            }
            Err(DhtError::Bus(_)) => reading.state = SensorState::Fault,
            Err(DhtError::Checksum | DhtError::InvalidData) => {
                reading.state = SensorState::Invalid;
            }
        }
        self.slot_reading(DHT_SLOT, reading);
        out.entries[DHT_SLOT] = self.last_reading(DHT_SLOT);

        let mut rtc = Ds3231::new(I2cDevice::new(bus), DS3231_I2C_ADDR);
        let mut reading = SensorReading::empty(SensorKind::Ds3231, DS3231_I2C_ADDR);
        match rtc.read_time() {
            Ok(value) => match rtc.oscillator_stopped() {
                Ok(stopped) => {
                    reading.state = if stopped {
                        SensorState::Invalid
                    } else {
                        SensorState::Ready
                    };
                    reading.clock = Some(CivilDateTime {
                        year: value.year,
                        month: value.month,
                        date: value.date,
                        hour: value.hour,
                        minute: value.minute,
                        second: value.second,
                    });
                }
                Err(_) => reading.state = SensorState::Fault,
            },
            Err(RtcError::InvalidBcd | RtcError::InvalidTime) => {
                reading.state = SensorState::Invalid;
            }
            Err(RtcError::Bus(_)) => reading.state = SensorState::Fault,
        }
        self.slot_reading(RTC_SLOT, reading);
        out.entries[RTC_SLOT] = self.last_reading(RTC_SLOT);

        for (index, address) in PCF_ADDRS.into_iter().enumerate() {
            let slot = PCF_BASE + index;
            let mut adc = Pcf8591::new(I2cDevice::new(bus), address);
            let mut reading = SensorReading::empty(SensorKind::Pcf8591, address);
            match adc.read_adc(Channel::Ain0, delay) {
                Ok(value) => {
                    reading.state = SensorState::Ready;
                    reading.raw_adc = Some(value);
                }
                Err(_) => reading.state = SensorState::Fault,
            }
            self.slot_reading(slot, reading);
            out.entries[slot] = self.last_reading(slot);
        }

        out
    }

    fn last_reading(&self, slot: usize) -> SensorReading {
        self.entries[slot]
    }

    /// Writes the full civil date and time, clears `OSF`, and only succeeds if the chip reads
    /// the same value back.
    pub fn set_clock(&mut self, time: CivilDateTime) -> Result<(), &'static str> {
        if !(2000..2200).contains(&time.year)
            || !(1..=12).contains(&time.month)
            || time.date < 1
            || time.date > days_in_month(time.year, time.month)
            || time.hour > 23
            || time.minute > 59
            || time.second > 59
        {
            return Err("invalid time");
        }
        let mut rtc = Ds3231::new(I2cDevice::new(self.bus), DS3231_I2C_ADDR);
        let expected_weekday = weekday(time.year, time.month, time.date);
        let date = DateTime {
            year: time.year,
            month: time.month,
            date: time.date,
            weekday: expected_weekday,
            hour: time.hour,
            minute: time.minute,
            second: time.second,
        };
        rtc.set_time(&date).map_err(|_| "write failed")?;
        rtc.clear_oscillator_flag()
            .map_err(|_| "status write failed")?;
        let readback = rtc.read_time().map_err(|_| "readback failed")?;
        let same = readback.year == time.year
            && readback.month == time.month
            && readback.date == time.date
            && readback.weekday == expected_weekday
            && readback.hour == time.hour
            && readback.minute == time.minute
            && readback.second == time.second;
        let stopped = rtc.oscillator_stopped().map_err(|_| "status read failed")?;
        if same && !stopped {
            Ok(())
        } else {
            Err("readback mismatch")
        }
    }
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => 0,
    }
}

fn weekday(year: u16, month: u8, date: u8) -> u8 {
    // Sakamoto's algorithm; DS3231 stores 1..=7 with Sunday as 1.
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = i32::from(year);
    let m = i32::from(month);
    let d = i32::from(date);
    if m < 3 {
        y -= 1;
    }
    let sunday0 = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d) % 7;
    (sunday0 + 1) as u8
}

#[cfg(feature = "sensors")]
fn log_state(reading: SensorReading) {
    match reading.state {
        SensorState::Absent => log::info!(
            "[SENSOR] {:?} 0x{:02X} absent",
            reading.kind,
            reading.address
        ),
        SensorState::Ready => log::info!(
            "[SENSOR] {:?} 0x{:02X} ready",
            reading.kind,
            reading.address
        ),
        SensorState::Invalid => log::warn!(
            "[SENSOR] {:?} 0x{:02X} invalid",
            reading.kind,
            reading.address
        ),
        SensorState::Fault => log::warn!(
            "[SENSOR] {:?} 0x{:02X} fault",
            reading.kind,
            reading.address
        ),
    }
}

#[cfg(feature = "sensors")]
fn scan(bus: &'static SharedI2cBus) {
    let mut probe = I2cDevice::new(bus);
    let mut found = 0u8;
    for addr in SCAN_START..=SCAN_END {
        if probe.write(addr, &[]).is_ok() {
            found += 1;
            log::info!("[SENSOR] scan found 0x{addr:02X}");
        }
    }
    log::info!(
        "[SENSOR] scan 0x{:02X}..=0x{:02X} at {} kHz: {} found",
        SCAN_START,
        SCAN_END,
        SENSOR_I2C_FREQ_HZ / 1000,
        found
    );
}

/// Wires the sensors onto a bus the board already owns.
pub(super) fn attach(bus: &'static SharedI2cBus) -> SensorSet {
    SensorSet::from_bus(bus)
}

#[cfg(feature = "sensors")]
pub(super) fn bring_up(
    i2c0: I2C0<'static>,
    sda: GPIO1<'static>,
    scl: GPIO2<'static>,
) -> Result<SensorSet, BoardError> {
    let i2c = esp_hal::i2c::master::I2c::new(
        i2c0,
        esp_hal::i2c::master::Config::default().with_frequency(Rate::from_hz(SENSOR_I2C_FREQ_HZ)),
    )
    .map_err(BoardError::I2cConfig)?
    .with_sda(sda)
    .with_scl(scl);
    let bus: &'static SharedI2cBus =
        SENSOR_I2C_BUS.init(Mutex::<CriticalSectionRawMutex, _>::new(RefCell::new(i2c)));
    scan(bus);
    Ok(SensorSet::from_bus(bus))
}
