//! A line through the samples: the smallest trend read.

use iot_core::ui::{Canvas, NodeId, Rect, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

use super::paint;

#[derive(Clone, Copy, Debug)]
pub struct Sparkline<'a> {
    values: &'a [u8],
    width: i16,
    height: i16,
    min: u8,
    max: u8,
}

impl<'a> Sparkline<'a> {
    pub const fn new(values: &'a [u8]) -> Self {
        Self {
            values,
            width: 0,
            height: 28,
            min: 0,
            max: 100,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
        self
    }

    pub const fn range(mut self, min: u8, max: u8) -> Self {
        self.min = min;
        self.max = max;
        self
    }
}

impl Widget for Sparkline<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(self.height);
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            draw(canvas, rect, self.values, self.min, self.max, theme);
        })
    }
}

pub fn draw(canvas: &mut Canvas<'_>, rect: Rect, values: &[u8], min: u8, max: u8, theme: &Theme) {
    if values.is_empty() || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let lo = min.min(max);
    let hi = max.max(min);
    let span = i32::from(hi - lo).max(1);
    let step = if values.len() > 1 {
        (rect.w - 1) / (values.len() as i32 - 1)
    } else {
        0
    };
    let y_of = |value: u8| {
        let value = i32::from(value.clamp(lo, hi) - lo);
        rect.bottom() - 1 - (rect.h - 1) * value / span
    };
    canvas.set_color(Some(theme.muted));
    canvas.draw_line(
        rect.x as isize,
        (rect.bottom() - 1) as isize,
        rect.right() as isize,
        (rect.bottom() - 1) as isize,
    );
    canvas.set_color(Some(theme.accent));
    let mut last: Option<(i32, i32)> = None;
    for (index, &value) in values.iter().enumerate() {
        let x = rect.x + index as i32 * step;
        let y = y_of(value);
        if let Some((px, py)) = last {
            canvas.draw_line(px as isize, py as isize, x as isize, y as isize);
        }
        last = Some((x, y));
    }
    if let Some((x, y)) = last {
        canvas.set_color(Some(theme.foreground));
        canvas.fill_rect(Rect::new(x - 1, y - 1, 3, 3));
    }
    canvas.set_color(None);
}
