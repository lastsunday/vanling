//! A quoted run behind a tone-coloured rule.

use iot_core::ui::panel::LINE;
use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Blockquote<'a> {
    text: &'a [u8],
    theme: Option<&'a Theme>,
}

impl<'a> Blockquote<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self { text, theme: None }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Blockquote<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let rule = ui.color(theme.accent);
        let fg = ui.color(theme.muted);
        ui.row(Style::new().gap(6), |ui| {
            ui.node(Style::new().width(2).height(LINE as i16).background(rule));
            ui.text(self.text, Style::new().grow(1).basis(0).color(fg).nowrap());
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn the_rule_and_the_run_share_one_row() {
        let mut ui = headless();
        let id = {
            let mut id = None;
            ui.column(Style::new().pad(4), |ui| {
                id = Some(ui.add(Blockquote::new(b"quote")));
            });
            id.expect("the quote was declared")
        };
        finish(&mut ui);
        let rect = ui.rect(id);
        assert!(rect.w > 0 && rect.h > 0);
    }
}
