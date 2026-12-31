//! Latest inventory from the optional I²C sensors. Entries are physical slots, not one
//! flattened value per kind, so two devices of the same model stay distinct.

pub const MAX_SENSOR_ENTRIES: usize = 12;

pub const SENSOR_BMP180: u8 = 0;
pub const SENSOR_DHT12: u8 = 1;
pub const SENSOR_DS3231: u8 = 2;
pub const SENSOR_PCF8591: u8 = 3;

pub const SENSOR_ABSENT: u8 = 0;
pub const SENSOR_READY: u8 = 1;
pub const SENSOR_INVALID: u8 = 2;
pub const SENSOR_FAULT: u8 = 3;

/// The last RTC write result, reported by the worker that owns the I²C bus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockWrite {
    #[default]
    Idle,
    Saving,
    Confirmed,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CivilTime {
    pub year: u16,
    pub month: u8,
    pub date: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl CivilTime {
    pub fn valid(self) -> bool {
        (2000..2200).contains(&self.year)
            && (1..=12).contains(&self.month)
            && self.date >= 1
            && self.date <= days_in_month(self.year, self.month)
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
    }

    /// Converts this UTC wall time to the local wall time at `offset`.
    pub fn from_utc(utc: Self, offset: super::time::UtcOffset) -> Option<Self> {
        if !utc.valid() {
            return None;
        }
        let seconds = utc.to_epoch_seconds()? + i64::from(offset.minutes()) * 60;
        Self::from_epoch_seconds(seconds)
    }

    /// Converts this local wall time at `offset` back to UTC.
    pub fn to_utc(self, offset: super::time::UtcOffset) -> Option<Self> {
        if !self.valid() {
            return None;
        }
        let seconds = self.to_epoch_seconds()? - i64::from(offset.minutes()) * 60;
        Self::from_epoch_seconds(seconds)
    }

    /// Shifts wall time by `minutes` across calendar boundaries.
    pub fn shift_minutes(self, minutes: i32) -> Option<Self> {
        if !self.valid() {
            return None;
        }
        let seconds = self.to_epoch_seconds()? + i64::from(minutes) * 60;
        Self::from_epoch_seconds(seconds)
    }

    /// Seconds since the Unix epoch for this UTC calendar time.
    pub fn to_epoch_seconds(self) -> Option<i64> {
        let days = days_from_civil(
            i32::from(self.year),
            i32::from(self.month),
            i32::from(self.date),
        );
        Some(
            i64::from(days) * 86_400
                + i64::from(self.hour) * 3_600
                + i64::from(self.minute) * 60
                + i64::from(self.second),
        )
    }

    /// The valid UTC calendar time at `seconds` since the Unix epoch.
    pub fn from_epoch_seconds(seconds: i64) -> Option<Self> {
        let days = i32::try_from(seconds.div_euclid(86_400)).ok()?;
        let day_seconds = seconds.rem_euclid(86_400);
        let (year, month, date) = civil_from_days(days);
        let time = Self {
            year: u16::try_from(year).ok()?,
            month: u8::try_from(month).ok()?,
            date: u8::try_from(date).ok()?,
            hour: (day_seconds / 3_600) as u8,
            minute: ((day_seconds % 3_600) / 60) as u8,
            second: (day_seconds % 60) as u8,
        };
        time.valid().then_some(time)
    }
}

/// Days since 1970-01-01 from a proleptic Gregorian date.
fn days_from_civil(year: i32, month: i32, day: i32) -> i32 {
    let year = year - i32::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let shifted = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * shifted + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The proleptic Gregorian date from days since 1970-01-01.
fn civil_from_days(days: i32) -> (i32, i32, i32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (year + i32::from(month <= 2), month, day)
}

/// Physical environment slots a supported board can probe, excluding the RTC.
pub const ENV_SLOTS: [(u8, u8); 11] = [
    (SENSOR_BMP180, 0x77),
    (SENSOR_BMP180, 0x76),
    (SENSOR_DHT12, 0x5C),
    (SENSOR_PCF8591, 0x48),
    (SENSOR_PCF8591, 0x49),
    (SENSOR_PCF8591, 0x4A),
    (SENSOR_PCF8591, 0x4B),
    (SENSOR_PCF8591, 0x4C),
    (SENSOR_PCF8591, 0x4D),
    (SENSOR_PCF8591, 0x4E),
    (SENSOR_PCF8591, 0x4F),
];

pub const fn days_in_month(year: u16, month: u8) -> u8 {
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

const PAYLOAD_BYTES: usize = 8;

/// One slot's reading in packed form: the intent ring holds eight copies, so the payload is
/// the widest kind's fields (BMP180's temperature and pressure) rather than one field per
/// possible kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorEntry {
    kind: u8,
    address: u8,
    state: u8,
    data: [u8; PAYLOAD_BYTES],
}

impl SensorEntry {
    pub const fn empty() -> Self {
        Self {
            kind: SENSOR_BMP180,
            address: 0,
            state: SENSOR_ABSENT,
            data: [0; PAYLOAD_BYTES],
        }
    }

    pub const fn bmp180(address: u8, state: u8, temperature_c_x10: i16, pressure_pa: i32) -> Self {
        let t = temperature_c_x10.to_le_bytes();
        let p = pressure_pa.to_le_bytes();
        Self {
            kind: SENSOR_BMP180,
            address,
            state,
            data: [t[0], t[1], p[0], p[1], p[2], p[3], 0, 0],
        }
    }

    pub const fn dht12(
        address: u8,
        state: u8,
        temperature_c_x10: i16,
        humidity_rh_x10: u16,
    ) -> Self {
        let t = temperature_c_x10.to_le_bytes();
        let h = humidity_rh_x10.to_le_bytes();
        Self {
            kind: SENSOR_DHT12,
            address,
            state,
            data: [t[0], t[1], h[0], h[1], 0, 0, 0, 0],
        }
    }

    pub const fn ds3231(address: u8, state: u8, clock: CivilTime) -> Self {
        let y = clock.year.to_le_bytes();
        Self {
            kind: SENSOR_DS3231,
            address,
            state,
            data: [
                y[0],
                y[1],
                clock.month,
                clock.date,
                clock.hour,
                clock.minute,
                clock.second,
                0,
            ],
        }
    }

    pub const fn pcf8591(address: u8, state: u8, raw_adc: [u8; 4]) -> Self {
        Self {
            kind: SENSOR_PCF8591,
            address,
            state,
            data: [raw_adc[0], raw_adc[1], raw_adc[2], raw_adc[3], 0, 0, 0, 0],
        }
    }

    pub fn from_parts(kind: u8, address: u8, state: u8, data: [u8; PAYLOAD_BYTES]) -> Option<Self> {
        (kind <= SENSOR_PCF8591 && state <= SENSOR_FAULT).then_some(Self {
            kind,
            address,
            state,
            data,
        })
    }

    pub const fn kind(&self) -> u8 {
        self.kind
    }

    pub const fn address(&self) -> u8 {
        self.address
    }

    pub const fn state(&self) -> u8 {
        self.state
    }

    pub const fn payload(&self) -> [u8; PAYLOAD_BYTES] {
        self.data
    }

    pub const fn is_environment(&self) -> bool {
        matches!(self.kind, SENSOR_BMP180 | SENSOR_DHT12 | SENSOR_PCF8591)
    }

    pub fn temperature_c_x10(&self) -> Option<i16> {
        (self.state == SENSOR_READY && matches!(self.kind, SENSOR_BMP180 | SENSOR_DHT12))
            .then(|| i16::from_le_bytes([self.data[0], self.data[1]]))
    }

    pub fn humidity_rh_x10(&self) -> Option<u16> {
        (self.state == SENSOR_READY && self.kind == SENSOR_DHT12)
            .then(|| u16::from_le_bytes([self.data[2], self.data[3]]))
    }

    pub fn pressure_pa(&self) -> Option<i32> {
        (self.state == SENSOR_READY && self.kind == SENSOR_BMP180)
            .then(|| i32::from_le_bytes([self.data[2], self.data[3], self.data[4], self.data[5]]))
    }

    pub fn raw_adc(&self) -> Option<[u8; 4]> {
        (self.state == SENSOR_READY && self.kind == SENSOR_PCF8591).then_some([
            self.data[0],
            self.data[1],
            self.data[2],
            self.data[3],
        ])
    }

    pub fn raw_adc_channel(&self, channel: u8) -> Option<u8> {
        let values = self.raw_adc()?;
        values.get(usize::from(channel)).copied()
    }

    pub fn clock(&self) -> Option<CivilTime> {
        (self.state == SENSOR_READY && self.kind == SENSOR_DS3231).then(|| CivilTime {
            year: u16::from_le_bytes([self.data[0], self.data[1]]),
            month: self.data[2],
            date: self.data[3],
            hour: self.data[4],
            minute: self.data[5],
            second: self.data[6],
        })
    }
}

impl Default for SensorEntry {
    fn default() -> Self {
        Self::empty()
    }
}

/// `supported` says this board wires the sensor path at all. A supported board keeps its
/// capability icon even when every slot is absent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SensorSnapshot {
    pub supported: bool,
    entries: [SensorEntry; MAX_SENSOR_ENTRIES],
    len: u8,
}

impl SensorSnapshot {
    pub fn entries(&self) -> &[SensorEntry] {
        &self.entries[..usize::from(self.len).min(MAX_SENSOR_ENTRIES)]
    }

    pub fn set(&mut self, entries: &[SensorEntry]) {
        let len = entries.len().min(MAX_SENSOR_ENTRIES);
        self.entries = [SensorEntry::empty(); MAX_SENSOR_ENTRIES];
        self.entries[..len].copy_from_slice(&entries[..len]);
        self.len = len as u8;
    }

    pub fn environment_present(&self) -> bool {
        self.entries()
            .iter()
            .any(|entry| entry.is_environment() && entry.state() != SENSOR_ABSENT)
    }

    pub fn environment_valid(&self) -> bool {
        self.entries().iter().any(|entry| {
            entry.temperature_c_x10().is_some()
                || entry.humidity_rh_x10().is_some()
                || entry.pressure_pa().is_some()
        })
    }

    /// The entry for one canonical physical environment slot, when the probe reported it.
    pub fn env_entry(&self, kind: u8, address: u8) -> Option<SensorEntry> {
        self.entries()
            .iter()
            .copied()
            .find(|entry| entry.kind() == kind && entry.address() == address)
    }

    pub fn clock_present(&self) -> bool {
        self.entries()
            .iter()
            .any(|entry| entry.kind() == SENSOR_DS3231 && entry.state() != SENSOR_ABSENT)
    }

    pub fn clock(&self) -> Option<CivilTime> {
        self.entries()
            .iter()
            .filter_map(|entry| {
                (entry.kind() == SENSOR_DS3231)
                    .then(|| entry.clock())
                    .flatten()
            })
            .find(|clock| clock.valid())
    }

    pub fn clock_invalid(&self) -> bool {
        self.entries().iter().any(|entry| {
            entry.kind() == SENSOR_DS3231
                && (entry.state() == SENSOR_INVALID
                    || (entry.state() == SENSOR_READY
                        && entry.clock().is_some_and(|clock| !clock.valid())))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn civil() -> CivilTime {
        CivilTime {
            year: 2026,
            month: 12,
            date: 30,
            hour: 23,
            minute: 59,
            second: 58,
        }
    }

    #[test]
    fn civil_time_checks_calendar_dates_and_leap_years() {
        assert!(civil().valid());
        let mut leap = civil();
        leap.year = 2024;
        leap.month = 2;
        leap.date = 29;
        assert!(leap.valid());
        leap.year = 2026;
        assert!(!leap.valid());
        leap.year = 2100;
        assert!(!leap.valid());
        leap.year = 2000;
        assert!(leap.valid());
        let mut time = civil();
        time.hour = 24;
        assert!(!time.valid());
        time = civil();
        time.minute = 60;
        assert!(!time.valid());
        time = civil();
        time.second = 60;
        assert!(!time.valid());
    }

    #[test]
    fn snapshot_keeps_every_physical_slot_and_its_payload() {
        let bmp_76 = SensorEntry::bmp180(0x76, SENSOR_READY, 215, 101_325);
        let bmp_77 = SensorEntry::bmp180(0x77, SENSOR_READY, -105, 99_100);
        let dht = SensorEntry::dht12(0x5C, SENSOR_READY, 234, 456);
        let rtc = SensorEntry::ds3231(0x68, SENSOR_READY, civil());
        let pcf = SensorEntry::pcf8591(0x48, SENSOR_READY, [127, 64, 0, 255]);
        let mut snapshot = SensorSnapshot {
            supported: true,
            ..Default::default()
        };
        snapshot.set(&[bmp_76, bmp_77, dht, rtc, pcf]);
        assert_eq!(snapshot.entries().len(), 5);
        let kept = snapshot.entries();
        assert_eq!(kept[0].temperature_c_x10(), Some(215));
        assert_eq!(kept[0].pressure_pa(), Some(101_325));
        assert_eq!(kept[1].temperature_c_x10(), Some(-105));
        assert_eq!(kept[1].pressure_pa(), Some(99_100));
        assert_eq!(kept[2].humidity_rh_x10(), Some(456));
        assert_eq!(kept[3].clock(), Some(civil()));
        assert_eq!(kept[4].raw_adc(), Some([127, 64, 0, 255]));
        assert_eq!(kept[4].raw_adc_channel(1), Some(64));
        assert!(snapshot.environment_valid());
        assert!(snapshot.clock_present());
    }

    #[test]
    fn a_present_pcf_is_hardware_but_not_valid_environment_data() {
        let mut snapshot = SensorSnapshot {
            supported: true,
            ..Default::default()
        };
        snapshot.set(&[SensorEntry::pcf8591(0x48, SENSOR_READY, [0; 4])]);
        assert!(snapshot.environment_present());
        assert!(!snapshot.environment_valid());
        assert!(!snapshot.clock_present());
        assert_eq!(snapshot.entries()[0].temperature_c_x10(), None);
    }

    #[test]
    fn invalid_rtc_time_is_not_exposed_as_ready() {
        let mut snapshot = SensorSnapshot {
            supported: true,
            ..Default::default()
        };
        let mut invalid = civil();
        invalid.year = 0;
        snapshot.set(&[SensorEntry::ds3231(0x68, SENSOR_INVALID, invalid)]);
        assert!(snapshot.clock_present());
        assert!(snapshot.clock_invalid());
        assert_eq!(snapshot.clock(), None);

        snapshot.set(&[SensorEntry::ds3231(0x68, SENSOR_READY, invalid)]);
        assert!(snapshot.clock_invalid());
        assert_eq!(snapshot.clock(), None);
    }

    #[test]
    fn packed_entries_keep_the_intent_ring_inside_its_budget() {
        assert!(core::mem::size_of::<SensorSnapshot>() <= 160);
        assert_eq!(
            SensorEntry::empty().kind(),
            SENSOR_BMP180,
            "empty entries use a valid kind"
        );
        assert!(SensorEntry::from_parts(9, 0, 0, [0; 8]).is_none());
    }
}
