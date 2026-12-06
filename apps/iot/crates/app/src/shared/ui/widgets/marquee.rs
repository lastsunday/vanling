//! A line too long for its box: two copies, shifted by the page's clock.

use iot_core::ui::font::{Chars, Metrics};
use iot_core::ui::{NodeId, Style, Ui, Widget};

use super::paint;

#[derive(Clone, Copy, Debug)]
pub struct Marquee<'a> {
    text: &'a [u8],
    width: i16,
    height: i16,
    offset: u16,
    gap: i16,
    tag: u16,
}

impl<'a> Marquee<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            width: 0,
            height: 14,
            offset: 0,
            gap: 12,
            tag: 0,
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

    /// How far the line has travelled, in panel pixels.
    pub const fn offset(mut self, offset: u16) -> Self {
        self.offset = offset;
        self
    }

    pub const fn gap(mut self, gap: i16) -> Self {
        self.gap = gap;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Marquee<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().height(self.height).nowrap().tag(self.tag);
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            if self.text.is_empty() || rect.w <= 0 || rect.h <= 0 {
                return;
            }
            let metrics = Metrics::default();
            let width = metrics.measure(self.text) as i32;
            // The box is the tap target, not the line: the text sits in the middle of it.
            let top = (rect.y + (rect.h - metrics.height() as i32).max(0) / 2).max(0) as usize;
            canvas.set_color(Some(theme.foreground));
            if width <= rect.w {
                canvas.draw_text(self.text, rect.x.max(0) as usize, top);
                canvas.set_color(None);
                return;
            }
            let span = width + i32::from(self.gap).max(0);
            let shift = i32::from(self.offset) % span;
            canvas.push_clip(rect);
            for copy in 0..2 {
                let mut x = rect.x - shift + copy * span;
                for ch in Chars::new(self.text) {
                    let advance = metrics.advance(ch) as i32;
                    if x >= rect.right() {
                        break;
                    }
                    if x + advance > rect.x {
                        canvas.draw_char(ch, x as isize, top);
                    }
                    x += advance;
                }
            }
            canvas.pop_clip();
            canvas.set_color(None);
        })
    }
}
