//! The two fixed readings a page prints in a value cell: a date and a clock time.

use iot_core::ui::text::{Fmt, format_u16};

/// `YYYY-MM-DD`, at most eleven bytes.
pub fn date(year: u16, month: u8, day: u8) -> Fmt<11> {
    let mut buf = [0u8; 11];
    let text = format_u16(year);
    buf[..text.len()].copy_from_slice(&text);
    buf[text.len()] = b'-';
    let at = two(&mut buf, text.len() + 1, month);
    buf[at] = b'-';
    let at = two(&mut buf, at + 1, day);
    Fmt::from_run(&buf[..at])
}

/// `HH:MM:SS`, always eight bytes.
pub fn time(hour: u8, minute: u8, second: u8) -> Fmt<8> {
    let mut buf = [0u8; 8];
    let at = two(&mut buf, 0, hour);
    buf[at] = b':';
    let at = two(&mut buf, at + 1, minute);
    buf[at] = b':';
    let at = two(&mut buf, at + 1, second);
    Fmt::from_run(&buf[..at])
}

fn two(buf: &mut [u8], at: usize, value: u8) -> usize {
    buf[at] = b'0' + value / 10;
    buf[at + 1] = b'0' + value % 10;
    at + 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_and_a_clock_keep_two_digits() {
        assert_eq!(&*date(2026, 1, 9), b"2026-01-09");
        assert_eq!(&*time(9, 5, 30), b"09:05:30");
    }

    #[test]
    fn the_widest_year_still_fits() {
        assert_eq!(&*date(u16::MAX, 12, 31), b"65535-12-31");
    }
}
