//! One row that slides left to uncover its action; the page owns how far it slid.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Canvas, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::slot::Slot;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::controller::{Controller, EventResult};

use super::ListTile;
use super::paint;

/// How wide the action band can be uncovered, in px.
pub const REVEAL_MAX: i16 = 72;

/// The page's declarable row: the renderer above plus its travel and action word.
#[derive(Clone, Copy, Debug)]
pub struct SwipeRow<'a> {
    title: &'a [u8],
    detail: &'a [u8],
    mark: char,
    selected: bool,
    reveal: i16,
    action: &'a [u8],
    width: i16,
    tag: u16,
}

impl<'a> SwipeRow<'a> {
    pub const fn new(title: &'a [u8], detail: &'a [u8], mark: char) -> Self {
        Self {
            title,
            detail,
            mark,
            selected: false,
            reveal: 0,
            action: b"",
            width: 0,
            tag: 0,
        }
    }

    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub const fn reveal(mut self, reveal: i16) -> Self {
        self.reveal = reveal;
        self
    }

    pub const fn action(mut self, action: &'a [u8]) -> Self {
        self.action = action;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for SwipeRow<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(TOUCH_MIN as i16).tag(self.tag).slide();
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            SwipeAction {
                tile: ListTile::new(self.title)
                    .subtitle(self.detail)
                    .leading(Slot::Glyph(self.mark))
                    .state(if self.selected {
                        State::SELECTED
                    } else {
                        State::NONE
                    })
                    .height(TOUCH_MIN as i16),
                action: self.action,
            }
            .draw(canvas, rect, self.reveal, theme);
        })
    }
}

/// How far a row has slid left to uncover its action, and which row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reveal {
    tag: u16,
    row: Option<u16>,
    offset: i16,
}

impl Reveal {
    pub const fn new(tag: u16) -> Self {
        Self {
            tag,
            row: None,
            offset: 0,
        }
    }

    pub const fn offset(&self) -> i16 {
        self.offset
    }

    /// The row on show and how far it has slid, if any.
    pub const fn shown(&self) -> Option<(u16, i16)> {
        match self.row {
            Some(row) => Some((row, self.offset)),
            None => None,
        }
    }

    /// The offset a press on `row` starts from: a row already open keeps its travel.
    pub fn base(&self, row: Option<u16>) -> i16 {
        if self.row == row { self.offset } else { 0 }
    }

    /// Follow the finger: `offset` is how far the row is uncovered, clamped to the band.
    pub fn drag(&mut self, row: Option<u16>, offset: i16) {
        self.row = row.filter(|_| offset > 0);
        self.offset = offset.clamp(0, REVEAL_MAX);
    }

    /// A lift keeps the row open only past half the band.
    pub fn settle(&mut self) {
        if self.offset < REVEAL_MAX / 2 {
            self.close();
        }
    }

    /// A tap on the row's own action band: open it fully, or put it back.
    pub fn toggle(&mut self) {
        self.offset = if self.offset == 0 { REVEAL_MAX } else { 0 };
        if self.offset == 0 {
            self.row = None;
        }
    }

    pub fn close(&mut self) {
        self.row = None;
        self.offset = 0;
    }
}

impl Controller for Reveal {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        match *intent {
            GestureIntent::Slide { tag, dx, .. } if tag == self.tag => {
                self.drag(None, -dx);
                EventResult::Handled
            }
            GestureIntent::SlideEnd { tag, dx, .. } if tag == self.tag => {
                let offset = if dx <= -REVEAL_MAX / 2 { REVEAL_MAX } else { 0 };
                self.drag(None, offset);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn reset(&mut self) {
        self.close();
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SwipeAction<'a> {
    pub tile: ListTile<'a>,
    pub action: &'a [u8],
}

impl SwipeAction<'_> {
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, reveal: i16, theme: &Theme) {
        let reveal = reveal.clamp(0, REVEAL_MAX).min(rect.w.max(0) as i16);
        let shift = i32::from(reveal);
        if reveal > 0 {
            let band = Rect::new(rect.right() - shift, rect.y, shift, rect.h);
            canvas.set_color(Some(theme.danger));
            canvas.fill_rect(band);
            canvas.set_color(Some(theme.on_accent));
            let width = canvas.measure(self.action) as i32;
            canvas.draw_text(
                self.action,
                (band.x + (band.w - width) / 2).max(0) as usize,
                (band.y + (band.h - 12) / 2).max(0) as usize,
            );
        }
        canvas.push_clip(Rect::new(rect.x, rect.y, rect.w - shift, rect.h));
        // The row slides left by the same amount its box shrinks: the clip trims what left
        // the box, so the tile keeps its full width and never leaves a strip unpainted.
        self.tile.draw(
            canvas,
            Rect::new(rect.x - shift, rect.y, rect.w, rect.h),
            theme,
        );
        canvas.set_color(Some(theme.muted));
        canvas.draw_line(
            rect.x as isize,
            rect.bottom() as isize,
            rect.right() as isize,
            rect.bottom() as isize,
        );
        canvas.set_color(None);
        canvas.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    const W: usize = 200;
    const H: usize = TOUCH_MIN as usize;

    fn render(reveal: i16, selected: bool) -> Vec<u8> {
        let mut frame = [0u8; W * H * 2];
        let mut canvas = Canvas::new(&mut frame, W, H, None);
        SwipeAction {
            tile: ListTile::new(b"ROW")
                .subtitle(b"DETAIL")
                .leading(Slot::Glyph('#'))
                .state(if selected {
                    State::SELECTED
                } else {
                    State::NONE
                })
                .height(TOUCH_MIN as i16),
            action: b"DELETE",
        }
        .draw(
            &mut canvas,
            Rect::new(0, 0, W as i32, H as i32),
            reveal,
            &Theme::PANEL,
        );
        canvas.frame().to_vec()
    }

    fn pixel(frame: &[u8], x: i32, y: i32) -> u16 {
        let at = (y as usize * W + x as usize) * 2;
        u16::from_be_bytes([frame[at], frame[at + 1]])
    }

    /// The selected row's wash has to reach the action band: a strip narrower than the row
    /// leaves the ground bare and reads as a black block on the panel.
    #[test]
    fn a_revealed_row_paints_the_strip_before_its_action() {
        let frame = render(REVEAL_MAX, true);
        let band = W as i32 - i32::from(REVEAL_MAX);
        for x in 0..band {
            assert_ne!(pixel(&frame, x, H as i32 - 2), 0, "unpainted strip at {x}");
        }
    }

    /// The content moves with the finger instead of stopping at the box's left edge.
    #[test]
    fn a_revealed_row_slides_its_text_out_of_the_box() {
        let frame = render(REVEAL_MAX, false);
        for x in 0..W - REVEAL_MAX as usize {
            for y in 0..H - 1 {
                assert_eq!(
                    pixel(&frame, x as i32, y as i32),
                    0,
                    "a glyph stayed at ({x}, {y})"
                );
            }
        }
    }
}
