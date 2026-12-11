//! Network, setup and question text: the words the link's readings become.

#[cfg(test)]
mod tests;

use crate::services::network::controller::{ControlKind, confirm_verb};
use crate::services::network::shape::{DIALOG_GLYPHS, LIST_ROWS};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::Confirm;
use crate::shared::intent::{Key, Layer};
use crate::shared::model::Entry;
use iot_core::drivers::network::{
    AccessPoint, Ipv4, LinkPhase, LinkStatus, NetworkError, SSID_BYTES, SetupPass,
};
use iot_core::ui::font::Face;
use iot_core::ui::panel::GLYPH;
use iot_core::ui::text::{fit, write_u16, write_u64};

/// An SSID's own maximum, plus the mark that says it was cut.
pub(super) const NAME_BYTES: usize = SSID_BYTES + 1;

/// The text is ASCII, but the name it names is not.
pub(super) const DIALOG_BYTES: usize = SSID_BYTES + 16;

pub use crate::shared::ui::widgets::http_report::{HTTP_BYTES, format_http};

pub(super) const NETWORK_NAME_W: usize = 24 * GLYPH;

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

/// As `first-last/total`.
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

// The tail, because the end is what was just typed; a cut gets a leading `+`, one of the
// row's own glyphs, so it cannot run into the phase word.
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

/// A failure says what failed, not that it failed: the driver logs its own error code with
/// the call.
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

/// A single dash while there is none.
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

pub fn format_bars(bars: u8, buf: &mut [u8; 4]) -> &[u8] {
    let bars = bars.min(4);
    for (index, glyph) in buf.iter_mut().enumerate() {
        *glyph = if (index as u8) < bars { b'#' } else { b'.' };
    }
    &buf[..]
}

/// Cut by pixels, because a hanzi is two cells wide and three bytes long.
pub fn format_network_name(ap: AccessPoint, width: usize, buf: &mut [u8; NAME_BYTES]) -> &[u8] {
    match ap.ssid.as_display_text() {
        Some(name) => fit(name, width, buf),
        None => {
            let n = write_bssid(&ap.bssid, buf);
            &buf[..n]
        }
    }
}

pub const fn body(confirm: Confirm, lang: Lang) -> &'static [u8] {
    match confirm {
        Confirm::Leave => Msg::LeaveBody.bytes(lang),
        Confirm::Forget(_) => Msg::ForgetBody.bytes(lang),
    }
}

/// Derived, not carried in the state: the network task derives it the same way.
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

/// The word follows the radio; the name follows the row, which the page has first.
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
