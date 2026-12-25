//! A one-pixel rule, optionally broken by a label.

use iot_core::ui::panel::LINE;
use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Divider<'a> {
    width: i16,
    label: &'a [u8],
    theme: Option<&'a Theme>,
}

impl<'a> Divider<'a> {
    pub const fn new() -> Self {
        Self {
            width: 0,
            label: b"",
            theme: None,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn label(mut self, label: &'a [u8]) -> Self {
        self.label = label;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Default for Divider<'_> {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for Divider<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let rule = ui.color(theme.muted);
        if self.label.is_empty() {
            return ui.node(Style::new().width(width).height(1).background(rule));
        }
        let muted = ui.color(theme.muted);
        ui.row(
            Style::new()
                .width(width)
                .height(LINE as i16)
                .gap(4)
                .center(),
            |ui| {
                ui.node(Style::new().height(1).grow(1).basis(0).background(rule));
                ui.text(self.label, Style::new().nowrap().color(muted));
                ui.node(Style::new().height(1).grow(1).basis(0).background(rule));
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn a_labelled_rule_keeps_the_line_height() {
        let mut ui = headless();
        let id = {
            let mut id = None;
            ui.column(Style::new().pad(4), |ui| {
                id = Some(ui.add(Divider::new().width(100).label(b"OR")));
            });
            id.expect("the rule was declared")
        };
        finish(&mut ui);
        let rect = ui.rect(id);
        assert_eq!(rect.h, LINE as i32);
    }

    #[test]
    fn a_bare_rule_is_one_pixel() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Divider::new().width(100));
        });
        finish(&mut ui);
        let rect = ui.rects().last().expect("the rule is the last box");
        assert_eq!(rect.h, 1);
    }
}
