//! A key cap: one short label on a raised paper.

use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, Theme};

#[derive(Clone, Copy, Debug)]
pub struct Kbd<'a> {
    label: &'a [u8],
    theme: Option<&'a Theme>,
}

impl<'a> Kbd<'a> {
    pub const fn new(label: &'a [u8]) -> Self {
        Self { label, theme: None }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Kbd<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let edge = ui.color(theme.muted);
        let paper = ui.color(theme.surface);
        ui.text(
            self.label,
            Style::new()
                .nowrap()
                .center()
                .pad(3)
                .radius(CORNER)
                .bordered()
                .background(paper)
                .color(edge)
                .text_align(TextAlign::Center),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn a_key_cap_measures_its_label() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Kbd::new(b"Esc"));
        });
        finish(&mut ui);
        let rect = ui.rects().last().expect("the cap is the last box");
        assert!(rect.w > 0 && rect.h > 0);
    }
}
