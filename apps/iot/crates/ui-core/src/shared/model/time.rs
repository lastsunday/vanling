//! The calendar day and the wall-clock time a page picks and a record keeps.

/// The first and last year a picker offers.
pub const MIN_YEAR: u16 = 1970;
pub const MAX_YEAR: u16 = 2100;

/// A calendar day, as a month grid marks it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MonthDay {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

impl MonthDay {
    /// Turns the calendar `delta` months, keeping the day inside the month it lands in.
    pub fn shift(&mut self, delta: i32) {
        let mut month = i32::from(self.month) + delta;
        let mut year = i32::from(self.year);
        while month < 1 {
            month += 12;
            year -= 1;
        }
        while month > 12 {
            month -= 12;
            year += 1;
        }
        self.year = year.clamp(i32::from(MIN_YEAR), i32::from(MAX_YEAR)) as u16;
        self.month = month as u8;
        self.day = self.day.min(days_in_month(self.year, self.month).max(1));
    }

    /// Marks `day` when the current month has it.
    pub fn set_day(&mut self, day: u8) {
        if day > 0 && u16::from(day) <= u16::from(days_in_month(self.year, self.month)) {
            self.day = day;
        }
    }
}

/// Fixed minute offset from UTC. Only offsets in quarter-hour steps are accepted; no IANA
/// zones or daylight-saving rules live on the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UtcOffset(i16);

impl UtcOffset {
    pub const MIN_MINUTES: i16 = -720;
    pub const MAX_MINUTES: i16 = 840;
    pub const STEP_MINUTES: i16 = 15;
    pub const DEFAULT_MINUTES: i16 = 480;

    pub const fn from_minutes(minutes: i16) -> Option<Self> {
        if minutes >= Self::MIN_MINUTES
            && minutes <= Self::MAX_MINUTES
            && minutes % Self::STEP_MINUTES == 0
        {
            Some(Self(minutes))
        } else {
            None
        }
    }

    pub const fn minutes(self) -> i16 {
        self.0
    }

    /// The next quarter-hour option, wrapping at the top of the range.
    pub const fn next(self) -> Self {
        if self.0 >= Self::MAX_MINUTES {
            Self::from_minutes_unchecked(Self::MIN_MINUTES)
        } else {
            Self::from_minutes_unchecked(self.0 + Self::STEP_MINUTES)
        }
    }

    /// The previous quarter-hour option, wrapping at the bottom of the range.
    pub const fn prev(self) -> Self {
        if self.0 <= Self::MIN_MINUTES {
            Self::from_minutes_unchecked(Self::MAX_MINUTES)
        } else {
            Self::from_minutes_unchecked(self.0 - Self::STEP_MINUTES)
        }
    }

    const fn from_minutes_unchecked(minutes: i16) -> Self {
        Self(minutes)
    }

    /// A fixed `UTC±HH:MM` label.
    pub const fn label(self) -> OffsetLabel {
        let sign = if self.0 < 0 { b'-' } else { b'+' };
        let magnitude = self.0.unsigned_abs();
        let hours = magnitude / 60;
        let minutes = magnitude % 60;
        OffsetLabel {
            bytes: [
                b'U',
                b'T',
                b'C',
                sign,
                b'0' + (hours / 10) as u8,
                b'0' + (hours % 10) as u8,
                b':',
                b'0' + (minutes / 10) as u8,
                b'0' + (minutes % 10) as u8,
            ],
        }
    }
}

impl Default for UtcOffset {
    fn default() -> Self {
        Self(Self::DEFAULT_MINUTES)
    }
}

/// The nine ASCII bytes of a [`UtcOffset`] label, avoiding allocation in the footer/page path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OffsetLabel {
    bytes: [u8; 9],
}

impl OffsetLabel {
    pub const fn as_bytes(&self) -> &[u8; 9] {
        &self.bytes
    }
}

/// A wall-clock time, to the second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl TimeOfDay {
    /// Seconds since UTC midnight, the form SNTP and an RTC share.
    pub const fn day_seconds(self) -> u32 {
        ((self.hour as u32 % 24) * 3_600 + (self.minute as u32 % 60) * 60 + self.second as u32 % 60)
            % 86_400
    }

    /// The UTC time of day `secs` names on any era-aligned clock.
    pub const fn from_day_seconds(secs: u32) -> Self {
        let day = secs % 86_400;
        Self {
            hour: (day / 3_600) as u8,
            minute: ((day % 3_600) / 60) as u8,
            second: (day % 60) as u8,
        }
    }
}

/// A wall clock anchored to the millisecond uptime clock. Keeping the anchor rather than a
/// ticking value means the footer only reads the time when it draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallClock {
    base_ms: u32,
    base_secs: u32,
}

impl WallClock {
    pub const fn new(now_ms: u32, time: TimeOfDay) -> Self {
        Self {
            base_ms: now_ms,
            base_secs: time.day_seconds(),
        }
    }

    pub const fn at(&self, now_ms: u32) -> TimeOfDay {
        let elapsed = now_ms.wrapping_sub(self.base_ms);
        let secs = self.base_secs.wrapping_add(elapsed / 1_000) % 86_400;
        TimeOfDay::from_day_seconds(secs)
    }

    /// The next `HH:MM` boundary at or after `now_ms`.
    pub const fn next_minute_ms(&self, now_ms: u32) -> u32 {
        let elapsed = now_ms.wrapping_sub(self.base_ms);
        let secs = self.base_secs.wrapping_add(elapsed / 1_000) % 86_400;
        let sub_ms = elapsed % 1_000;
        let until_minute = 60 - secs % 60;
        now_ms.wrapping_add(until_minute * 1_000 - sub_ms)
    }
}

/// Days in `month`, with February following the Gregorian rule.
pub const fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

const fn leap(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

/// The column the first day falls on, Monday as zero.
pub const fn first_weekday(year: u16, month: u8) -> u8 {
    (weekday(year, month, 1) + 6) % 7
}

/// Sakamoto's day of week: Sunday as zero.
const fn weekday(year: u16, month: u8, day: u8) -> u8 {
    const SHIFT: [u8; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let year = if month < 3 {
        year as u32 - 1
    } else {
        year as u32
    };
    ((year + year / 4 - year / 100 + year / 400 + SHIFT[month as usize - 1] as u32 + day as u32)
        % 7) as u8
}
