//! The pinyin strip: the composed letters and one free-scrolling rail of characters. The page
//! owns the offset and the snap; this widget paints the window and turns a tap into its cell.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::{LINE, TOUCH_MIN};
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::ime::{COMPOSE, Candidates, WINDOW};
use crate::shared::intent::{GestureIntent, Key};
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{at_ms, tap as read_tap};
use crate::shared::ui::layout::page::CONTENT_W;
use crate::shared::ui::widgets::keyboard;

use super::paint;

/// One candidate's touch target and the strip's height.
pub const CELL: i16 = TOUCH_MIN as i16;
/// The composed letters' own cell, fixed while the candidates scroll under the finger.
pub const COMPOSE_W: i16 = 52;
/// The strip's content width when a page names none: the page column, less its gutter.
pub const WIDTH: i16 = CONTENT_W;
/// What is left for candidates: five full cells and the next one's edge.
pub const VIEWPORT: i16 = WIDTH - COMPOSE_W;

const _: () = assert!(VIEWPORT == 254);
const _: () = assert!(VIEWPORT / CELL == 5);
const _: () = assert!(VIEWPORT % CELL > 0);
const _: () = assert!((WINDOW as i16) >= VIEWPORT / CELL + 2);

/// The strip's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Candidate as u16;

#[derive(Clone, Copy, Debug)]
pub struct CandidateStrip {
    compose: [u8; COMPOSE],
    compose_len: u8,
    found: Candidates,
    offset: i16,
    width: i16,
}

impl CandidateStrip {
    pub fn new(compose: &[u8], found: Candidates, offset: i16, width: i16) -> Self {
        let mut buf = [0u8; COMPOSE];
        let len = compose.len().min(COMPOSE);
        buf[..len].copy_from_slice(&compose[..len]);
        Self {
            compose: buf,
            compose_len: len as u8,
            found,
            offset,
            width,
        }
    }

    fn compose(&self) -> &[u8] {
        &self.compose[..usize::from(self.compose_len)]
    }

    /// The cells this window really holds: the rail's total past `start`, capped by the buffer.
    fn cells(&self) -> usize {
        usize::from(self.found.count.saturating_sub(self.found.start)).min(WINDOW)
    }
}

impl Widget for CandidateStrip {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let style = Style::new()
            .tag(TAG)
            .height(CELL)
            .width(width)
            .interact(role::CANDIDATE, self.found.start, self.found.count)
            .slide();
        paint(ui, style, move |canvas, rect, theme| {
            self.draw(canvas, rect, theme)
        })
    }
}

impl CandidateStrip {
    fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        canvas.push_clip(rect);
        canvas.set_color(Some(theme.ground));
        canvas.fill_rect(rect);
        let top = (rect.h - LINE as i32).max(0) / 2;
        let compose = self.compose();
        let compose_w = canvas.measure(compose) as i32;
        canvas.set_color(Some(theme.accent));
        canvas.draw_text(
            compose,
            (rect.x + (i32::from(COMPOSE_W) - compose_w).max(0) / 2) as usize,
            (rect.y + top) as usize,
        );
        canvas.set_color(Some(theme.muted));
        canvas.draw_line(
            (rect.x + i32::from(COMPOSE_W)) as isize,
            (rect.y + 6) as isize,
            (rect.x + i32::from(COMPOSE_W)) as isize,
            (rect.bottom() - 6) as isize,
        );
        let left = rect.x + i32::from(COMPOSE_W);
        let viewport = (rect.w - i32::from(COMPOSE_W)).max(0);
        canvas.push_clip(Rect::new(left, rect.y, viewport, rect.h));
        for (index, code) in self.found.chars.iter().take(self.cells()).enumerate() {
            let Some(ch) = char::from_u32(*code) else {
                continue;
            };
            let mut buf = [0u8; 4];
            let run = ch.encode_utf8(&mut buf).as_bytes();
            let cell_x = left + index as i32 * i32::from(CELL) - i32::from(self.offset);
            if cell_x + i32::from(CELL) <= left || cell_x >= rect.right() {
                continue;
            }
            let width = canvas.measure(run) as i32;
            canvas.set_color(Some(theme.foreground));
            canvas.draw_text(
                run,
                (cell_x + (i32::from(CELL) - width) / 2) as usize,
                (rect.y + top) as usize,
            );
        }
        canvas.pop_clip();
        canvas.set_color(Some(theme.muted));
        canvas.draw_line(
            rect.x as isize,
            rect.bottom() as isize - 1,
            rect.right() as isize,
            rect.bottom() as isize - 1,
        );
        canvas.pop_clip();
        canvas.set_color(None);
    }
}

/// The absolute candidate a tap picks. The strip has already snapped its offset to a cell
/// boundary at rest, so the declaration's first visible cell plus the tap's cell is exact.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let first = i32::from(hit.interaction.a);
    let count = i32::from(hit.interaction.b);
    read_tap(gesture, |x, y| {
        if !hit.rect.contains(x, y) {
            return None;
        }
        let local = x - hit.rect.x - i32::from(COMPOSE_W);
        if local < 0 {
            return None;
        }
        let index = first + local / i32::from(CELL);
        (index >= 0 && index < count).then_some(u16::try_from(index).ok()?)
    })
    .map(|index| GestureIntent::Key {
        tag: keyboard::TAG,
        key: Key::Candidate(index),
        at_ms: at_ms(gesture),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::{Rect, Style};

    #[test]
    fn a_point_reads_the_cell_it_covers() {
        let rect = Rect::new(10, 20, i32::from(WIDTH), i32::from(CELL));
        let cell_x = |index: i32| rect.x + i32::from(COMPOSE_W) + i32::from(CELL) * index;
        assert_eq!(cell(rect, 0, 40, cell_x(0) + 10, 30), Some(0));
        assert_eq!(cell(rect, 0, 40, cell_x(1) + 10, 30), Some(1));
        assert_eq!(cell(rect, 0, 40, cell_x(40), 30), None);
        assert_eq!(cell(rect, 40, 60, cell_x(0) + 10, 30), Some(40));
        assert_eq!(cell(rect, 40, 60, cell_x(19) + 10, 30), Some(59));
        assert_eq!(cell(rect, 40, 60, cell_x(20) + 10, 30), None);
        assert_eq!(cell(rect, 0, 40, rect.x + 10, 30), None);
    }

    fn cell(rect: Rect, first: u16, count: u16, x: i32, _y: i32) -> Option<u16> {
        let local = x - rect.x - i32::from(COMPOSE_W);
        if local < 0 {
            return None;
        }
        let index = i32::from(first) + local / i32::from(CELL);
        (index >= 0 && index < i32::from(count)).then_some(index as u16)
    }

    #[test]
    fn the_strip_uses_the_shared_candidate_tag() {
        assert_eq!(TAG, Slot::Candidate as u16);
        let _ = Style::new().tag(TAG);
    }

    #[test]
    fn an_empty_slot_is_not_painted_as_a_candidate() {
        let strip = |count, start| {
            let mut chars = [0u32; WINDOW];
            for (slot, ch) in chars.iter_mut().zip("abcdefgh".chars()) {
                *slot = ch as u32;
            }
            CandidateStrip::new(
                b"a",
                Candidates {
                    count,
                    start,
                    chars,
                },
                0,
                WIDTH,
            )
        };
        assert_eq!(strip(4, 0).cells(), 4, "short syllable");
        assert_eq!(strip(8, 0).cells(), WINDOW, "a full window");
        assert_eq!(strip(40, 38).cells(), 2, "the rail's tail");
        assert_eq!(strip(4, 6).cells(), 0, "past the rail");
    }
}
