//! Pixels shared by self-painted leaves: framed boxes and centred text.

use iot_core::geometry::ControlRect;
use iot_core::ui::Canvas;
use iot_core::ui::panel::{GLYPH, LINE};

/// One pixel of colour around `rect`'s own edge, inside it.
pub fn frame(canvas: &mut Canvas<'_>, rect: ControlRect) {
    let (x, y) = (rect.x as isize, rect.y as isize);
    let (right, bottom) = (x + rect.w as isize - 1, y + rect.h as isize - 1);
    canvas.draw_line(x, y, right, y);
    canvas.draw_line(x, bottom, right, bottom);
    canvas.draw_line(x, y, x, bottom);
    canvas.draw_line(right, y, right, bottom);
}

/// A framed button: the outline, and `label` centred in the box it makes.
pub fn cell(canvas: &mut Canvas<'_>, rect: ControlRect, label: &[u8]) {
    frame(canvas, rect);
    canvas.draw_text(
        label,
        text_left(canvas, rect, label),
        rect.y + rect.h.saturating_sub(LINE) / 2,
    );
}

/// Columns a run occupies: the face's own advance, with no gap after the last glyph.
pub fn text_width(canvas: &Canvas<'_>, text: &[u8]) -> usize {
    canvas.measure(text)
}

/// The left edge that centres `text` inside `rect`.
pub fn text_left(canvas: &Canvas<'_>, rect: ControlRect, text: &[u8]) -> usize {
    rect.x + rect.w.saturating_sub(text_width(canvas, text)) / 2
}

/// Draws `text` over a filled block: the run the finger is on.
pub fn marked(canvas: &mut Canvas<'_>, text: &[u8], left: usize, top: usize) {
    let (right, bottom) = (left + text_width(canvas, text), top + LINE);
    for y in top.saturating_sub(1)..=bottom {
        for x in left.saturating_sub(1)..=right {
            canvas.plot_pixel(x as isize, y as isize);
        }
    }
    canvas.draw_text(text, left, top);
}

/// A label and its reading on one canvas row.
pub fn labelled(canvas: &mut Canvas<'_>, label: &[u8], value: &[u8], left: usize, top: usize) {
    canvas.draw_text(label, left, top);
    canvas.draw_text(value, left + (label.len() + 1) * GLYPH, top);
}
