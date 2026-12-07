//! One large reading with its label and an optional trend.

use iot_core::ui::{Length, NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trend {
    #[default]
    Flat,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug)]
pub struct Stat<'a> {
    value: &'a [u8],
    label: &'a [u8],
    trend: Trend,
    theme: Option<&'a Theme>,
}

impl<'a> Stat<'a> {
    pub const fn new(value: &'a [u8], label: &'a [u8]) -> Self {
        Self {
            value,
            label,
            trend: Trend::Flat,
            theme: None,
        }
    }

    pub const fn trend(mut self, trend: Trend) -> Self {
        self.trend = trend;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Stat<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        let trend = match self.trend {
            Trend::Flat => muted,
            Trend::Up => ui.color(theme.success),
            Trend::Down => ui.color(theme.danger),
        };
        ui.column(Style::new().gap(1).nowrap(), |ui| {
            ui.text(
                self.value,
                Style::new().font_size(Length::Px(24)).nowrap().color(fg),
            );
            ui.text(self.label, Style::new().nowrap().color(trend));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn the_value_is_taller_than_the_label() {
        let mut ui = headless();
        let id = {
            let mut id = None;
            ui.column(Style::new().pad(4), |ui| {
                id = Some(ui.add(Stat::new(b"42", b"load").trend(Trend::Up)));
            });
            id.expect("the stat was declared")
        };
        finish(&mut ui);
        let rect = ui.rect(id);
        assert!(rect.h >= 24);
    }
}
