//! Key/value rows: a fixed set of labels and their readings.

use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

pub struct Descriptions<'a, const N: usize> {
    rows: [(&'a [u8], &'a [u8]); N],
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a, const N: usize> Descriptions<'a, N> {
    pub const fn new(rows: [(&'a [u8], &'a [u8]); N]) -> Self {
        Self {
            rows,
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

impl<const N: usize> Widget for Descriptions<'_, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let label = ui.color(theme.muted);
        let value = ui.color(theme.foreground);
        let mut style = Style::new().gap(2);
        if self.width > 0 {
            style = style.width(self.width);
        }
        let mut row = Style::new().between().nowrap();
        if self.width > 0 {
            row = row.width(self.width);
        }
        ui.column(style, |ui| {
            for (key, reading) in self.rows {
                ui.row(row, |ui| {
                    ui.text(key, Style::new().nowrap().color(label));
                    ui.text(
                        reading,
                        Style::new()
                            .nowrap()
                            .text_align(TextAlign::End)
                            .color(value),
                    );
                });
            }
        })
    }
}
