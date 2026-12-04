//! Bars over a baseline: the smallest honest chart, one pixel per bar per value.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{id, tap};

use super::paint;

/// The chart's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Chart as u16;

/// Two touch rows leave the bars room to read.
pub const HEIGHT: i16 = TOUCH_MIN as i16 * 2;

/// Bars over their baseline, with the picked column underlined.
#[derive(Clone, Copy, Debug)]
pub struct Chart<'a> {
    values: &'a [u8],
    selected: Option<u8>,
    width: i16,
}

impl<'a> Chart<'a> {
    pub const fn new(values: &'a [u8]) -> Self {
        Self {
            values,
            selected: None,
            width: 0,
        }
    }

    pub const fn selected(mut self, column: Option<u8>) -> Self {
        self.selected = column;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl Widget for Chart<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style =
            Style::new()
                .height(HEIGHT)
                .tag(TAG)
                .interact(role::CHART, self.values.len() as u16, 0);
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            draw(canvas, rect, self.values, theme);
            if let Some(column) = self.selected {
                let count = i32::try_from(self.values.len()).unwrap_or(1).max(1);
                let slot = rect.w / count;
                let left = rect.x + i32::from(column) * slot;
                canvas.set_color(Some(theme.foreground));
                canvas.draw_line(
                    left as isize,
                    (rect.bottom() - 1) as isize,
                    (left + slot) as isize,
                    (rect.bottom() - 1) as isize,
                );
            }
        })
    }
}

/// The bar a tap asks for, when the frame's role carries the bar count.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    tap(gesture, |x, y| {
        column_at(hit.rect, usize::from(hit.interaction.a), x, y)
    })
    .map(|value| GestureIntent::Tap {
        id: finger,
        tag: hit.tag,
        value: u16::from(value),
        rect: hit.rect,
    })
}

/// The bar a point picks, from its x alone.
pub fn column_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if count == 0 || !rect.contains(x, y) {
        return None;
    }
    let count = i32::try_from(count).unwrap_or(i32::MAX);
    let column = (x - rect.x) * count / rect.w.max(1);
    u8::try_from(column.clamp(0, count - 1)).ok()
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
