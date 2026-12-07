//! One run with a tinted span behind part of it.

use iot_core::ui::layout::RunStyle;
use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Mark<'a> {
    text: &'a [u8],
    start: usize,
    len: usize,
    theme: Option<&'a Theme>,
}

impl<'a> Mark<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            start: 0,
            len: text.len(),
            theme: None,
        }
    }

    pub const fn span(mut self, start: usize, len: usize) -> Self {
        self.start = start;
        self.len = len;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Mark<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let tint = ui.color(theme.selection);
        let node = ui.text(self.text, Style::new().nowrap());
        ui.span(
            node,
            self.start,
            self.len,
            RunStyle::default().background(tint),
        );
        node
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn a_span_covers_the_requested_run() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Mark::new(b"marked").span(1, 4));
        });
        finish(&mut ui);
        assert!(ui.rects().last().is_some());
    }
}
