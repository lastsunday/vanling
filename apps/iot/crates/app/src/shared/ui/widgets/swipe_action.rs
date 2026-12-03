//! One row that slides left to uncover its action; the page owns how far it slid.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Canvas, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::controller::{Controller, EventResult};
use crate::shared::ui::theme::Theme;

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
                title: self.title,
                detail: self.detail,
                mark: self.mark,
                selected: self.selected,
            }
            .draw(canvas, rect, self.reveal, self.action, theme);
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
    pub title: &'a [u8],
    pub detail: &'a [u8],
    pub mark: char,
    pub selected: bool,
}

impl SwipeAction<'_> {
    pub fn draw(
        self,
        canvas: &mut Canvas<'_>,
        rect: Rect,
        reveal: i16,
        action: &[u8],
        theme: &Theme,
    ) {
        let reveal = reveal.clamp(0, REVEAL_MAX).min(rect.w.max(0) as i16);
        let shift = i32::from(reveal);
        if reveal > 0 {
            let band = Rect::new(rect.right() - shift, rect.y, shift, rect.h);
            canvas.set_color(Some(theme.danger));
            canvas.fill_rect(band);
            canvas.set_color(Some(theme.on_accent));
            let width = canvas.measure(action) as i32;
            canvas.draw_text(
                action,
                (band.x + (band.w - width) / 2).max(0) as usize,
                (band.y + (band.h - 12) / 2).max(0) as usize,
            );
        }
        canvas.push_clip(Rect::new(rect.x, rect.y, rect.w - shift, rect.h));
        if self.selected {
            canvas.set_color(Some(theme.selection));
            canvas.fill_rect(rect);
        }
        let left = rect.x - shift + 6;
        canvas.set_color(Some(theme.accent));
        canvas.draw_char(self.mark, left as isize, (rect.y + 10).max(0) as usize);
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(
            self.title,
            (left + 12).max(0) as usize,
            rect.y.max(0) as usize,
        );
        canvas.set_color(Some(theme.muted));
        canvas.draw_text(
            self.detail,
            (left + 12).max(0) as usize,
            (rect.y + 14).max(0) as usize,
        );
        canvas.draw_line(
            rect.x as isize,
            rect.bottom() as isize,
            rect.right() as isize,
            rect.bottom() as isize,
        );
        canvas.pop_clip();
        canvas.set_color(None);
    }
}
