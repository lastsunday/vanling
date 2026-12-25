//! The Content band: the scan list, or the key grid while the page is typing.

use crate::services::network::shape;
use crate::services::network::shape::{LIST_ROWS, Shape};
use crate::services::network::view::text::{
    HIDE_LABEL, NAME_BYTES, NETWORK_NAME_W, format_bars, format_network_name, key_label,
};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{Key, MAX_CANDIDATES};
use crate::shared::model::{Entry, NetworkView};
use crate::shared::ui::draw;
use iot_core::drivers::network::{ApList, LinkStatus};
use iot_core::geometry::ControlRect;
use iot_core::provision::{MAC_TEXT_BYTES, mac_text};
use iot_core::ui::Canvas;
use iot_core::ui::Rect;
use iot_core::ui::panel::{GLYPH, LINE, MARGIN, ROW_PITCH};

const OPEN_MARKER: &[u8] = b"OPEN";
const SAVED_MARKER: &[u8] = b"*";

fn right_edge(shape: Shape) -> isize {
    shape.width().saturating_sub(MARGIN) as isize
}

fn open_marker_right(shape: Shape) -> isize {
    right_edge(shape) - 5 * GLYPH as isize
}

fn saved_marker_right(shape: Shape) -> isize {
    open_marker_right(shape) - 5 * GLYPH as isize
}

fn name_width(shape: Shape) -> usize {
    NETWORK_NAME_W.min(shape.width().saturating_sub(MARGIN + 12 * GLYPH))
}

/// The gap between a key's face and the row of characters under it.
const KEY_LINE_GAP: usize = 4;

/// Which run of a key's face the panel marks: none, the face itself, or one candidate in the
/// row under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Face,
    Candidate(usize),
}

pub(crate) fn draw(
    canvas: &mut Canvas<'_>,
    lang: Lang,
    draft: NetworkView,
    link: LinkStatus,
    aps: Option<ApList>,
) {
    if draft.keyboard {
        if let Some(entry) = draft.entry {
            draw_keyboard(canvas, entry, draft.revealed);
        }
        return;
    }
    draw_list(canvas, lang, draft, link, aps);
}

fn draw_list(
    canvas: &mut Canvas<'_>,
    lang: Lang,
    draft: NetworkView,
    link: LinkStatus,
    aps: Option<ApList>,
) {
    let shape = Shape::from_canvas(canvas);
    let right = right_edge(shape);
    let t = move |msg: Msg| msg.bytes(lang);
    match aps {
        None => draw_band(canvas, shape, t(Msg::NotScanned)),
        Some(list) if list.is_empty() => draw_band(canvas, shape, t(Msg::NoNetworks)),
        Some(list) => {
            for band in 0..LIST_ROWS {
                let index = usize::from(draft.list_top) + band;
                let Some(ap) = list.get(index) else {
                    break;
                };
                let marked = draft
                    .confirm
                    .and_then(|confirm| confirm.network(link))
                    .or(draft.selected);
                if marked.is_some_and(|marked| marked.is_same_network(&ap)) {
                    draw_band_fill(canvas, shape, band);
                }
                let top = shape.band_lines_top(band);
                canvas.draw_text(
                    format_network_name(ap, name_width(shape), &mut [0u8; NAME_BYTES]),
                    MARGIN,
                    top,
                );
                if ap.ssid.as_display_text().is_some() {
                    canvas.draw_text(
                        mac_text(ap.bssid, &mut [0u8; MAC_TEXT_BYTES]),
                        MARGIN,
                        top + ROW_PITCH,
                    );
                }
                if !ap.secured {
                    canvas.draw_text_right(OPEN_MARKER, open_marker_right(shape), top);
                }
                if list.is_saved(index) {
                    canvas.draw_text_right(SAVED_MARKER, saved_marker_right(shape), top);
                }
                canvas.draw_text_right(format_bars(ap.bars(), &mut [0u8; 4]), right, top);
            }
        }
    }
}

fn draw_band_fill(canvas: &mut Canvas<'_>, shape: Shape, band: usize) {
    canvas.fill_rect(Rect::new(
        0,
        (shape::LIST_TOP + band * shape.list_row_h()) as i32,
        shape.width() as i32,
        shape.list_row_h() as i32,
    ));
}

fn draw_band(canvas: &mut Canvas<'_>, shape: Shape, text: &[u8]) {
    canvas.draw_text(text, MARGIN, band_top(shape, 0));
}

fn draw_keyboard(canvas: &mut Canvas<'_>, entry: Entry, revealed: bool) {
    let shape = Shape::from_canvas(canvas);
    let layer = entry.layer();
    let shift = entry.shift();
    let cycling = entry.cycling();
    let mut candidates = [0u8; MAX_CANDIDATES];
    for cell in 0..shape::KEYS {
        let (Some(rect), Some(key)) = (shape.key_box(cell), shape::key_of(layer, cell)) else {
            continue;
        };
        let Key::Char(face) = key else {
            // The two controls whose state the page has to show say it on themselves: the shift
            // because a latch shown only in the letters is a capital the user has to guess at,
            // and the reveal because a key that both shows and hides must say which it would do.
            let mark = if key == Key::Shift && shift {
                Mark::Face
            } else {
                Mark::None
            };
            let label = if key == Key::Reveal && revealed {
                HIDE_LABEL
            } else {
                key_label(key, layer)
            };
            draw_key(canvas, rect, label, mark, b"");
            continue;
        };
        let run = &mut candidates[..layer.candidates_of(face).len()];
        for (glyph, candidate) in run.iter_mut().zip(layer.candidates_of(face)) {
            *glyph = if shift {
                candidate.to_ascii_uppercase()
            } else {
                *candidate
            };
        }
        let mark = match cycling {
            Some(cycling) if cycling.face == face && run.len() > 1 => {
                Mark::Candidate(usize::from(cycling.index))
            }
            _ => Mark::None,
        };
        draw_key(canvas, rect, &[face], mark, run);
    }
}

fn draw_key(canvas: &mut Canvas<'_>, rect: ControlRect, face: &[u8], mark: Mark, run: &[u8]) {
    let run = if run == face { b"".as_slice() } else { run };
    draw::frame(canvas, rect);

    let lines = usize::from(!run.is_empty());
    let block = (lines + 1) * LINE + lines * KEY_LINE_GAP;
    let face_top = rect.y + rect.h.saturating_sub(block) / 2;
    let face_left = draw::text_left(canvas, rect, face);
    if mark == Mark::Face {
        draw::marked(canvas, face, face_left, face_top);
    } else {
        canvas.draw_text(face, face_left, face_top);
    }
    if run.is_empty() {
        return;
    }
    let run_top = face_top + LINE + KEY_LINE_GAP;
    let run_left = draw::text_left(canvas, rect, run);
    canvas.draw_text(run, run_left, run_top);
    if let Mark::Candidate(index) = mark {
        let at = run_left + index * GLYPH;
        draw::marked(canvas, &run[index..=index], at, run_top);
    }
}

/// The first of a band's two lines: where the text block starts, centred in the band.
fn band_top(shape: Shape, band: usize) -> usize {
    let row_h = shape.list_row_h();
    shape::LIST_TOP + band * row_h + row_h.saturating_sub(LINE) / 2
}
