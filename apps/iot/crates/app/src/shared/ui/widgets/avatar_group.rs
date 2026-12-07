//! A row of avatars with a count for the ones that did not fit.

use iot_core::ui::text::Fmt;
use iot_core::ui::{NodeId, Rect, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::widgets::Avatar;

const SIZE: i16 = 24;
const OVERLAP: i16 = 8;

#[derive(Clone, Copy, Debug)]
pub struct AvatarGroup<'a, const N: usize> {
    labels: [&'a [u8]; N],
    max: u8,
    theme: Option<&'a Theme>,
}

impl<'a, const N: usize> AvatarGroup<'a, N> {
    pub const fn new(labels: [&'a [u8]; N], max: u8) -> Self {
        Self {
            labels,
            max,
            theme: None,
        }
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl<const N: usize> Widget for AvatarGroup<'_, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let total = N.min(self.labels.len());
        let shown = usize::from(self.max).clamp(1, total.max(1));
        let overflow = total > shown;
        let slots = shown + usize::from(overflow);
        let step = SIZE - OVERLAP;
        let width = SIZE + (slots as i16 - 1) * step;
        let paper = ui.color(theme.selection);
        let fg = ui.color(theme.foreground);
        ui.stack(Style::new().width(width).height(SIZE), |ui| {
            for (index, label) in self.labels[..shown].iter().enumerate() {
                let x = index as i16 * step;
                ui.column(
                    Style::new().at(Rect::new(i32::from(x), 0, SIZE.into(), SIZE.into())),
                    |ui| {
                        ui.add(Avatar::new(label).theme(theme));
                    },
                );
            }
            if overflow {
                let x = shown as i16 * step;
                let more = count(total - shown);
                ui.text(
                    more.as_ref(),
                    Style::new()
                        .at(Rect::new(i32::from(x), 0, SIZE.into(), SIZE.into()))
                        .size(SIZE, SIZE)
                        .radius((SIZE / 2) as u8)
                        .background(paper)
                        .color(fg)
                        .text_align(TextAlign::Center)
                        .nowrap(),
                );
            }
        })
    }
}

fn count(value: usize) -> Fmt<4> {
    let mut buf = [b'0'; 4];
    buf[0] = b'+';
    let mut at = 1;
    if value >= 10 {
        buf[at] = b'0' + (value / 10) as u8;
        at += 1;
    }
    buf[at] = b'0' + (value % 10) as u8;
    at += 1;
    Fmt::from_run(&buf[..at])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn the_overflow_chip_follows_the_avatars() {
        let mut ui = headless();
        let id = {
            let mut id = None;
            ui.column(Style::new().pad(4), |ui| {
                id = Some(ui.add(AvatarGroup::new([&b"A"[..], b"B", b"C"], 2)));
            });
            id.expect("the group was declared")
        };
        finish(&mut ui);
        let rect = ui.rect(id);
        assert_eq!(rect.w, i32::from(SIZE + 2 * (SIZE - OVERLAP)));
    }
}
