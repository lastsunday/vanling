//! A list whose rows move: a 44 px handle at the right edge owns the drag, the lifted row is
//! drawn raised, and a rule marks where it will land.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::{Canvas, Hit, Length, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::controller::{Controller, EventResult};

use super::paint;

/// The handle's press, drag and lift, read against the list's own box.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let tag = hit.tag;
    match gesture {
        GestureEvent::Press { id, x, y, .. } => {
            let row = handle_at(
                hit.rect,
                usize::from(hit.interaction.a),
                i32::from(*x),
                i32::from(*y),
            )?;
            Some(GestureIntent::Press {
                id: *id,
                tag,
                value: u16::from(row),
                x: *x,
                y: *y,
                rect: hit.rect,
            })
        }
        GestureEvent::Drag {
            id, x, y, at_ms, ..
        } => Some(GestureIntent::Drag {
            id: *id,
            tag,
            x: *x,
            y: *y,
            at_ms: *at_ms,
            rect: hit.rect,
        }),
        GestureEvent::Tap { id, .. }
        | GestureEvent::Swipe { id, .. }
        | GestureEvent::LongPress { id, .. } => Some(GestureIntent::Tap {
            id: *id,
            tag,
            value: 0,
            rect: hit.rect,
        }),
        _ => None,
    }
}

pub const ROW_H: i16 = 32;
pub const HANDLE: i16 = 44;
pub const GLYPH: i16 = 12;
pub const PAD: i16 = 6;

/// The list's slot in the laid-out declaration.
pub const TAG: u16 = Slot::ReorderableList as u16;

/// The handle's own slot: a drag only reaches the list when the finger landed here.
pub const HANDLE_TAG: u16 = Slot::ReorderHandle as u16;

#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub label: &'a [u8],
    pub detail: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct ReorderableList<'a, const N: usize> {
    rows: [Row<'a>; N],
    lifted: Option<u8>,
    target: Option<u8>,
    width: i16,
}

impl<'a, const N: usize> ReorderableList<'a, N> {
    pub const fn new(rows: [Row<'a>; N]) -> Self {
        Self {
            rows,
            lifted: None,
            target: None,
            width: 0,
        }
    }

    pub const fn lifted(mut self, row: Option<u8>) -> Self {
        self.lifted = row;
        self
    }

    pub const fn target(mut self, row: Option<u8>) -> Self {
        self.target = row;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl<const N: usize> Widget for ReorderableList<'static, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut outer = Style::new().height(height(N));
        if self.width > 0 {
            outer = outer.width(self.width);
        }
        ui.stack(outer, |ui| {
            let rows = Style::new()
                .height(height(N))
                .width_len(Length::pct(100))
                .tag(TAG);
            paint(ui, rows, move |canvas, rect, theme| {
                self.draw(canvas, rect, theme);
            });
            ui.node(
                Style::new()
                    .absolute()
                    .top(0)
                    .right(0)
                    .width(HANDLE)
                    .height(height(N))
                    .tag(HANDLE_TAG)
                    .interact(role::HANDLE, N as u16, 0),
            );
        })
    }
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

    /// The finger took `row` by its handle; the list's box comes from the press.
    pub fn press(&mut self, id: u8, row: u8, rect: Rect) {
        self.area = Some(rect);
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

impl<const N: usize> Controller for ReorderState<N> {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        match *intent {
            GestureIntent::Press {
                id,
                tag,
                value,
                rect,
                ..
            } if tag == HANDLE_TAG => {
                let row = u8::try_from(value)
                    .unwrap_or(0)
                    .min(N.saturating_sub(1) as u8);
                self.press(id, row, rect);
            }
            GestureIntent::Drag { id, y, .. } if self.holding(id) => self.drag(id, i32::from(y)),
            GestureIntent::Tap { .. } if self.lifted().is_some() => self.release(),
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn reset(&mut self) {
        self.close();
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

impl<const N: usize> ReorderableList<'_, N> {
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
    use crate::shared::surface::{finish, headless};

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

    #[test]
    fn the_handle_is_its_own_box_at_the_right_edge() {
        let mut ui = headless();
        ui.add(
            ReorderableList::new(
                [Row {
                    label: b"A",
                    detail: b"a",
                }; 3],
            )
            .width(300),
        );
        finish(&mut ui);
        let layout = ui.geometry();
        let list = layout.rect(TAG).expect("a list");
        let handle = layout.rect(HANDLE_TAG).expect("a handle");
        assert_eq!(list.w, 300);
        assert_eq!(handle.w, i32::from(HANDLE));
        assert_eq!(handle.right(), list.right());
        assert_eq!((handle.y, handle.h), (list.y, list.h));
    }
}
