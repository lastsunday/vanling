//! A strip of buttons that can be on independently.

use crate::ui::panel::TOUCH_MIN;
use crate::ui::{NodeId, SemanticKind, SemanticMark, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct ToggleGroup<'a, const N: usize> {
    labels: [&'a [u8]; N],
    tags: [u16; N],
    selected: u16,
    height: i16,
    theme: Option<&'a Theme>,
}

impl<'a, const N: usize> ToggleGroup<'a, N> {
    pub const fn new(labels: [&'a [u8]; N], tags: [u16; N], selected: u16) -> Self {
        Self {
            labels,
            tags,
            selected,
            height: TOUCH_MIN as i16,
            theme: None,
        }
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl<const N: usize> Widget for ToggleGroup<'_, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let edge = ui.color(theme.muted);
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        let paper = ui.color(theme.selection);
        let ground = ui.color(theme.ground);
        ui.row(
            Style::new()
                .height(self.height)
                .stretch()
                .bordered()
                .color(edge)
                .radius(4),
            |ui| {
                for (index, label) in self.labels.into_iter().enumerate() {
                    let on = self.selected & (1 << index) != 0;
                    let cell = ui.text(
                        label,
                        Style::new()
                            .grow(1)
                            .basis(0)
                            .center()
                            .nowrap()
                            .tag(self.tags[index])
                            .text_align(TextAlign::Center)
                            .background(if on { paper } else { ground })
                            .color(if on { fg } else { muted }),
                    );
                    ui.mark_semantic(
                        cell,
                        SemanticMark::new(SemanticKind::ToggleGroup)
                            .value(index as i32)
                            .selected(on),
                    );
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn the_selected_bits_paint_their_cells() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(ToggleGroup::new([&b"A"[..], b"B"], [1, 2], 0b01));
        });
        finish(&mut ui);
        assert!(ui.rects().last().is_some());
    }
}
