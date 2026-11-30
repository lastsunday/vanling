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

/// A wall-clock time, to the second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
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
