//! HTTP request results as a page prints them: the header's badge and a table row.

use crate::shared::model::FetchReport;
use iot_core::drivers::http::HttpError;
use iot_core::ui::text::{write_u16, write_u64};

/// Room a result line needs: `HTTP `, a status, a space, the body size, `B`, and the
/// elapsed time.
pub const HTTP_BYTES: usize = 32;

/// The header's badge: the status and body size, or the transport's own short reason.
pub fn format_http(report: FetchReport, elapsed: Option<u32>, buf: &mut [u8; HTTP_BYTES]) -> &[u8] {
    buf[..5].copy_from_slice(b"HTTP ");
    let mut n = 5 + write_report(report, &mut buf[5..]);
    n += write_elapsed(elapsed, buf, n);
    &buf[..n]
}

/// A table row's result, without the badge's `HTTP ` prefix.
pub fn format_http_row(
    report: FetchReport,
    elapsed: Option<u32>,
    buf: &mut [u8; HTTP_BYTES],
) -> &[u8] {
    let mut n = write_report(report, buf);
    n += write_elapsed(elapsed, buf, n);
    &buf[..n]
}

/// How long a request took: whole milliseconds under a second, then one decimal.
pub fn format_elapsed(ms: u32, buf: &mut [u8; 8]) -> &[u8] {
    if ms < 1_000 {
        let n = write_u64(u64::from(ms), buf, 0);
        buf[n..n + 2].copy_from_slice(b"ms");
        return &buf[..n + 2];
    }
    let tenths = (ms + 50) / 100;
    let mut n = write_u64(u64::from(tenths / 10), buf, 0);
    buf[n] = b'.';
    buf[n + 1] = b'0' + (tenths % 10) as u8;
    buf[n + 2] = b's';
    n += 3;
    &buf[..n]
}

fn write_elapsed(elapsed: Option<u32>, buf: &mut [u8], at: usize) -> usize {
    let Some(ms) = elapsed else {
        return 0;
    };
    let mut text = [0u8; 8];
    let text = format_elapsed(ms, &mut text);
    buf[at] = b' ';
    buf[at + 1..at + 1 + text.len()].copy_from_slice(text);
    text.len() + 1
}

/// A check-all's tally, as `OK answered/total`.
pub fn format_batch(answered: u8, total: u8, buf: &mut [u8; HTTP_BYTES]) -> &[u8] {
    buf[..3].copy_from_slice(b"OK ");
    let mut n = write_u16(u16::from(answered), buf, 3);
    buf[n] = b'/';
    n = write_u16(u16::from(total), buf, n + 1);
    &buf[..n]
}

fn write_report(report: FetchReport, buf: &mut [u8]) -> usize {
    let mut n = 0;
    match report {
        FetchReport::Done { status, bytes } => {
            n = write_u16(status, buf, n);
            buf[n] = b' ';
            n += 1;
            n = write_u64(u64::from(bytes), buf, n);
            buf[n] = b'B';
            n += 1;
        }
        FetchReport::Failed(error) => {
            buf[n..n + 3].copy_from_slice(b"ERR");
            n += 3;
            buf[n] = b' ';
            n += 1;
            let tag = http_error_tag(error);
            buf[n..n + tag.len()].copy_from_slice(tag);
            n += tag.len();
        }
    }
    n
}

const fn http_error_tag(error: HttpError) -> &'static [u8] {
    match error {
        HttpError::NoLink => b"LINK",
        HttpError::BadUrl => b"URL",
        HttpError::Dns => b"DNS",
        HttpError::Connect => b"CONN",
        HttpError::Io => b"IO",
        HttpError::TooSmall => b"BUF",
        HttpError::Timeout => b"TIME",
        HttpError::Tls => b"TLS",
        HttpError::Cancelled => b"STOP",
    }
}
