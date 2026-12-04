//! A header plus fixed cells, drawn on one canvas: columns share the width equally.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::LINE;
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{id, tap};

use super::paint;

/// One text line plus the rule's breathing room.
pub const HEADER_H: i16 = LINE as i16 + 4;
/// A data row: two lines tall, dense enough that four of them leave the page room.
pub const ROW_H: i16 = LINE as i16 * 2 + 4;

/// The table's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Table as u16;

/// The row a tap asks for, when the frame's role carries the row count.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    tap(gesture, |x, y| {
        let row = row_at(hit.rect, x, y)?;
        (usize::from(row) < usize::from(hit.interaction.a)).then_some(row)
    })
    .map(|value| GestureIntent::Tap {
        id: finger,
        tag: hit.tag,
        value: u16::from(value),
        rect: hit.rect,
    })
}

/// The data row a point picks, below the header.
pub fn row_at(rect: Rect, x: i32, y: i32) -> Option<u8> {
    if !rect.contains(x, y) || y < rect.y + i32::from(HEADER_H) {
        return None;
    }
    u8::try_from((y - rect.y - i32::from(HEADER_H)) / i32::from(ROW_H)).ok()
}

/// The height four rows and their header take.
pub const HEIGHT: i16 = HEADER_H + 4 * ROW_H;

#[derive(Clone, Copy, Debug)]
pub struct Table<'a> {
    pub headers: [&'a [u8]; 3],
    pub rows: [[&'a [u8]; 3]; 4],
    selected: Option<u8>,
    width: i16,
}

impl<'a> Table<'a> {
    pub const fn new(headers: [&'a [u8]; 3], rows: [[&'a [u8]; 3]; 4]) -> Self {
        Self {
            headers,
            rows,
            selected: None,
            width: 0,
        }
    }

    /// The row drawn on the selection colour.
    pub const fn selected(mut self, row: Option<u8>) -> Self {
        self.selected = row;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl Widget for Table<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new()
            .height(HEIGHT)
            .tag(TAG)
            .interact(role::TABLE, 4, 0);
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            if let Some(row) = self.selected {
                let top = rect.y + i32::from(HEADER_H) + i32::from(row) * i32::from(ROW_H);
                canvas.set_color(Some(theme.selection));
                canvas.fill_rect(Rect::new(rect.x, top, rect.w, i32::from(ROW_H)));
            }
            self.draw(canvas, rect, theme);
        })
    }
}

impl Table<'_> {
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        let column = rect.w / 3;
        let muted = theme.muted;
        let fg = theme.foreground;
        canvas.set_color(Some(muted));
        canvas.draw_line(
            rect.x as isize,
            (rect.y + i32::from(HEADER_H)) as isize,
            rect.right() as isize,
            (rect.y + i32::from(HEADER_H)) as isize,
        );
        for (index, header) in self.headers.iter().enumerate() {
            let left = rect.x + i32::try_from(index).unwrap_or(0) * column + 2;
            canvas.draw_text(header, left.max(0) as usize, rect.y.max(0) as usize);
        }
        for (row, cells) in self.rows.iter().enumerate() {
            let top =
                rect.y + i32::from(HEADER_H) + i32::try_from(row).unwrap_or(0) * i32::from(ROW_H);
            let text_top = top + (i32::from(ROW_H) - LINE as i32) / 2;
            canvas.set_color(Some(if row % 2 == 0 { fg } else { muted }));
            for (index, cell) in cells.iter().enumerate() {
                let left = rect.x + i32::try_from(index).unwrap_or(0) * column + 2;
                canvas.draw_text(cell, left.max(0) as usize, text_top.max(0) as usize);
            }
        }
        canvas.set_color(None);
    }
}
