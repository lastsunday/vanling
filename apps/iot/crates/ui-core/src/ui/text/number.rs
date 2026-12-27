//! Numeric glyphs: every format returns the run it wrote, so no page carries a buffer.

use core::ops::Deref;

/// A formatted run: `N` bytes of room and the prefix that is real.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fmt<const N: usize> {
    bytes: [u8; N],
    len: u8,
}

impl<const N: usize> Fmt<N> {
    const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    fn filled(bytes: [u8; N], len: usize) -> Self {
        Self {
            bytes,
            len: len as u8,
        }
    }

    /// A run copied into a fresh buffer, for formats assembled outside this module.
    pub fn from_run(run: &[u8]) -> Self {
        let mut fmt = Self::new();
        let len = run.len().min(N);
        fmt.bytes[..len].copy_from_slice(&run[..len]);
        fmt.len = len as u8;
        fmt
    }

    /// The same run in a wider buffer, so arms of different widths share one type.
    pub fn widened<const M: usize>(self) -> Fmt<M> {
        Fmt::from_run(&self)
    }
}

impl<const N: usize> Deref for Fmt<N> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

impl<const N: usize> AsRef<[u8]> for Fmt<N> {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

/// A coordinate pair written `x y`, or `-` when there is none.
pub fn format_pair(pair: Option<(u16, u16)>) -> Fmt<11> {
    let mut buf = [0u8; 11];
    let n = match pair {
        Some((x, y)) => {
            let n = write_u16(x, &mut buf, 0);
            buf[n] = b' ';
            write_u16(y, &mut buf, n + 1)
        }
        None => {
            buf[0] = b'-';
            1
        }
    };
    Fmt::filled(buf, n)
}

/// A `u32` for counters that outgrow a `u16`.
pub fn format_u32(value: u32) -> Fmt<10> {
    let mut buf = [0u8; 10];
    let n = write_u64(u64::from(value), &mut buf, 0);
    Fmt::filled(buf, n)
}

/// A dotted quad, or `-` when there is none.
pub fn format_ipv4(address: Option<[u8; 4]>) -> Fmt<16> {
    let mut buf = [0u8; 16];
    let Some(address) = address else {
        buf[0] = b'-';
        return Fmt::filled(buf, 1);
    };
    let mut n = 0;
    for (index, octet) in address.into_iter().enumerate() {
        if index > 0 {
            buf[n] = b'.';
            n += 1;
        }
        n = write_u16(u16::from(octet), &mut buf, n);
    }
    Fmt::filled(buf, n)
}

/// Decimal ASCII digits of `value` (no leading zeros) from `n`, as the index one past the last.
pub fn write_u16(value: u16, buf: &mut [u8], n: usize) -> usize {
    write_u64(u64::from(value), buf, n)
}

pub fn format_u16(value: u16) -> Fmt<5> {
    let mut buf = [0u8; 5];
    let n = write_u16(value, &mut buf, 0);
    Fmt::filled(buf, n)
}

/// Decimal ASCII digits of `value` (no leading zeros) written into `buf` from `n`.
pub fn write_u64(mut value: u64, buf: &mut [u8], mut n: usize) -> usize {
    let mut tmp = [0u8; 20];
    let mut len = 0;
    loop {
        tmp[len] = b'0' + (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    for &digit in tmp[..len].iter().rev() {
        buf[n] = digit;
        n += 1;
    }
    n
}

/// The decimation ratio as `r:c`, from the register's row and column nibbles.
pub fn write_ratio(subsample: u8) -> Fmt<3> {
    let mut buf = [0u8; 3];
    buf[0] = b'0' + (subsample >> 4);
    buf[1] = b':';
    buf[2] = b'0' + (subsample & 0x0f);
    Fmt::filled(buf, 3)
}

/// A signed `i32`, magnitude first so `i32::MIN` has no special case.
pub fn format_i32(value: i32) -> Fmt<11> {
    let mut buf = [0u8; 11];
    let n = write_signed(value.unsigned_abs() as u64, value < 0, &mut buf, 0);
    Fmt::filled(buf, n)
}

/// The sign, when there is one, then [`write_u64`]'s digits.
pub fn write_signed(magnitude: u64, negative: bool, buf: &mut [u8], mut n: usize) -> usize {
    if negative {
        buf[n] = b'-';
        n += 1;
    }
    write_u64(magnitude, buf, n)
}

/// A sound level as `<digits> dBA`.
pub fn format_dba(decibels: i16) -> Fmt<9> {
    let mut buf = [0u8; 9];
    let n = write_u64(u64::from(decibels.unsigned_abs()), &mut buf, 0);
    buf[n] = b' ';
    buf[n + 1..n + 4].copy_from_slice(b"dBA");
    Fmt::filled(buf, n + 4)
}

/// Tenths as `<whole>.<digit>`.
pub fn format_tenths(value: i32) -> Fmt<12> {
    let mut buf = [0u8; 12];
    let magnitude = value.unsigned_abs() as u64;
    let n = write_signed(magnitude / 10, value < 0, &mut buf, 0);
    buf[n] = b'.';
    buf[n + 1] = b'0' + (magnitude % 10) as u8;
    Fmt::filled(buf, n + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_prints_its_widest_value_without_cutting() {
        assert_eq!(&*format_u16(u16::MAX), b"65535");
        assert_eq!(&*format_u32(u32::MAX), b"4294967295");
        assert_eq!(&*format_i32(i32::MIN), b"-2147483648");
        assert_eq!(&*format_tenths(i32::MIN), b"-214748364.8");
        assert_eq!(&*format_dba(i16::MIN), b"32768 dBA");
        assert_eq!(&*format_pair(Some((u16::MAX, u16::MAX))), b"65535 65535");
        assert_eq!(&*write_ratio(0x21), b"2:1");
        assert_eq!(&*format_ipv4(Some([255; 4])), b"255.255.255.255");
    }

    #[test]
    fn a_missing_pair_is_a_dash() {
        assert_eq!(&*format_pair(None), b"-");
    }

    #[test]
    fn tenths_keep_one_decimal_and_a_sign() {
        assert_eq!(&*format_tenths(0), b"0.0");
        assert_eq!(&*format_tenths(-1234), b"-123.4");
    }
}
