//! Charts that fit the panel: a legend, a line or area over time, a pie or a donut, and the
//! two audio shapes. Every one is a single painted leaf, so a page can hold several.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Canvas, Color, NodeId, Rect, Style, Ui, Widget};

use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::theme::Theme;

use super::paint;

const HEIGHT: i16 = TOUCH_MIN as i16 * 2;

#[derive(Clone, Copy, Debug)]
pub struct Legend<'a, const N: usize> {
    items: [(&'a [u8], Color); N],
    width: i16,
}

impl<'a, const N: usize> Legend<'a, N> {
    pub const fn new(items: [(&'a [u8], Color); N]) -> Self {
        Self { items, width: 0 }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl<const N: usize> Widget for Legend<'static, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(12);
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            let mut left = rect.x;
            for (label, color) in self.items {
                canvas.set_color(Some(color));
                canvas.fill_rect(Rect::new(left, rect.y + 3, 6, 6));
                canvas.set_color(Some(theme.muted));
                canvas.draw_text(label, (left + 9).max(0) as usize, rect.y.max(0) as usize);
                left += 9 + canvas.measure(label) as i32 + 8;
            }
            canvas.set_color(None);
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LineChart<'a> {
    values: &'a [u8],
    area: bool,
    selected: Option<u8>,
    width: i16,
    height: i16,
    tag: u16,
}

impl<'a> LineChart<'a> {
    pub const fn new(values: &'a [u8]) -> Self {
        Self {
            values,
            area: false,
            selected: None,
            width: 0,
            height: HEIGHT,
            tag: 0,
        }
    }

    pub const fn area(mut self, area: bool) -> Self {
        self.area = area;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
        self
    }

    /// The column the finger picked; only a tagged chart takes taps.
    pub const fn selected(mut self, column: Option<u8>) -> Self {
        self.selected = column;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for LineChart<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(self.height);
        if self.width > 0 {
            style = style.width(self.width);
        }
        if self.tag != 0 {
            style = style
                .tag(self.tag)
                .interact(role::CHART, self.values.len() as u16, 0);
        }
        let values = self.values;
        let area = self.area;
        let selected = self.selected;
        paint(ui, style, move |canvas, rect, theme| {
            draw_line(canvas, rect, values, area, theme);
            if let Some(column) = selected {
                let count = i32::try_from(values.len()).unwrap_or(1).max(1);
                let slot = (rect.w / count).max(1);
                let left = rect.x + i32::from(column) * slot;
                canvas.set_color(Some(theme.foreground));
                canvas.draw_line(
                    left as isize,
                    (rect.bottom() - 1) as isize,
                    (left + slot) as isize,
                    (rect.bottom() - 1) as isize,
                );
                canvas.set_color(None);
            }
        })
    }
}

/// A line with the run under it filled; the same data as [`LineChart`] with `area` on.
#[derive(Clone, Copy, Debug)]
pub struct AreaChart<'a> {
    inner: LineChart<'a>,
}

impl<'a> AreaChart<'a> {
    pub const fn new(values: &'a [u8]) -> Self {
        Self {
            inner: LineChart::new(values).area(true),
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.inner = self.inner.width(width);
        self
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.inner = self.inner.height(height);
        self
    }

    pub const fn selected(mut self, column: Option<u8>) -> Self {
        self.inner = self.inner.selected(column);
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.inner = self.inner.tag(tag);
        self
    }
}

impl Widget for AreaChart<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        self.inner.build(ui)
    }
}

fn draw_line(canvas: &mut Canvas<'_>, rect: Rect, values: &[u8], area: bool, theme: &Theme) {
    if values.is_empty() || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let base = rect.bottom() - 1;
    canvas.set_color(Some(theme.muted));
    canvas.draw_line(
        rect.x as isize,
        base as isize,
        rect.right() as isize,
        base as isize,
    );
    let step = if values.len() > 1 {
        (rect.w - 1) / (values.len() as i32 - 1)
    } else {
        0
    };
    let y_of = |value: u8| rect.y + rect.h - 1 - (rect.h - 2) * i32::from(value.min(100)) / 100;
    if area {
        canvas.set_color(Some(theme.selection));
        for (index, value) in values.iter().enumerate() {
            let x = rect.x + index as i32 * step;
            let top = y_of(*value);
            let width = if values.len() > 1 {
                step.max(1)
            } else {
                rect.w
            };
            canvas.fill_rect(Rect::new(x, top, width, base - top + 1));
        }
    }
    canvas.set_color(Some(theme.accent));
    for (index, pair) in values.windows(2).enumerate() {
        let x0 = rect.x + index as i32 * step;
        canvas.draw_line(
            x0 as isize,
            y_of(pair[0]) as isize,
            (x0 + step) as isize,
            y_of(pair[1]) as isize,
        );
    }
    if values.len() == 1 {
        canvas.set_color(Some(theme.accent));
        canvas.draw_circle((rect.x + rect.w / 2) as isize, y_of(values[0]) as isize, 2);
    }
    canvas.set_color(None);
}

/// A pie or a donut: slices are relative weights, drawn in palette order.
#[derive(Clone, Copy, Debug)]
pub struct PieChart<'a> {
    slices: &'a [u8],
    donut: bool,
    width: i16,
    height: i16,
}

impl<'a> PieChart<'a> {
    pub const fn new(slices: &'a [u8]) -> Self {
        Self {
            slices,
            donut: false,
            width: 0,
            height: HEIGHT,
        }
    }

    pub const fn donut(mut self) -> Self {
        self.donut = true;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
        self
    }
}

impl Widget for PieChart<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(self.height);
        if self.width > 0 {
            style = style.width(self.width);
        }
        let slices = self.slices;
        let donut = self.donut;
        paint(ui, style, move |canvas, rect, theme| {
            draw_pie(canvas, rect, slices, donut, theme);
        })
    }
}

fn draw_pie(canvas: &mut Canvas<'_>, rect: Rect, slices: &[u8], donut: bool, theme: &Theme) {
    let total: u32 = slices.iter().map(|value| u32::from(*value)).sum();
    if total == 0 || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let cx = rect.x + rect.w / 2;
    let cy = rect.y + rect.h / 2;
    let radius = rect.w.min(rect.h) / 2 - 1;
    if radius <= 0 {
        return;
    }
    let inner = if donut { radius / 2 } else { 0 };
    let palette = [
        theme.accent,
        theme.success,
        theme.warning,
        theme.danger,
        theme.muted,
    ];
    let mut start = 0u32;
    canvas.set_color(None);
    for (index, value) in slices.iter().copied().enumerate() {
        if value == 0 {
            continue;
        }
        let sweep = (u32::from(value) * 360 / total).max(1);
        canvas.set_color(Some(palette[index % palette.len()]));
        let mut degree = start;
        while degree < start + sweep {
            let angle = degree % 360;
            let (dx, dy) = point(radius, angle as i32);
            let (ix, iy) = point(inner, angle as i32);
            canvas.draw_line(
                (cx + ix) as isize,
                (cy + iy) as isize,
                (cx + dx) as isize,
                (cy + dy) as isize,
            );
            degree += 1;
        }
        start += sweep;
    }
    canvas.set_color(None);
}

/// A signed run drawn around a centre line.
#[derive(Clone, Copy, Debug)]
pub struct Waveform<'a> {
    samples: &'a [i8],
    width: i16,
    height: i16,
}

impl<'a> Waveform<'a> {
    pub const fn new(samples: &'a [i8]) -> Self {
        Self {
            samples,
            width: 0,
            height: HEIGHT,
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
}

impl Widget for Waveform<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(self.height);
        if self.width > 0 {
            style = style.width(self.width);
        }
        let samples = self.samples;
        paint(ui, style, move |canvas, rect, theme| {
            let mid = rect.y + rect.h / 2;
            canvas.set_color(Some(theme.muted));
            canvas.draw_line(
                rect.x as isize,
                mid as isize,
                rect.right() as isize,
                mid as isize,
            );
            canvas.set_color(Some(theme.accent));
            for (index, sample) in samples.iter().enumerate() {
                let x = rect.x + index as i32 * rect.w / samples.len().max(1) as i32;
                let half = i32::from(*sample).unsigned_abs().min(128) as i32 * rect.h / 2 / 128;
                if half == 0 {
                    continue;
                }
                canvas.draw_line(
                    x as isize,
                    (mid - half) as isize,
                    x as isize,
                    (mid + half) as isize,
                );
            }
            canvas.set_color(None);
        })
    }
}

/// A filled column per band, from the baseline up.
#[derive(Clone, Copy, Debug)]
pub struct Spectrum<'a> {
    bins: &'a [u8],
    width: i16,
    height: i16,
}

impl<'a> Spectrum<'a> {
    pub const fn new(bins: &'a [u8]) -> Self {
        Self {
            bins,
            width: 0,
            height: HEIGHT,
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
}

impl Widget for Spectrum<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(self.height);
        if self.width > 0 {
            style = style.width(self.width);
        }
        let bins = self.bins;
        paint(ui, style, move |canvas, rect, theme| {
            if bins.is_empty() || rect.w <= 0 || rect.h <= 0 {
                return;
            }
            let slot = (rect.w / bins.len() as i32).max(1);
            canvas.set_color(Some(theme.accent));
            for (index, value) in bins.iter().enumerate() {
                let height = i32::from(*value).min(100) * rect.h / 100;
                let x = rect.x + index as i32 * slot;
                canvas.fill_rect(Rect::new(
                    x,
                    rect.bottom() - height.max(1),
                    (slot - 1).max(1),
                    height.max(1),
                ));
            }
            canvas.set_color(None);
        })
    }
}

/// sin in thousandths, 0..360 degrees, from a quarter table.
pub fn sin(degrees: i32) -> i32 {
    const QUARTER: [i16; 91] = [
        0, 71, 143, 214, 286, 357, 428, 499, 570, 641, 711, 782, 852, 921, 991, 1060, 1129, 1198,
        1266, 1334, 1401, 1468, 1534, 1600, 1666, 1731, 1796, 1860, 1923, 1986, 2048, 2110, 2171,
        2231, 2290, 2349, 2408, 2465, 2522, 2578, 2633, 2687, 2741, 2793, 2845, 2896, 2946, 2996,
        3044, 3091, 3138, 3183, 3228, 3271, 3314, 3355, 3396, 3435, 3474, 3511, 3547, 3582, 3617,
        3650, 3681, 3712, 3742, 3770, 3798, 3824, 3849, 3873, 3896, 3917, 3937, 3956, 3974, 3991,
        4006, 4021, 4034, 4046, 4056, 4065, 4074, 4080, 4086, 4090, 4094, 4095, 4096,
    ];
    let angle = degrees.rem_euclid(360);
    let value = match angle {
        0..=90 => QUARTER[angle as usize],
        91..=180 => QUARTER[(180 - angle) as usize],
        181..=270 => -QUARTER[(angle - 180) as usize],
        _ => -QUARTER[(360 - angle) as usize],
    };
    i32::from(value)
}

/// A point on a circle of `radius` at `degrees`, in panel pixels.
pub fn point(radius: i32, degrees: i32) -> (i32, i32) {
    (
        radius * sin(degrees + 90) / 4096,
        -radius * sin(degrees) / 4096,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn sine_quarters_agree() {
        assert_eq!(sin(0), 0);
        assert_eq!(sin(90), 4096);
        assert_eq!(sin(180), 0);
        assert_eq!(sin(270), -4096);
        assert_eq!(point(10, 0), (10, 0));
    }

    #[test]
    fn a_line_chart_is_one_painted_leaf() {
        let mut ui = headless();
        LineChart::new(&[10, 40, 20]).width(160).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 2);
    }

    #[test]
    fn a_pie_and_its_donut_share_the_frame() {
        let mut ui = headless();
        PieChart::new(&[1, 2, 3]).width(80).donut().build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 2);
    }
}
