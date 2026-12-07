//! A page strip: previous, the pages, next.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Pagination<'a> {
    page: u8,
    pages: u8,
    prev: u16,
    next: u16,
    tags: &'a [u16],
    labels: &'a [&'a [u8]],
    theme: Option<&'a Theme>,
}

impl<'a> Pagination<'a> {
    pub const fn new(
        page: u8,
        pages: u8,
        prev: u16,
        next: u16,
        tags: &'a [u16],
        labels: &'a [&'a [u8]],
    ) -> Self {
        Self {
            page,
            pages,
            prev,
            next,
            tags,
            labels,
            theme: None,
        }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Pagination<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        let paper = ui.color(theme.selection);
        let ground = ui.color(theme.ground);
        let cell = Style::new()
            .grow(1)
            .basis(0)
            .height(TOUCH_MIN as i16)
            .center()
            .nowrap()
            .text_align(TextAlign::Center);
        ui.row(Style::new().stretch(), |ui| {
            let back = if self.page > 0 { self.prev } else { 0 };
            ui.text(
                b"<",
                cell.tag(back).color(if back == 0 { muted } else { fg }),
            );
            for (index, label) in self.labels.iter().copied().enumerate() {
                let page = index as u8;
                let on = page == self.page;
                let tag = self.tags.get(index).copied().unwrap_or(0);
                ui.text(
                    label,
                    cell.tag(if page < self.pages { tag } else { 0 })
                        .background(if on { paper } else { ground })
                        .color(if on { fg } else { muted }),
                );
            }
            let ahead = if self.page + 1 < self.pages {
                self.next
            } else {
                0
            };
            ui.text(
                b">",
                cell.tag(ahead).color(if ahead == 0 { muted } else { fg }),
            );
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn the_strip_stays_one_row() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(Pagination::new(
                1,
                3,
                10,
                11,
                &[12, 13, 14],
                &[&b"1"[..], b"2", b"3"],
            ));
        });
        finish(&mut ui);
        let rect = ui.rects().last().expect("the strip is the last box");
        assert_eq!(rect.h, TOUCH_MIN as i32);
    }
}
