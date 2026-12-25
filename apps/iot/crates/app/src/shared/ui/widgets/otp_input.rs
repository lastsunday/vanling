//! A row of single-character cells: one code, one box per digit.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, Theme};

/// The horizontal breathing room between cells.
const GAP: i16 = 4;

#[derive(Clone, Copy, Debug)]
pub struct OtpInput<'a, const N: usize> {
    digits: [u8; N],
    focus: usize,
    tags: [u16; N],
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a, const N: usize> OtpInput<'a, N> {
    pub const fn new(digits: [u8; N]) -> Self {
        Self {
            digits,
            focus: N,
            tags: [0; N],
            width: 0,
            theme: None,
        }
    }

    /// The cell the caret sits in; `N` leaves every cell unfocused.
    pub const fn focus(mut self, focus: usize) -> Self {
        self.focus = focus;
        self
    }

    pub const fn tags(mut self, tags: [u16; N]) -> Self {
        self.tags = tags;
        self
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

impl<const N: usize> Widget for OtpInput<'_, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let cells = N.max(1) as i16;
        let cell = ((width - GAP * (cells - 1)) / cells).max(1);
        let edge = ui.color(theme.muted);
        let focus_edge = ui.color(theme.accent);
        let fg = ui.color(theme.foreground);
        let paper = ui.color(theme.surface);
        ui.row(Style::new().gap(GAP), |ui| {
            for (index, digit) in self.digits.iter().copied().enumerate() {
                let mut style = Style::new()
                    .width(cell)
                    .height(TOUCH_MIN as i16)
                    .center()
                    .nowrap()
                    .text_align(TextAlign::Center)
                    .radius(CORNER)
                    .bordered()
                    .background(paper)
                    .color(if index == self.focus { focus_edge } else { fg });
                if self.tags[index] != 0 {
                    style = style.tag(self.tags[index]);
                }
                let run = if digit == 0 { b" " } else { &[digit][..] };
                ui.text(run, style);
                let _ = edge;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn one_box_per_digit() {
        let mut ui = headless();
        OtpInput::new([b'1', 0, b'3', 0]).width(200).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 6);
    }

    #[test]
    fn a_digit_box_is_a_touch_target() {
        let mut ui = headless();
        OtpInput::new([b'1', 0]).width(100).build(&mut ui);
        finish(&mut ui);
        let rects: alloc::vec::Vec<_> = ui.rects().collect();
        let box_ = rects.last().expect("the last cell");
        assert_eq!(box_.h, i32::from(TOUCH_MIN as i16));
    }
}
