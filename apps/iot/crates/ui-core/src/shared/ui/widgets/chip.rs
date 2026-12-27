//! A rounded tag, optionally selected.

use crate::ui::{Length, NodeId, SemanticKind, SemanticMark, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, Theme};

#[derive(Clone, Copy, Debug)]
pub struct Chip<'a> {
    text: &'a [u8],
    selected: bool,
    width: i16,
    height: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> Chip<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            selected: false,
            width: 0,
            height: 0,
            tag: 0,
            theme: None,
        }
    }

    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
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

impl Widget for Chip<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let edge = if self.selected {
            theme.accent
        } else {
            theme.muted
        };
        let edge = ui.color(edge);
        let mut box_style = Style::new()
            .radius(CORNER)
            .pad(3)
            .center()
            .bordered()
            .color(edge)
            .tag(self.tag);
        if self.width > 0 {
            box_style = box_style.width(self.width);
        }
        if self.height > 0 {
            box_style = box_style.height(self.height);
        }
        if self.selected {
            let paper = ui.color(theme.selection);
            box_style = box_style.background(paper);
        }
        let fg = ui.color(theme.foreground);
        let label = Style::new()
            .nowrap()
            .color(fg)
            .text_align(TextAlign::Center)
            .font_size(Length::Px(12));
        let id = ui.column(box_style, |ui| {
            ui.text(self.text, label);
        });
        ui.mark_semantic(
            id,
            SemanticMark::new(SemanticKind::Chip).selected(self.selected),
        );
        id
    }
}
