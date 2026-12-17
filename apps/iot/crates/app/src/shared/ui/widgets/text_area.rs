//! A bordered box of lines: the multi-line sibling of the single-line field.

use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, Theme};

#[derive(Clone, Copy, Debug)]
pub struct TextArea<'a> {
    text: &'a [u8],
    rows: u8,
    width: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> TextArea<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            rows: 4,
            width: 0,
            tag: 0,
            theme: None,
        }
    }

    pub const fn rows(mut self, rows: u8) -> Self {
        self.rows = rows;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for TextArea<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        let edge = ui.color(theme.muted);
        let mut style = Style::new()
            .pad(4)
            .gap(1)
            .radius(CORNER)
            .bordered()
            .color(edge);
        if self.width > 0 {
            style = style.width(self.width);
        }
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        let rows = self.rows.max(1);
        let mut rest = self.text;
        ui.column(style, |ui| {
            for _ in 0..rows {
                let (line, next) = split(rest);
                rest = next;
                ui.text(
                    if line.is_empty() { b" " } else { line },
                    Style::new().nowrap().color(fg),
                );
            }
        })
    }
}

fn split(run: &[u8]) -> (&[u8], &[u8]) {
    match run.iter().position(|byte| *byte == b'\n') {
        Some(at) => (&run[..at], &run[at + 1..]),
        None => (run, &[]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};
    use iot_core::ui::panel::LINE;

    #[test]
    fn every_row_is_a_line_even_when_the_run_is_short() {
        let mut ui = headless();
        let id = {
            let mut id = None;
            ui.column(Style::new().pad(4), |ui| {
                id = Some(ui.add(TextArea::new(b"one\ntwo").rows(4).width(140)));
            });
            id.expect("the area was declared")
        };
        finish(&mut ui);
        let rect = ui.rect(id);
        assert!(rect.h >= i32::from(LINE as i16) * 4);
    }

    #[test]
    fn a_line_breaks_on_the_newline() {
        assert_eq!(split(b"a\nb"), (&b"a"[..], &b"b"[..]));
        assert_eq!(split(b"a"), (&b"a"[..], &b""[..]));
    }
}
