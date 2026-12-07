//! A glyph from the bitmap face, set on its own.

use iot_core::ui::{Length, NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Icon<'a> {
    glyph: &'a [u8],
    size: i16,
    theme: Option<&'a Theme>,
}

impl<'a> Icon<'a> {
    pub const fn new(glyph: &'a [u8]) -> Self {
        Self {
            glyph,
            size: 12,
            theme: None,
        }
    }

    pub const fn size(mut self, size: i16) -> Self {
        self.size = size;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Icon<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        ui.text(
            self.glyph,
            Style::new()
                .nowrap()
                .font_size(Length::Px(self.size))
                .color(fg),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn a_glyph_takes_its_advance() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Icon::new(b"*").size(24));
        });
        finish(&mut ui);
        assert!(ui.rects().last().is_some());
    }
}
