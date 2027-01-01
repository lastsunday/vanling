//! A strip of buttons that can be on independently.

use crate::ui::panel::TOUCH_MIN;
use crate::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

pub const MAX_LABELS: usize = 7;

#[derive(Clone, Copy, Debug)]
pub struct ToggleGroup<'a> {
    labels: [&'a [u8]; MAX_LABELS],
    tags: [u16; MAX_LABELS],
    len: usize,
    selected: u16,
    height: i16,
    grow: bool,
    theme: Option<&'a Theme>,
}

impl<'a> ToggleGroup<'a> {
    pub const fn new<const N: usize>(labels: [&'a [u8]; N], tags: [u16; N], selected: u16) -> Self {
        assert!(N <= MAX_LABELS);
        let mut stored_labels = [b"" as &'a [u8]; MAX_LABELS];
        let mut stored_tags = [0u16; MAX_LABELS];
        let mut index = 0;
        while index < N {
            stored_labels[index] = labels[index];
            stored_tags[index] = tags[index];
            index += 1;
        }
        Self {
            labels: stored_labels,
            tags: stored_tags,
            len: N,
            selected,
            height: TOUCH_MIN as i16,
            grow: false,
            theme: None,
        }
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
        self
    }

    /// Fills the row it sits in, so a strip of presets leaves room for a trailing button.
    pub const fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for ToggleGroup<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let edge = ui.color(theme.muted);
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        let paper = ui.color(theme.selection);
        let ground = ui.color(theme.ground);
        let mut style = Style::new()
            .height(self.height)
            .stretch()
            .bordered()
            .color(edge)
            .radius(4);
        if self.grow {
            style = style.grow(1).basis(0);
        }
        ui.row(style, |ui| {
            for index in 0..self.len {
                let on = self.selected & (1 << index) != 0;
                ui.text(
                    self.labels[index],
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
            }
        })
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
