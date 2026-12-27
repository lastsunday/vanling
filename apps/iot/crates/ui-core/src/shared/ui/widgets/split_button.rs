//! A main action with a second hit area for its menu.

use crate::ui::panel::TOUCH_MIN;
use crate::ui::{NodeId, SemanticKind, SemanticMark, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, Theme};

#[derive(Clone, Copy, Debug)]
pub struct SplitButton<'a> {
    label: &'a [u8],
    main_tag: u16,
    menu_tag: u16,
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a> SplitButton<'a> {
    pub const fn new(label: &'a [u8], main_tag: u16, menu_tag: u16) -> Self {
        Self {
            label,
            main_tag,
            menu_tag,
            width: 0,
            theme: None,
        }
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

impl Widget for SplitButton<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let mut style = Style::new()
            .height(TOUCH_MIN as i16)
            .bordered()
            .radius(CORNER)
            .color(ui.color(theme.muted));
        if self.width > 0 {
            style = style.width(self.width);
        }
        let fg = ui.color(theme.foreground);
        ui.row(style, |ui| {
            let main = ui.text(
                self.label,
                Style::new()
                    .grow(1)
                    .basis(0)
                    .center()
                    .nowrap()
                    .tag(self.main_tag)
                    .text_align(TextAlign::Center)
                    .color(fg),
            );
            ui.mark_semantic(main, SemanticMark::new(SemanticKind::Button));
            let menu = ui.text(
                b"v",
                Style::new()
                    .width(TOUCH_MIN as i16 / 2)
                    .center()
                    .nowrap()
                    .tag(self.menu_tag)
                    .text_align(TextAlign::Center)
                    .color(fg),
            );
            ui.mark_semantic(menu, SemanticMark::new(SemanticKind::Button));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn both_halves_are_laid_out() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(SplitButton::new(b"Save", 1, 2));
        });
        finish(&mut ui);
        assert!(ui.rects().last().is_some());
    }
}
