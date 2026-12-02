//! Bars over a baseline: the smallest honest chart, one pixel per bar per value.

use iot_core::ui::{Canvas, Rect};

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::source::{GestureSource, tap_on};
use crate::shared::ui::tag::Slot;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;

/// The chart's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Chart as u16;

/// The bar a point picks, from its x alone.
pub fn column_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if count == 0 || !rect.contains(x, y) {
        return None;
    }
    let count = i32::try_from(count).unwrap_or(i32::MAX);
    let column = (x - rect.x) * count / rect.w.max(1);
    u8::try_from(column.clamp(0, count - 1)).ok()
}

#[derive(Clone, Copy, Debug)]
pub struct Columns {
    count: usize,
}

impl Columns {
    pub const fn new(count: usize) -> Self {
        Self { count }
    }
}

impl GestureSource for Columns {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let (hit, x, y) = tap_on(target, op, TAG)?;
        let column = column_at(hit.rect, self.count, x, y)?;
        Some(GestureIntent::Tap {
            tag: TAG,
            value: u16::from(column),
        })
    }
}

pub fn draw(canvas: &mut Canvas<'_>, rect: Rect, values: &[u8], theme: &Theme) {
    if values.is_empty() || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let base = rect.bottom() - 1;
    let count = i32::try_from(values.len()).unwrap_or(1).max(1);
    let slot = rect.w / count;
    let bar = (slot - 2).max(1);
    canvas.set_color(Some(theme.muted));
    canvas.draw_line(
        rect.x as isize,
        base as isize,
        rect.right() as isize,
        base as isize,
    );
    for (index, value) in values.iter().enumerate() {
        let height = (rect.h - 4) * i32::from(*value).min(100) / 100;
        if height <= 0 {
            continue;
        }
        let left = rect.x + i32::try_from(index).unwrap_or(0) * slot + 1;
        canvas.set_color(Some(if index % 2 == 0 {
            theme.accent
        } else {
            theme.accent_pressed
        }));
        canvas.fill_rect(Rect::new(left, base - height, bar, height));
    }
    canvas.set_color(None);
}
