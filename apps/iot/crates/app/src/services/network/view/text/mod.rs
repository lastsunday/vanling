//! Network, setup and question text: the words the link's readings become.

#[cfg(test)]
mod tests;

use crate::services::network::controller::{ControlKind, confirm_verb};
use crate::services::network::shape::{DIALOG_GLYPHS, LIST_ROWS};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::Confirm;
use crate::shared::intent::{Key, Layer};
use crate::shared::model::{Entry, FetchReport};
use iot_core::drivers::http::HttpError;
use iot_core::drivers::network::{
    AccessPoint, Ipv4, LinkPhase, LinkStatus, NetworkError, SSID_BYTES, SetupPass,
};
use iot_core::ui::font::Face;
use iot_core::ui::panel::GLYPH;
use iot_core::ui::text::{fit, write_u16, write_u64};

/// Room a name needs in bytes: an SSID's own maximum, plus the mark that says it was cut.
pub(super) const NAME_BYTES: usize = SSID_BYTES + 1;

/// Room a dialog line needs in bytes. Its text is ASCII, but the name it names is not.
pub(super) const DIALOG_BYTES: usize = SSID_BYTES + 16;

/// Room the header's HTTP badge and the page's result line need: `HTTP `, a status, a space,
/// the body size, `B`, and the elapsed time.
pub(crate) const HTTP_BYTES: usize = 32;

/// Pixels a network name is given on a scan-list row.
pub(super) const NETWORK_NAME_W: usize = 24 * GLYPH;

/// The key grid's own words: what each control prints, and what the reveal says while the
/// draft is on screen.
pub fn key_label(key: Key, layer: Layer) -> &'static [u8] {
    match key {
        Key::Layer => match layer {
            Layer::Abc => b"123",
            Layer::Digits => b"#&?",
            Layer::Symbols => b"&+",
            Layer::More => b"abc",
        },
        Key::Shift => b"SH",
        Key::Backspace => b"<-",
        Key::Connect => b"OK",
        Key::Cancel => b"X",
        Key::Reveal => b"SHOW",
        Key::Char(_) | Key::Ime | Key::Candidate(_) | Key::Script => b"",
    }
}

pub(super) const HIDE_LABEL: &[u8] = b"HIDE";

/// The word a control's box carries.
pub const fn control_label(kind: ControlKind, lang: Lang) -> &'static [u8] {
    let msg = match kind {
        ControlKind::Cancel => Msg::Cancel,
        ControlKind::Scan => Msg::ControlScan,
        ControlKind::Wait => Msg::Wait,
        ControlKind::Leave => Msg::ControlLeave,
        ControlKind::Forget => Msg::ControlForget,
        ControlKind::Keep => Msg::ControlKeep,
        ControlKind::AccessPoint => Msg::ControlAccessPoint,
        ControlKind::Panel => Msg::ControlPanel,
        ControlKind::Pass => Msg::ControlPass,
        ControlKind::NoPass => Msg::ControlNoPass,
        ControlKind::Test => Msg::ControlTest,
    };
    msg.bytes(lang)
}

/// The scan list's window, as `first-last/total`, on the page's title row.
pub fn format_window(top: u8, rows: usize, buf: &mut [u8; 12]) -> &[u8] {
    let first = usize::from(top) + 1;
    let last = (usize::from(top) + LIST_ROWS).min(rows);
    let mut n = write_u64(first as u64, buf, 0);
    buf[n] = b'-';
    n = write_u64(last as u64, buf, n + 1);
    buf[n] = b'/';
    n = write_u64(rows as u64, buf, n + 1);
    &buf[..n]
}

// The draft as the row above the keyboard shows it: masked, or as typed while revealed. The
// tail, because the end is what was just typed; what does not fit gets a leading `+`, one of
// the row's own glyphs, so it cannot run into the phase word.
pub fn format_psk<'a>(entry: &Entry, revealed: bool, buf: &'a mut [u8]) -> &'a [u8] {
    let shown = entry.len().min(buf.len());
    let more = entry.len() > shown;
    let tail = if more { shown - 1 } else { shown };
    let mut n = 0;
    if more {
        buf[0] = b'+';
        n = 1;
    }
    let bytes = entry.as_bytes();
    for (slot, byte) in buf[n..n + tail]
        .iter_mut()
        .zip(&bytes[bytes.len() - tail..])
    {
        *slot = match (revealed, byte.is_ascii_graphic()) {
            (true, true) => *byte,
            (true, false) => b'?',
            (false, _) => b'*',
        };
    }
    &buf[..n + tail]
}

/// The link's phase as one four-glyph word, and a failure as what failed rather than as the
/// fact of failing: the driver logs its own error code with the call that produced it, so
/// the panel's job is to say which of the kinds it was.
pub fn format_phase(phase: LinkPhase, buf: &mut [u8; 4]) -> &[u8] {
    let word: &[u8] = match phase {
        LinkPhase::Off => b"OFF",
        LinkPhase::Scanning => b"SCAN",
        LinkPhase::Connecting => b"JOIN",
        LinkPhase::Connected => b"UP",
        LinkPhase::Failed(NetworkError::Busy) => b"BUSY",
        LinkPhase::Failed(NetworkError::InvalidArguments) => b"NAME",
        LinkPhase::Failed(NetworkError::NoMemory) => b"MEM",
        LinkPhase::Failed(NetworkError::NotFound) => b"NOAP",
        LinkPhase::Failed(NetworkError::Credentials) => b"AUTH",
        LinkPhase::Failed(NetworkError::Driver) => b"DRV",
    };
    buf[..word.len()].copy_from_slice(word);
    &buf[..word.len()]
}

/// The address DHCP handed out, as a dotted quad, or a single dash while there is none.
pub fn format_address(address: Option<Ipv4>, buf: &mut [u8; 16]) -> &[u8] {
    let Some(address) = address else {
        buf[0] = b'-';
        return &buf[..1];
    };
    let mut n = 0;
    for (index, octet) in address.octets().iter().enumerate() {
        if index > 0 {
            buf[n] = b'.';
            n += 1;
        }
        n = write_u16(u16::from(*octet), buf, n);
    }
    &buf[..n]
}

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

/// Signal strength as four glyphs, filled for each bar the reading earns.
pub fn format_bars(bars: u8, buf: &mut [u8; 4]) -> &[u8] {
    let bars = bars.min(4);
    for (index, glyph) in buf.iter_mut().enumerate() {
        *glyph = if (index as u8) < bars { b'#' } else { b'.' };
    }
    &buf[..]
}

/// A row's name: the SSID when the radio reported text, and the BSSID when it did not. The
/// name is cut by pixels, because a hanzi is two cells wide and three bytes long.
pub fn format_network_name(ap: AccessPoint, width: usize, buf: &mut [u8; NAME_BYTES]) -> &[u8] {
    match ap.ssid.as_display_text() {
        Some(name) => fit(name, width, buf),
        None => {
            let n = write_bssid(&ap.bssid, buf);
            &buf[..n]
        }
    }
}

/// The consequence under the question: what the action costs, in the box's own width.
pub const fn body(confirm: Confirm, lang: Lang) -> &'static [u8] {
    match confirm {
        Confirm::Leave => Msg::LeaveBody.bytes(lang),
        Confirm::Forget(_) => Msg::ForgetBody.bytes(lang),
    }
}

/// The setup access point's own name, derived from the board's address here rather than
/// carried in the state: the network task derives it the same way, and two copies of one
/// name are one copy too many.
pub fn format_setup_name(mac: Option<[u8; 6]>, buf: &mut [u8; NAME_BYTES]) -> &[u8] {
    let Some(mac) = mac else {
        return b"";
    };
    let name = iot_core::provision::setup_ap_ssid(crate::assets::AP_PREFIX, mac);
    let Some(text) = name.as_display_text() else {
        return b"";
    };
    let text = text.as_bytes();
    let taken = text.len().min(buf.len());
    buf[..taken].copy_from_slice(&text[..taken]);
    &buf[..taken]
}

/// The announcement's second line: the access point a phone has to join.
pub fn format_setup_notice_body(
    mac: Option<[u8; 6]>,
    lang: Lang,
    buf: &mut [u8; NAME_BYTES],
) -> &[u8] {
    let mut name = [0u8; NAME_BYTES];
    let name = format_setup_name(mac, &mut name);
    if name.is_empty() {
        return b"";
    }
    let prefix = Msg::SetupApPrefix.bytes(lang);
    let taken = name.len().min(buf.len() - prefix.len());
    buf[..prefix.len()].copy_from_slice(prefix);
    buf[prefix.len()..prefix.len() + taken].copy_from_slice(&name[..taken]);
    &buf[..prefix.len() + taken]
}

/// The access point's passphrase, or the fact that it has none.
pub fn format_setup_pass<'a>(
    password: Option<&SetupPass>,
    lang: Lang,
    buf: &'a mut [u8; NAME_BYTES],
) -> &'a [u8] {
    let Some(password) = password else {
        let open = Msg::SetupOpen.bytes(lang);
        let taken = open.len().min(buf.len());
        buf[..taken].copy_from_slice(&open[..taken]);
        return &buf[..taken];
    };
    let prefix = Msg::SetupPassPrefix.bytes(lang);
    let text = password.as_bytes();
    let taken = text.len().min(buf.len() - prefix.len());
    buf[..prefix.len()].copy_from_slice(prefix);
    buf[prefix.len()..prefix.len() + taken].copy_from_slice(&text[..taken]);
    &buf[..prefix.len() + taken]
}

/// The question itself: the verb, and the network it is about in quotes.
pub fn format_question(
    confirm: Confirm,
    link: LinkStatus,
    lang: Lang,
    buf: &mut [u8; DIALOG_BYTES],
) -> &[u8] {
    let verb = control_label(confirm_verb(confirm), lang);
    buf[..verb.len()].copy_from_slice(verb);
    let mut n = verb.len();
    let Some(ap) = confirm.network(link) else {
        return &buf[..n];
    };
    buf[n] = b' ';
    buf[n + 1] = b'"';
    n += 2;
    let room = DIALOG_GLYPHS * GLYPH - Face::new().measure(verb) - 4 * GLYPH;
    let mut name = [0u8; NAME_BYTES];
    let name = format_network_name(ap, room, &mut name);
    buf[n..n + name.len()].copy_from_slice(name);
    n += name.len();
    buf[n] = b'"';
    buf[n + 1] = b'?';
    &buf[..n + 2]
}

/// The join box's own title: the word for the stage the radio has reached, and the network
/// the attempt is for. The word follows the radio's own report; the name follows the row the
/// page handed over, which it has before the radio does.
pub fn format_joining_title(
    associated: bool,
    name: Option<AccessPoint>,
    lang: Lang,
    buf: &mut [u8; DIALOG_BYTES],
) -> &[u8] {
    let word = if associated {
        Msg::Joined.bytes(lang)
    } else {
        Msg::Joining.bytes(lang)
    };
    buf[..word.len()].copy_from_slice(word);
    let mut n = word.len();
    let Some(ap) = name else {
        return &buf[..n];
    };
    buf[n] = b' ';
    n += 1;
    let room = DIALOG_GLYPHS * GLYPH - Face::new().measure(word) - GLYPH;
    let mut name = [0u8; NAME_BYTES];
    let name = format_network_name(ap, room, &mut name);
    buf[n..n + name.len()].copy_from_slice(name);
    &buf[..n + name.len()]
}

/// What the join box says under the word: which of the two things the attempt is waiting
/// on.
pub const fn joining_body(associated: bool, lang: Lang) -> &'static [u8] {
    if associated {
        Msg::AssociatedBody.bytes(lang)
    } else {
        Msg::AssociatingBody.bytes(lang)
    }
}

fn write_bssid(bssid: &[u8; 6], buf: &mut [u8; NAME_BYTES]) -> usize {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut n = 0;
    for (index, octet) in bssid.iter().enumerate() {
        if index > 0 {
            buf[n] = b':';
            n += 1;
        }
        buf[n] = HEX[usize::from(octet >> 4)];
        buf[n + 1] = HEX[usize::from(octet & 0x0f)];
        n += 2;
    }
    n
}
