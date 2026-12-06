//! A tree: rows at one pitch, an indent per level, a chevron that says whether a branch is
//! open. Drawing and hit testing share the row pitch, so a finger lands on the row it sees.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{id, tap};

use super::paint;

pub const ROW_H: i16 = iot_core::ui::panel::TOUCH_MIN as i16;
pub const INDENT: i16 = 10;
pub const MARK: i16 = 12;
pub const PAD: i16 = 4;

/// The tree's slot in the laid-out declaration.
pub const TAG: u16 = Slot::TreeView as u16;

#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub depth: u8,
    pub label: &'a [u8],
    pub open: bool,
    pub leaf: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct TreeView<'a, const N: usize> {
    rows: [Row<'a>; N],
    count: usize,
    selected: Option<u8>,
    width: i16,
}

impl<'a, const N: usize> TreeView<'a, N> {
    pub const fn new(rows: [Row<'a>; N]) -> Self {
        Self {
            rows,
            count: N,
            selected: None,
            width: 0,
        }
    }

    /// Only the first `count` rows are visible; the page compacts a collapsed tree.
    pub const fn count(mut self, count: usize) -> Self {
        self.count = if count < N { count } else { N };
        self
    }

    pub const fn selected(mut self, row: Option<u8>) -> Self {
        self.selected = row;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl<const N: usize> Widget for TreeView<'static, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(height(self.count)).tag(TAG).interact(
            role::TREE,
            self.count as u16,
            0,
        );
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            self.draw(canvas, rect, theme);
        })
    }
}

pub const fn height(count: usize) -> i16 {
    ROW_H * count as i16
}

/// The row a tap asks for, when the frame's role carries the row count.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    tap(gesture, |x, y| {
        row_at(hit.rect, usize::from(hit.interaction.a), x, y)
    })
    .map(|value| GestureIntent::Tap {
        id: finger,
        tag: hit.tag,
        value: u16::from(value),
        rect: hit.rect,
    })
}

pub fn row_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if !rect.contains(x, y) {
        return None;
    }
    let row = (y - rect.y) / i32::from(ROW_H);
    (row < count as i32).then_some(row as u8)
}

impl<const N: usize> TreeView<'_, N> {
    pub fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        let pitch = i32::from(ROW_H);
        for (index, row) in self.rows[..self.count].iter().enumerate() {
            let top = rect.y + index as i32 * pitch;
            if top + pitch > rect.bottom() {
                break;
            }
            if self.selected == Some(index as u8) {
                canvas.set_color(Some(theme.selection));
                canvas.fill_rect(Rect::new(rect.x, top, rect.w, pitch));
            }
            let left = rect.x + i32::from(PAD) + i32::from(row.depth) * i32::from(INDENT);
            if !row.leaf {
                canvas.set_color(Some(theme.muted));
                let middle = top + pitch / 2;
                if row.open {
                    canvas.draw_line(
                        (left + 1) as isize,
                        (middle - 2) as isize,
                        (left + 4) as isize,
                        (middle + 1) as isize,
                    );
                    canvas.draw_line(
                        (left + 4) as isize,
                        (middle + 1) as isize,
                        (left + 7) as isize,
                        (middle - 2) as isize,
                    );
                } else {
                    canvas.draw_line(
                        (left + 2) as isize,
                        (middle - 3) as isize,
                        (left + 5) as isize,
                        middle as isize,
                    );
                    canvas.draw_line(
                        (left + 5) as isize,
                        middle as isize,
                        (left + 2) as isize,
                        (middle + 3) as isize,
                    );
                }
            }
            canvas.set_color(Some(if row.leaf {
                theme.foreground
            } else {
                theme.accent
            }));
            canvas.draw_text(
                row.label,
                (left + i32::from(MARK)).max(0) as usize,
                (top + (pitch - 12) / 2).max(0) as usize,
            );
        }
        canvas.set_color(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect::new(10, 20, 300, height(6) as i32);

    #[test]
    fn every_row_takes_its_own_pitch() {
        for row in 0..6u8 {
            let y = BOX.y + i32::from(row) * i32::from(ROW_H) + 2;
            assert_eq!(row_at(BOX, 6, BOX.x + 4, y), Some(row));
        }
        assert_eq!(row_at(BOX, 6, BOX.x + 4, BOX.bottom()), None);
        assert_eq!(row_at(BOX, 6, BOX.x - 1, BOX.y + 2), None);
    }

    #[test]
    fn six_rows_fit_the_page() {
        assert_eq!(height(6), 6 * iot_core::ui::panel::TOUCH_MIN as i16);
        assert!(height(6) <= 306);
    }

    #[test]
    fn count_limits_the_rows_the_tree_takes() {
        let rows = [Row {
            depth: 0,
            label: b"A",
            open: true,
            leaf: false,
        }; 6];
        let mut ui = crate::shared::surface::headless();
        ui.add(TreeView::new(rows).count(2));
        crate::shared::surface::finish(&mut ui);
        let rect = ui.geometry().rect(TAG).expect("a tree");
        assert_eq!(rect.h, 2 * i32::from(ROW_H));
        let last = rect.y + 2 * i32::from(ROW_H) + 2;
        assert_eq!(row_at(rect, 2, rect.x + 4, last), None);
    }
}
