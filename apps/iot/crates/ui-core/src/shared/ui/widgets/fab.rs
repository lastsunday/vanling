//! A round primary action.

use crate::ui::panel::TOUCH_MIN;
use crate::ui::{NodeId, SemanticKind, SemanticMark, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Fab<'a> {
    glyph: &'a [u8],
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> Fab<'a> {
    pub const fn new(glyph: &'a [u8], tag: u16) -> Self {
        Self {
            glyph,
            tag,
            theme: None,
        }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Fab<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let size = TOUCH_MIN as i16;
        let paper = ui.color(theme.accent);
        let fg = ui.color(theme.on_accent);
        let id = ui.text(
            self.glyph,
            Style::new()
                .size(size, size)
                .radius((size / 2) as u8)
                .center()
                .nowrap()
                .tag(self.tag)
                .background(paper)
                .color(fg)
                .text_align(TextAlign::Center),
        );
        ui.mark_semantic(id, SemanticMark::new(SemanticKind::Button));
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn the_action_is_a_touch_target() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Fab::new(b"+", 1));
        });
        finish(&mut ui);
        let rect = ui.rects().last().expect("the action is the last box");
        assert_eq!(rect.w, TOUCH_MIN as i32);
    }
}
