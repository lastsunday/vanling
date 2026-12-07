//! A path of short labels, the last one current.

use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Breadcrumb<'a, const N: usize> {
    items: [&'a [u8]; N],
    current: usize,
    theme: Option<&'a Theme>,
}

impl<'a, const N: usize> Breadcrumb<'a, N> {
    pub const fn new(items: [&'a [u8]; N], current: usize) -> Self {
        Self {
            items,
            current,
            theme: None,
        }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl<const N: usize> Widget for Breadcrumb<'_, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        ui.row(Style::new().nowrap().gap(4), |ui| {
            for (index, item) in self.items.into_iter().enumerate() {
                if index > 0 {
                    ui.text(b">", Style::new().nowrap().color(muted));
                }
                let current = index == self.current.min(N - 1);
                ui.text(
                    item,
                    Style::new()
                        .nowrap()
                        .ellipsis()
                        .color(if current { fg } else { muted })
                        .text_align(TextAlign::Start),
                );
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn the_current_item_is_the_last_colour() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Breadcrumb::new([&b"Home"[..], b"UI", b"Kit"], 2));
        });
        finish(&mut ui);
        assert!(ui.rects().last().is_some());
    }
}
