//! A field with a list of choices under it; the page holds the query and which row is picked.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, FIELD_PAD, Theme};

#[derive(Clone, Copy, Debug)]
pub struct Combobox<'a, const N: usize> {
    query: &'a [u8],
    options: [&'a [u8]; N],
    tags: [u16; N],
    selected: Option<u8>,
    open: bool,
    width: i16,
    field_tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a, const N: usize> Combobox<'a, N> {
    pub const fn new(query: &'a [u8], options: [&'a [u8]; N]) -> Self {
        Self {
            query,
            options,
            tags: [0; N],
            selected: None,
            open: false,
            width: 0,
            field_tag: 0,
            theme: None,
        }
    }

    pub const fn tags(mut self, tags: [u16; N]) -> Self {
        self.tags = tags;
        self
    }

    pub const fn selected(mut self, row: Option<u8>) -> Self {
        self.selected = row;
        self
    }

    pub const fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn field_tag(mut self, tag: u16) -> Self {
        self.field_tag = tag;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl<const N: usize> Widget for Combobox<'_, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let edge = ui.color(theme.muted);
        let fg = ui.color(theme.foreground);
        let paper = ui.color(theme.surface);
        let picked = ui.color(theme.selection);
        let mut field = Style::new()
            .width(width)
            .height(TOUCH_MIN as i16)
            .pad(FIELD_PAD)
            .radius(CORNER)
            .bordered()
            .color(edge);
        if self.field_tag != 0 {
            field = field.tag(self.field_tag);
        }
        ui.column(Style::new().gap(1), |ui| {
            ui.row(field, |ui| {
                ui.text(self.query, Style::new().grow(1).basis(0).nowrap().color(fg));
                ui.text(
                    if self.open { b"-" } else { b"+" },
                    Style::new()
                        .width(TOUCH_MIN as i16 / 2)
                        .center()
                        .nowrap()
                        .text_align(TextAlign::Center)
                        .color(edge),
                );
            });
            if self.open {
                ui.column(
                    Style::new()
                        .width(width)
                        .gap(1)
                        .pad(2)
                        .radius(CORNER)
                        .bordered()
                        .background(paper),
                    |ui| {
                        for (index, option) in self.options.iter().copied().enumerate() {
                            let on = self.selected == Some(index as u8);
                            ui.text(
                                option,
                                Style::new()
                                    .height(TOUCH_MIN as i16)
                                    .nowrap()
                                    .pad(FIELD_PAD)
                                    .tag(self.tags[index])
                                    .background(if on { picked } else { paper })
                                    .color(fg),
                            );
                        }
                    },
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
    fn a_closed_box_is_one_field() {
        let mut ui = headless();
        Combobox::new(b"ty", [b"one", b"two"])
            .width(140)
            .build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 5);
    }

    #[test]
    fn an_open_box_lists_every_choice() {
        let mut ui = headless();
        Combobox::new(b"ty", [b"one", b"two"])
            .open(true)
            .width(140)
            .build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.node_count(), 8);
    }
}
