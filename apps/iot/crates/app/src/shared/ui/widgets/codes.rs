//! Codes the panel only draws: a QR matrix and a barcode, both supplied as bits.

use iot_core::ui::{NodeId, Rect, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

use super::paint;

/// A square matrix of dark/light modules. `side` is the row and column count.
#[derive(Clone, Copy, Debug)]
pub struct QrCode<'a> {
    modules: &'a [u8],
    side: u8,
    size: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> QrCode<'a> {
    pub const fn new(modules: &'a [u8], side: u8) -> Self {
        Self {
            modules,
            side,
            size: 72,
            tag: 0,
            theme: None,
        }
    }

    pub const fn size(mut self, size: i16) -> Self {
        self.size = size;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for QrCode<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let mut style = Style::new().size(self.size, self.size);
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        let light = ui.color(theme.ground);
        let side = self.side.max(1);
        paint(ui, style.background(light), move |canvas, rect, theme| {
            let module = (rect.w / i32::from(side)).max(1);
            let count = usize::from(side);
            canvas.set_color(Some(theme.foreground));
            for row in 0..count {
                for column in 0..count {
                    if self.modules.get(row * count + column).copied().unwrap_or(0) == 0 {
                        continue;
                    }
                    canvas.fill_rect(Rect::new(
                        rect.x + column as i32 * module,
                        rect.y + row as i32 * module,
                        module,
                        module,
                    ));
                }
            }
            canvas.set_color(None);
        })
    }
}

/// A strip of bars; a non-zero bit is a dark bar.
#[derive(Clone, Copy, Debug)]
pub struct Barcode<'a> {
    bits: &'a [u8],
    width: i16,
    height: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> Barcode<'a> {
    pub const fn new(bits: &'a [u8]) -> Self {
        Self {
            bits,
            width: 120,
            height: 32,
            tag: 0,
            theme: None,
        }
    }

    pub const fn size(mut self, width: i16, height: i16) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Barcode<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let mut style = Style::new().size(self.width, self.height);
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        let paper = ui.color(theme.foreground);
        paint(ui, style.background(paper), move |canvas, rect, theme| {
            if self.bits.is_empty() || rect.w <= 0 {
                return;
            }
            let unit = (rect.w / self.bits.len() as i32).max(1);
            canvas.set_color(Some(theme.ground));
            for (index, bit) in self.bits.iter().enumerate() {
                if *bit == 0 {
                    continue;
                }
                canvas.fill_rect(Rect::new(
                    rect.x + index as i32 * unit,
                    rect.y,
                    unit,
                    rect.h,
                ));
            }
            canvas.set_color(None);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    const MATRIX: [u8; 9] = [1, 0, 1, 0, 1, 0, 1, 0, 1];
    const BITS: [u8; 8] = [1, 0, 1, 1, 0, 0, 1, 0];

    #[test]
    fn a_qr_is_one_painted_leaf() {
        let mut ui = headless();
        QrCode::new(&MATRIX, 3).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 2);
    }

    #[test]
    fn a_barcode_is_one_painted_leaf() {
        let mut ui = headless();
        Barcode::new(&BITS).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 2);
    }

    #[test]
    fn a_short_matrix_leaves_the_rest_light() {
        let mut ui = headless();
        QrCode::new(&MATRIX[..4], 3).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 2);
    }
}
