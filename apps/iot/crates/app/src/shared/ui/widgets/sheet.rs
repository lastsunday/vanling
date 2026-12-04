//! A panel that rises from the bottom edge, or slides in from the left.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::{LINE, PANEL_COLUMNS, TOUCH_MIN};
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::theme::{CORNER, Theme};
use crate::shared::ui::interaction::input::{id, tap as read_tap};

use super::{layer, paint};

/// The layer's z order: over the menu, under the dialog.
pub const Z: u8 = 20;

const WIDTH: i32 = PANEL_COLUMNS as i32 * 11 / 16;

const _: () = assert!(WIDTH == 220);
const TITLE_H: i32 = LINE as i32 + 8;
pub const ROW_H: i32 = TOUCH_MIN as i32;
const PAD: i32 = 4;
const ROWS: usize = 2;

/// A picked row, as the intent's `tag`; the row travels in `value`.
pub const ROW: u16 = 130;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    #[default]
    Bottom,
    Left,
}

#[derive(Clone, Copy, Debug)]
pub struct Sheet<'a> {
    title: &'a [u8],
    rows: [&'a [u8]; ROWS],
    selected: u8,
    open: bool,
    edge: Edge,
    tag: u16,
    dismiss: u16,
}

impl<'a> Sheet<'a> {
    pub const fn new(title: &'a [u8], rows: [&'a [u8]; ROWS], selected: u8) -> Self {
        Self {
            title,
            rows,
            selected,
            open: false,
            edge: Edge::Bottom,
            tag: 0,
            dismiss: 0,
        }
    }

    pub const fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub const fn edge(mut self, edge: Edge) -> Self {
        self.edge = edge;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn dismiss(mut self, tag: u16) -> Self {
        self.dismiss = tag;
        self
    }
}

impl Widget for Sheet<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let edge = u16::from(self.edge == Edge::Left);
        let style = layer(self.open, Z, self.tag, role::SHEET, self.dismiss, edge);
        paint(ui, style, move |canvas, rect, theme| {
            if self.open {
                self.draw(canvas, rect, self.edge, theme);
            }
        })
    }
}

/// The row a tap asks for, or the dismiss tag when it lands outside the card.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let edge = if hit.interaction.b == 1 {
        Edge::Left
    } else {
        Edge::Bottom
    };
    let finger = id(gesture);
    read_tap(gesture, |x, y| {
        let card = card(hit.rect, edge);
        Some(tap(card, x, y).unwrap_or((hit.interaction.a, 0)))
    })
    .map(|(tag, value)| GestureIntent::Tap {
        id: finger,
        tag,
        value,
        rect: hit.rect,
    })
}

/// The drawer's rectangle inside `rect`, hugging its edge.
pub fn card(rect: Rect, edge: Edge) -> Rect {
    match edge {
        Edge::Bottom => {
            let h = (TITLE_H + ROW_H * ROWS as i32 + 2 * PAD).min(rect.h);
            Rect::new(rect.x, rect.bottom() - h, rect.w, h)
        }
        Edge::Left => {
            let w = WIDTH.min(rect.w);
            Rect::new(rect.x, rect.y, w, rect.h)
        }
    }
}

/// The row a point picks, or `None` on the title, the frame or the padding.
pub fn row_at(card: Rect, x: i32, y: i32) -> Option<u8> {
    let inner = Rect::new(
        card.x + PAD,
        card.y + PAD + TITLE_H,
        card.w - 2 * PAD,
        ROW_H * ROWS as i32,
    );
    if !inner.contains(x, y) {
        return None;
    }
    u8::try_from((y - inner.y) / ROW_H)
        .ok()
        .filter(|row| usize::from(*row) < ROWS)
}

/// The row a tap asks for, as the intent's `(tag, value)`.
pub fn tap(card: Rect, x: i32, y: i32) -> Option<(u16, u16)> {
    row_at(card, x, y).map(|row| (ROW, u16::from(row)))
}

impl Sheet<'_> {
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, edge: Edge, theme: &Theme) {
        canvas.set_color(Some(theme.ground));
        canvas.fill_rect(rect);
        let card = card(rect, edge);
        canvas.set_color(Some(theme.surface));
        canvas.fill_round_rect(card, CORNER);
        canvas.set_color(Some(theme.muted));
        canvas.stroke_round_rect(card, CORNER);
        if edge == Edge::Bottom {
            canvas.fill_rect(Rect::new(card.x + (card.w - 28) / 2, card.y + PAD, 28, 3));
        }
        canvas.push_clip(card);
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(
            self.title,
            (card.x + PAD).max(0) as usize,
            (card.y + PAD + (TITLE_H - LINE as i32) / 2).max(0) as usize,
        );
        for (index, row) in self.rows.iter().enumerate() {
            let row_rect = Rect::new(
                card.x + PAD,
                card.y + PAD + TITLE_H + index as i32 * ROW_H,
                card.w - 2 * PAD,
                ROW_H,
            );
            if index == usize::from(self.selected) {
                canvas.set_color(Some(theme.selection));
                canvas.fill_rect(row_rect);
            }
            canvas.set_color(Some(theme.foreground));
            canvas.push_clip(row_rect);
            canvas.draw_text(
                row,
                (row_rect.x + PAD).max(0) as usize,
                (row_rect.y + (ROW_H - LINE as i32) / 2).max(0) as usize,
            );
            canvas.pop_clip();
        }
        canvas.pop_clip();
        canvas.set_color(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: Rect = Rect::new(0, 0, 320, 228);

    #[test]
    fn the_bottom_sheet_hugs_the_edge_and_every_row_reads_back() {
        let card = card(PANEL, Edge::Bottom);
        assert_eq!(card.bottom(), PANEL.bottom());
        for row in 0..ROWS as u8 {
            let y = card.y + PAD + TITLE_H + i32::from(row) * ROW_H + ROW_H / 2;
            assert_eq!(row_at(card, card.x + card.w / 2, y), Some(row));
        }
        assert_eq!(
            row_at(card, card.x + 1, card.y + 1),
            None,
            "the title is not a row"
        );
    }

    #[test]
    fn the_left_sheet_hugs_the_left_edge() {
        let card = card(PANEL, Edge::Left);
        assert_eq!((card.x, card.y, card.h), (PANEL.x, PANEL.y, PANEL.h));
    }
}
