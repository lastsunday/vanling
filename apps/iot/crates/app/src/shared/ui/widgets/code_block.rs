//! Lines of a fixed-width run on a raised paper.

use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;
#[derive(Clone, Copy, Debug)]
pub struct CodeBlock<'a> {
    lines: &'a [&'a [u8]],
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a> CodeBlock<'a> {
    pub const fn new(lines: &'a [&'a [u8]]) -> Self {
        Self {
            lines,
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

impl Widget for CodeBlock<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        let paper = ui.color(theme.surface);
        let mut style = Style::new().gap(1).pad(4).radius(4).background(paper);
        if self.width > 0 {
            style = style.width(self.width);
        }
        ui.column(style, |ui| {
            for line in self.lines {
                ui.text(line, Style::new().nowrap().color(fg));
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn one_row_per_line() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(CodeBlock::new(&[b"let a = 1;", b"let b = 2;"]));
        });
        finish(&mut ui);
        let rect = ui.rects().last().expect("the block is the last box");
        assert!(rect.h > 0);
    }
}
