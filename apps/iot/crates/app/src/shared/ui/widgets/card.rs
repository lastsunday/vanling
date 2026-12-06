//! A raised box: surface paper, one border, an optional title.

use iot_core::ui::{Children, NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, Theme};

pub struct Card<'a, C> {
    title: &'a [u8],
    children: C,
    width: i16,
    theme: Option<&'a Theme>,
}

impl<'a, C> Card<'a, C> {
    pub const fn new(title: &'a [u8], children: C) -> Self {
        Self {
            title,
            children,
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

impl<C: Children> Widget for Card<'_, C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let paper = ui.color(theme.surface);
        let edge = ui.color(theme.muted);
        let fg = ui.color(theme.foreground);
        let mut style = Style::new()
            .gap(4)
            .pad(6)
            .radius(CORNER)
            .bordered()
            .color(edge)
            .background(paper);
        if self.width > 0 {
            style = style.width(self.width);
        }
        ui.column(style, |ui| {
            ui.text(self.title, Style::new().nowrap().color(fg));
            self.children.build(ui);
        })
    }
}
