//! A line-oriented Markdown subset: headings, bullets, quotes, fenced code, and paragraphs.

use iot_core::ui::{Length, NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

use super::{Blockquote, Divider};

#[derive(Clone, Copy, Debug)]
pub struct Markdown<'a> {
    source: &'a [u8],
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a> Markdown<'a> {
    pub const fn new(source: &'a [u8]) -> Self {
        Self {
            source,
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

impl Widget for Markdown<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        let paper = ui.color(theme.surface);
        let mut style = Style::new().gap(2);
        if self.width > 0 {
            style = style.width(self.width);
        }
        let mut fenced = false;
        ui.column(style, |ui| {
            for raw in self.source.split(|byte| *byte == b'\n') {
                let line = trim(raw);
                if line.is_empty() {
                    ui.node(Style::new().height(2));
                    continue;
                }
                if line.starts_with(b"```") {
                    fenced = !fenced;
                    ui.add(Divider::new().width(self.width));
                    continue;
                }
                if fenced {
                    ui.text(
                        line,
                        Style::new().nowrap().pad(3).background(paper).color(fg),
                    );
                    continue;
                }
                if let Some(rest) = line.strip_prefix(b"# ") {
                    ui.text(rest, Style::new().font_size(Length::Px(16)).color(fg));
                } else if let Some(rest) = line.strip_prefix(b"## ") {
                    ui.text(rest, Style::new().font_size(Length::Px(14)).color(fg));
                } else if let Some(rest) = line.strip_prefix(b"> ") {
                    ui.add(Blockquote::new(rest).theme(theme));
                } else if let Some(rest) = line.strip_prefix(b"- ") {
                    ui.row(Style::new().gap(4), |ui| {
                        ui.text(b"-", Style::new().nowrap().color(muted));
                        ui.text(rest, Style::new().grow(1).basis(0).color(fg));
                    });
                } else {
                    ui.text(line, Style::new().color(fg));
                }
            }
        })
    }
}

fn trim(line: &[u8]) -> &[u8] {
    let mut end = line.len();
    while end > 0 && matches!(line[end - 1], b' ' | b'\t' | b'\r') {
        end -= 1;
    }
    &line[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn every_line_becomes_at_least_one_box() {
        let source = b"# Title\n\n- one\n> quote\n```\ncode\n```\nbody";
        let mut ui = headless();
        let id = Markdown::new(source).width(160).build(&mut ui);
        finish(&mut ui);
        assert!(ui.rect(id).h > 0);
        assert!(ui.node_count() > 6);
    }

    #[test]
    fn a_fence_swallows_its_markers() {
        let source = b"```\nlet a = 1;\n```";
        let mut ui = headless();
        Markdown::new(source).width(160).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.text_bytes(), 10);
    }
}
