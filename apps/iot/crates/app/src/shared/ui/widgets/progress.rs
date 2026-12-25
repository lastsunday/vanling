//! A track and the share of it a value fills, and the same reading as a ring.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::text::format_u16;
use iot_core::ui::{Canvas, NodeId, Rect, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

use super::paint;

#[derive(Clone, Copy, Debug)]
pub struct ProgressBar {
    value: u8,
    width: i16,
    percent: bool,
    theme: Option<&'static Theme>,
}

impl ProgressBar {
    pub const fn new(value: u8) -> Self {
        Self {
            value,
            width: 0,
            percent: false,
            theme: None,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    /// Prints the reading over the track.
    pub const fn percent(mut self) -> Self {
        self.percent = true;
        self
    }
}

impl Widget for ProgressBar {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        if !self.percent {
            return bar(ui, width, self.value, theme);
        }
        let text = format_u16(u16::from(self.value.min(100)));
        let mut buf = [0u8; 5];
        let len = text.len().min(4);
        buf[..len].copy_from_slice(&text[..len]);
        buf[len] = b'%';
        ui.column(Style::new().width(width).gap(2), |ui| {
            ui.text(
                &buf[..len + 1],
                Style::new().nowrap().text_align(TextAlign::End),
            );
            bar(ui, width, self.value, theme);
        })
    }
}

fn bar(ui: &mut Ui<'_, '_>, width: i16, value: u8, theme: &Theme) -> NodeId {
    let filled = i32::from(width) * i32::from(value.min(100)) / 100;
    let track = ui.color(theme.muted);
    let paper = ui.color(theme.accent);
    ui.stack(
        Style::new().width(width).height(6).background(track),
        |ui| {
            ui.node(
                Style::new()
                    .width(filled as i16)
                    .height(6)
                    .background(paper),
            );
        },
    )
}

#[derive(Clone, Copy, Debug)]
pub struct ProgressRing {
    value: u8,
    size: i16,
}

impl ProgressRing {
    pub const fn new(value: u8) -> Self {
        Self {
            value,
            size: TOUCH_MIN as i16,
        }
    }

    pub const fn size(mut self, size: i16) -> Self {
        self.size = size;
        self
    }
}

impl Widget for ProgressRing {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        paint(
            ui,
            Style::new().width(self.size).height(self.size),
            move |canvas, rect, theme| draw(canvas, rect, self.value, theme),
        )
    }
}

/// Unit circle, 0° at the top, clockwise, scaled by 1000.
const ARC: [(i32, i32); 32] = [
    (0, -1000),
    (195, -981),
    (383, -924),
    (556, -831),
    (707, -707),
    (831, -556),
    (924, -383),
    (981, -195),
    (1000, 0),
    (981, 195),
    (924, 383),
    (831, 556),
    (707, 707),
    (556, 831),
    (383, 924),
    (195, 981),
    (0, 1000),
    (-195, 981),
    (-383, 924),
    (-556, 831),
    (-707, 707),
    (-831, 556),
    (-924, 383),
    (-981, 195),
    (-1000, 0),
    (-981, -195),
    (-924, -383),
    (-831, -556),
    (-707, -707),
    (-556, -831),
    (-383, -924),
    (-195, -981),
];

pub fn draw(canvas: &mut Canvas<'_>, rect: Rect, value: u8, theme: &Theme) {
    let radius = (rect.w.min(rect.h) / 2 - 2).max(3);
    let cx = rect.x + rect.w / 2;
    let cy = rect.y + rect.h / 2;
    let lit = i32::from(value.min(100)) * ARC.len() as i32 / 100;
    let point = |index: usize, radius: i32| {
        let (dx, dy) = ARC[index % ARC.len()];
        (cx + dx * radius / 1000, cy + dy * radius / 1000)
    };
    for ring in [radius, radius - 1] {
        canvas.set_color(Some(theme.muted));
        for index in 0..ARC.len() {
            let (x0, y0) = point(index, ring);
            let (x1, y1) = point(index + 1, ring);
            canvas.draw_line(x0 as isize, y0 as isize, x1 as isize, y1 as isize);
        }
        canvas.set_color(Some(theme.accent));
        for index in 0..lit as usize {
            let (x0, y0) = point(index, ring);
            let (x1, y1) = point(index + 1, ring);
            canvas.draw_line(x0 as isize, y0 as isize, x1 as isize, y1 as isize);
        }
    }
    let text = format_u16(u16::from(value.min(100)));
    let width = canvas.measure(&text) as i32;
    canvas.set_color(Some(theme.foreground));
    canvas.draw_text(
        &text,
        (cx - width / 2).max(0) as usize,
        (cy - 6).max(0) as usize,
    );
    canvas.set_color(None);
}
