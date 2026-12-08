//! The header's three rows: the page's title and window, the link, and the draft or address.

#[cfg(test)]
mod tests;

use crate::services::network::view::text::{
    HTTP_BYTES, NAME_BYTES, format_address, format_bars, format_http, format_network_name,
    format_phase, format_psk, format_setup_name, format_window,
};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::model::{FetchReport, NetworkView};
use crate::shared::ui::draw;
use iot_core::drivers::network::{AccessPoint, Ipv4, LinkStatus};
use iot_core::provision::{MAC_TEXT_BYTES, mac_text};
use iot_core::ui::Canvas;
use iot_core::ui::panel::{GLYPH, MARGIN, RIGHT, ROW_PITCH};

pub(super) const ROW0: usize = 8;
const ROW1: usize = ROW0 + ROW_PITCH;
const ROW2: usize = ROW1 + ROW_PITCH;

/// The widest title keeps the list's window at one place in every language.
const TITLE_GLYPHS: usize = b"NETWORK".len();

/// Where the list's window starts, one blank cell after the title.
const WINDOW_X: usize = MARGIN + (TITLE_GLYPHS + 1) * GLYPH;

const BARS_GLYPHS: usize = 4;

/// Right edge of the phase word: one blank cell left of the signal bars.
const PHASE_RIGHT: isize = (RIGHT - BARS_GLYPHS * GLYPH - GLYPH) as isize;

/// Right edge of the HTTP badge: one blank cell left of the board's own address.
const HTTP_RIGHT: isize = (RIGHT - MAC_TEXT_BYTES * GLYPH - GLYPH) as isize;

/// The widest badge: `HTTP ERR ` plus the longest reason tag.
const HTTP_GLYPHS: usize = 13;

/// Pixels a network name is given on the header's network row.
const HEADER_NAME_W: usize = 24 * GLYPH;

/// Glyphs of the masked passphrase on the row above the keyboard: the whole row, so a draft
/// longer than it is marked rather than silently truncated.
const PSK_MASK_GLYPHS: usize = (RIGHT - (MARGIN + 4 * GLYPH)) / GLYPH;

const _: () = assert!(
    (WINDOW_X + 8 * GLYPH) <= RIGHT - MAC_TEXT_BYTES * GLYPH,
    "the list's window runs into this board's own address on the header's title row"
);
const _: () = assert!(
    WINDOW_X + 8 * GLYPH <= HTTP_RIGHT as usize - HTTP_GLYPHS * GLYPH,
    "the HTTP badge runs into the list's window on the header's title row"
);
const _: () = assert!(
    MARGIN + 3 * GLYPH + HEADER_NAME_W < PHASE_RIGHT as usize,
    "the name of the header's network runs into the phase word beside it"
);

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    canvas: &mut Canvas<'_>,
    lang: Lang,
    draft: NetworkView,
    link: LinkStatus,
    shown_ap: Option<AccessPoint>,
    mac: Option<[u8; 6]>,
    http: Option<FetchReport>,
    list_len: Option<usize>,
) {
    let t = move |msg: Msg| msg.bytes(lang);
    canvas.draw_text(t(Msg::PageNetwork), MARGIN, ROW0);
    if let Some(rows) = list_len {
        canvas.draw_text(
            format_window(draft.list_top, rows, &mut [0u8; 12]),
            WINDOW_X,
            ROW0,
        );
    }
    if let Some(mac) = mac {
        let mut text = [0u8; MAC_TEXT_BYTES];
        canvas.draw_text_right(mac_text(mac, &mut text), RIGHT as isize, ROW0);
    }
    if let Some(report) = http {
        let mut text = [0u8; HTTP_BYTES];
        canvas.draw_text_right(format_http(report, None, &mut text), HTTP_RIGHT, ROW0);
    }
    if link.shows_setup_box() {
        if let Some(mac) = mac {
            let mut name = [0u8; NAME_BYTES];
            let name = format_setup_name(Some(mac), &mut name);
            draw::labelled(canvas, b"AP", name, MARGIN, ROW1);
        }
    } else if let Some(ap) = shown_ap {
        draw::labelled(
            canvas,
            b"AP",
            format_network_name(ap, HEADER_NAME_W, &mut [0u8; NAME_BYTES]),
            MARGIN,
            ROW1,
        );
    }
    // `3 + 8`: `ST ` plus room for the widest language's word.
    let mut text = [0u8; 3 + 8];
    text[..3].copy_from_slice(b"ST ");
    let mut phase_buf = [0u8; 4];
    let word: &[u8] = if link.mode.is_setup() {
        t(Msg::Setup)
    } else {
        format_phase(draft.phase(link.phase), &mut phase_buf)
    };
    text[3..3 + word.len()].copy_from_slice(word);
    canvas.draw_text_right(&text[..3 + word.len()], PHASE_RIGHT, ROW1);
    if let Some(ap) = shown_ap
        && !link.shows_setup_box()
    {
        canvas.draw_text_right(format_bars(ap.bars(), &mut [0u8; 4]), RIGHT as isize, ROW1);
    }
    if draft.keyboard {
        if let Some(entry) = draft.entry {
            draw::labelled(
                canvas,
                b"PSK",
                format_psk(&entry, draft.revealed, &mut [0u8; PSK_MASK_GLYPHS]),
                MARGIN,
                ROW2,
            );
        }
        return;
    }
    let address = if link.mode.is_setup() {
        if link.shows_setup_box() {
            Some(Ipv4::from_octets(iot_core::provision::ADDRESS))
        } else {
            None
        }
    } else {
        link.address
    };
    if address.is_some() || !link.mode.is_setup() {
        draw::labelled(
            canvas,
            b"IP",
            format_address(address, &mut [0u8; 16]),
            MARGIN,
            ROW2,
        );
    }
    if let Some(ap) = shown_ap
        && !link.mode.is_setup()
    {
        let mut text = [0u8; MAC_TEXT_BYTES];
        canvas.draw_text_right(mac_text(ap.bssid, &mut text), RIGHT as isize, ROW2);
    }
}
