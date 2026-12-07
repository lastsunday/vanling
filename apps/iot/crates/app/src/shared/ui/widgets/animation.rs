//! Build-time animation states: each widget draws one frame of a motion the page drives.

use iot_core::ui::panel::{LINE, TOUCH_MIN};
use iot_core::ui::{Color, NodeId, Overflow, Rect, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

use super::paint;

/// A bar with a highlight run sweeping across it; `percent` is the sweep position.
#[derive(Clone, Copy, Debug)]
pub struct Shimmer {
    percent: u8,
    width: i16,
    height: i16,
    radius: u8,
}

impl Shimmer {
    pub const fn new(percent: u8) -> Self {
        Self {
            percent: if percent < 100 { percent } else { 100 },
            width: 120,
            height: 12,
            radius: 4,
        }
    }

    pub const fn size(mut self, width: i16, height: i16) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn radius(mut self, radius: u8) -> Self {
        self.radius = radius;
        self
    }
}

impl Widget for Shimmer {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        paint(
            ui,
            Style::new().size(self.width, self.height),
            move |canvas, rect, theme| {
                canvas.set_color(Some(theme.surface));
                canvas.fill_round_rect(rect, self.radius);
                let band = (rect.w / 3).max(4);
                let left = (rect.w + band) * i32::from(self.percent) / 100 - band;
                canvas.push_clip(rect);
                canvas.set_color(Some(highlight(theme.foreground)));
                canvas.fill_rect(Rect::new(rect.x + left, rect.y, band, rect.h));
                canvas.pop_clip();
                canvas.set_color(None);
            },
        )
    }
}

fn highlight(color: Color) -> Color {
    let rgb = color.rgb888();
    Color::rgba(rgb.0, rgb.1, rgb.2, 0x40)
}

/// A run cut to its first `visible` bytes, as if a caret were still typing.
#[derive(Clone, Copy, Debug)]
pub struct Typewriter<'a> {
    text: &'a [u8],
    visible: usize,
    caret: bool,
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a> Typewriter<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            visible: text.len(),
            caret: true,
            width: 0,
            theme: None,
        }
    }

    pub const fn visible(mut self, visible: usize) -> Self {
        self.visible = visible;
        self
    }

    pub const fn caret(mut self, caret: bool) -> Self {
        self.caret = caret;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Typewriter<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        let carets = ui.color(theme.accent);
        let shown = self.visible.min(self.text.len());
        let mut style = Style::new().height(TOUCH_MIN as i16).middle().nowrap();
        if self.width > 0 {
            style = style.width(self.width);
        }
        ui.row(style, |ui| {
            ui.text(&self.text[..shown], Style::new().nowrap().color(fg));
            if self.caret {
                ui.text(b"|", Style::new().nowrap().color(carets));
            }
        })
    }
}

/// A run of copy shown inside a box whose height is `percent` of its full height.
#[derive(Clone, Copy, Debug)]
pub struct Collapse<C> {
    percent: u8,
    full: i16,
    width: i16,
    child: C,
}

impl<C> Collapse<C> {
    pub const fn new(percent: u8, full: i16, child: C) -> Self {
        Self {
            percent: if percent < 100 { percent } else { 100 },
            full,
            width: 0,
            child,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl<C: Widget> Widget for Collapse<C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let height = self.full * i16::from(self.percent) / 100;
        let mut style = Style::new().height(height).overflow(Overflow::Clip);
        if self.width > 0 {
            style = style.width(self.width);
        }
        ui.column(style, |ui| {
            ui.add(self.child);
        })
    }
}

/// A child shifted right by `dx` pixels; the slide-in state of a panel.
#[derive(Clone, Copy, Debug)]
pub struct Slide<C> {
    dx: i16,
    child: C,
}

impl<C> Slide<C> {
    pub const fn new(dx: i16, child: C) -> Self {
        Self {
            dx: if dx > 0 { dx } else { 0 },
            child,
        }
    }
}

impl<C: Widget> Widget for Slide<C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.row(
            Style::new()
                .padding(self.dx, 0, 0, 0)
                .overflow(Overflow::Clip),
            |ui| {
                ui.add(self.child);
            },
        )
    }
}

/// A label painted at `percent` opacity.
#[derive(Clone, Copy, Debug)]
pub struct Fade<'a> {
    text: &'a [u8],
    percent: u8,
    width: i16,
}

impl<'a> Fade<'a> {
    pub const fn new(text: &'a [u8], percent: u8) -> Self {
        Self {
            text,
            percent: if percent < 100 { percent } else { 100 },
            width: 0,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl Widget for Fade<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(TOUCH_MIN as i16);
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            let rgb = theme.foreground.rgb888();
            let alpha = (255 * u32::from(self.percent) / 100) as u8;
            canvas.set_color(Some(Color::rgba(rgb.0, rgb.1, rgb.2, alpha)));
            canvas.draw_text(
                self.text,
                rect.x.max(0) as usize,
                (rect.y + (rect.h - i32::from(LINE as i16)) / 2).max(0) as usize,
            );
            canvas.set_color(None);
        })
    }
}

/// A box resized to `percent` of a base size; the child keeps its own size.
#[derive(Clone, Copy, Debug)]
pub struct Scale<C> {
    percent: u8,
    width: i16,
    height: i16,
    child: C,
}

impl<C> Scale<C> {
    pub const fn new(percent: u8, width: i16, height: i16, child: C) -> Self {
        Self {
            percent: if percent < 100 { percent } else { 100 },
            width,
            height,
            child,
        }
    }
}

impl<C: Widget> Widget for Scale<C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.column(
            Style::new()
                .size(
                    self.width * i16::from(self.percent) / 100,
                    self.height * i16::from(self.percent) / 100,
                )
                .center(),
            |ui| {
                ui.add(self.child);
            },
        )
    }
}

/// One expanding ring; `percent` sets the radius and fades the ring as it grows.
#[derive(Clone, Copy, Debug)]
pub struct Ripple {
    percent: u8,
    size: i16,
}

impl Ripple {
    pub const fn new(percent: u8) -> Self {
        Self {
            percent: if percent < 100 { percent } else { 100 },
            size: 48,
        }
    }

    pub const fn size(mut self, size: i16) -> Self {
        self.size = size;
        self
    }
}

impl Widget for Ripple {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        paint(
            ui,
            Style::new().size(self.size, self.size),
            move |canvas, rect, theme| {
                let radius = rect.w.min(rect.h) / 2;
                let grow = radius * i32::from(self.percent) / 100;
                if grow <= 0 {
                    return;
                }
                let rgb = theme.accent.rgb888();
                let alpha = 255u32.saturating_sub(2 * u32::from(self.percent)) as u8;
                canvas.set_color(Some(Color::rgba(rgb.0, rgb.1, rgb.2, alpha)));
                canvas.draw_circle(
                    (rect.x + rect.w / 2) as isize,
                    (rect.y + rect.h / 2) as isize,
                    grow as isize,
                );
                canvas.set_color(None);
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn a_typewriter_shows_only_the_visible_prefix() {
        let mut ui = headless();
        Typewriter::new(b"hello").visible(2).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.text_bytes(), 3);
    }

    #[test]
    fn a_closed_collapse_is_shorter_than_an_open_one() {
        let mut closed = headless();
        let short = Collapse::new(0, 40, Typewriter::new(b"body")).build(&mut closed);
        finish(&mut closed);
        let mut open = headless();
        let tall = Collapse::new(100, 40, Typewriter::new(b"body")).build(&mut open);
        finish(&mut open);
        assert!(closed.rect(short).h < open.rect(tall).h);
    }

    #[test]
    fn every_effect_is_one_painted_leaf() {
        for build in [
            |ui: &mut Ui<'_, '_>| Shimmer::new(50).build(ui),
            |ui: &mut Ui<'_, '_>| Fade::new(b"fade", 50).build(ui),
            |ui: &mut Ui<'_, '_>| Ripple::new(50).build(ui),
        ] {
            let mut ui = headless();
            build(&mut ui);
            finish(&mut ui);
            assert_eq!(ui.node_count(), 2);
        }
    }
}
