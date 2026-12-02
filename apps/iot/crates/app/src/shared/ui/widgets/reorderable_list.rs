//! A list whose rows move: a 44 px handle at the right edge owns the drag, the lifted row is
//! drawn raised, and a rule marks where it will land.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Canvas, Rect};

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Slot;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;

pub const ROW_H: i16 = 32;
pub const HANDLE: i16 = 44;
pub const GLYPH: i16 = 12;
pub const PAD: i16 = 6;

/// The list's slot in the laid-out declaration.
pub const TAG: u16 = Slot::ReorderableList as u16;

#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub label: &'a [u8],
    pub detail: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct ReorderableList<'a> {
    pub rows: &'a [Row<'a>],
    pub lifted: Option<u8>,
    pub target: Option<u8>,
}

pub const fn height(count: usize) -> i16 {
    ROW_H * count as i16
}

/// The rows' order and the finger that is moving one of them, measured against the list's box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReorderState<const N: usize> {
    order: [u8; N],
    lifted: Option<u8>,
    target: Option<u8>,
    id: Option<u8>,
    area: Option<Rect>,
}

impl<const N: usize> Default for ReorderState<N> {
    fn default() -> Self {
        let mut order = [0; N];
        for (index, slot) in order.iter_mut().enumerate() {
            *slot = index as u8;
        }
        Self {
            order,
            lifted: None,
            target: None,
            id: None,
            area: None,
        }
    }
}

impl<const N: usize> ReorderState<N> {
    pub const fn order(&self) -> [u8; N] {
        self.order
    }

    pub const fn lifted(&self) -> Option<u8> {
        self.lifted
    }

    pub const fn target(&self) -> Option<u8> {
        self.target
    }

    pub fn holding(&self, id: u8) -> bool {
        self.id == Some(id)
    }

    pub fn measure(&mut self, rect: Rect) {
        self.area = Some(rect);
    }

    /// The finger took `row` by its handle.
    pub fn press(&mut self, id: u8, row: u8) {
        self.id = Some(id);
        self.lifted = Some(row);
        self.target = Some(row);
    }

    /// The finger moved: the rule follows it when the row it holds passes under.
    pub fn drag(&mut self, id: u8, y: i32) {
        if self.id == Some(id) {
            self.target = Some(self.row_at(y));
        }
    }

    /// The lift drops the row where the rule sits and clears the hold.
    pub fn release(&mut self) {
        if let (Some(from), Some(to)) = (self.lifted, self.target) {
            let from = usize::from(from).min(N - 1);
            let to = usize::from(to).min(N - 1);
            if from < to {
                self.order[from..=to].rotate_left(1);
            } else if to < from {
                self.order[to..=from].rotate_right(1);
            }
        }
        self.close();
    }

    pub fn close(&mut self) {
        self.id = None;
        self.lifted = None;
        self.target = None;
    }

    fn row_at(&self, y: i32) -> u8 {
        let Some(area) = self.area else {
            return 0;
        };
        let row = (y - area.y) / i32::from(ROW_H);
        row.clamp(0, N as i32 - 1) as u8
    }
}

impl<const N: usize> GestureSource for ReorderState<N> {
    fn captured(&self, id: u8) -> bool {
        self.holding(id)
    }

    fn held(&self, op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) if self.holding(id) => {
                Some(GestureIntent::Drag {
                    id,
                    tag: TAG,
                    x,
                    y,
                    at_ms,
                })
            }
            InputEvent::Gesture(
                GestureEvent::Tap { id, .. }
                | GestureEvent::Swipe { id, .. }
                | GestureEvent::LongPress { id, .. },
            ) if self.holding(id) => Some(GestureIntent::Tap { tag: TAG, value: 0 }),
            _ => None,
        }
    }

    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Press { id, x, y }) = op.event else {
            return None;
        };
        let hit = target.control(TAG)?;
        let row = handle_at(hit.rect, N, i32::from(x), i32::from(y))?;
        Some(GestureIntent::Press {
            id,
            tag: TAG,
            value: u16::from(row),
            x,
            y,
        })
    }
}

pub fn row_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if !rect.contains(x, y) {
        return None;
    }
    let row = (y - rect.y) / i32::from(ROW_H);
    (row < count as i32).then_some(row as u8)
}

/// The handle a panel point lands on: the rightmost [`HANDLE`] pixels of a row.
pub fn handle_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if x < rect.right() - i32::from(HANDLE) {
        return None;
    }
    row_at(rect, count, x, y)
}

impl ReorderableList<'_> {
    pub fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        let pitch = i32::from(ROW_H);
        for (index, row) in self.rows.iter().enumerate() {
            let top = rect.y + index as i32 * pitch;
            if top + pitch > rect.bottom() {
                break;
            }
            let box_ = Rect::new(rect.x, top + 1, rect.w, pitch - 2);
            if self.lifted == Some(index as u8) {
                canvas.set_color(Some(theme.surface));
                canvas.fill_round_rect(box_, 4);
                canvas.set_color(Some(theme.accent));
                canvas.stroke_round_rect(box_, 4);
            }
            canvas.set_color(Some(theme.foreground));
            canvas.draw_text(
                row.label,
                (rect.x + i32::from(PAD)).max(0) as usize,
                (top + 4).max(0) as usize,
            );
            canvas.set_color(Some(theme.muted));
            canvas.draw_text(
                row.detail,
                (rect.x + i32::from(PAD)).max(0) as usize,
                (top + 18).max(0) as usize,
            );
            let grip = rect.right() - i32::from(HANDLE) / 2;
            let middle = top + pitch / 2;
            canvas.set_color(Some(theme.muted));
            for step in -1..=1 {
                canvas.draw_line(
                    (grip - i32::from(GLYPH) / 2) as isize,
                    (middle + step * 3) as isize,
                    (grip + i32::from(GLYPH) / 2) as isize,
                    (middle + step * 3) as isize,
                );
            }
        }
        if let Some(target) = self.target {
            let top = rect.y + i32::from(target) * pitch;
            canvas.set_color(Some(theme.accent));
            canvas.fill_rect(Rect::new(rect.x, top, rect.w, 2));
        }
        canvas.set_color(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect::new(10, 20, 300, height(5) as i32);

    #[test]
    fn the_handle_is_the_right_edge_and_the_row_is_anywhere() {
        let y = BOX.y + i32::from(ROW_H) + 4;
        assert_eq!(handle_at(BOX, 5, BOX.right() - 2, y), Some(1));
        assert_eq!(handle_at(BOX, 5, BOX.x + 4, y), None, "the label side");
        assert_eq!(row_at(BOX, 5, BOX.x + 4, y), Some(1));
        assert_eq!(row_at(BOX, 5, BOX.x + 4, BOX.bottom()), None);
    }

    #[test]
    fn five_rows_fit_the_page() {
        assert_eq!(height(5), 160);
        assert!(i32::from(HANDLE) >= 44);
    }
}
