//! Three grey bars standing in for content that has not arrived.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

/// How much of the box each bar takes, in percent.
const SHARE: [i16; 3] = [100, 72, 48];

/// A bar is a line of text tall, and three of them with their gaps fill one touch target.
const BAR: i16 = 12;
const GAP: i16 = 4;

const _: () = assert!(3 * BAR + 2 * GAP == TOUCH_MIN as i16);

#[derive(Clone, Copy, Debug)]
pub struct Skeleton {
    width: i16,
    theme: Option<&'static Theme>,
}

impl Skeleton {
    pub const fn new(width: i16) -> Self {
        Self { width, theme: None }
    }
}

impl Widget for Skeleton {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let paper = ui.color(theme.muted);
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        ui.column(Style::new().gap(GAP), |ui| {
            for share in SHARE {
                ui.node(
                    Style::new()
                        .height(BAR)
                        .width((i32::from(width) * i32::from(share) / 100) as i16)
                        .radius((BAR / 2) as u8)
                        .background(paper),
                );
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};
    use crate::shared::ui::layout::page::TOUCH;

    #[test]
    fn the_bars_fill_one_touch_target() {
        let mut ui = headless();
        ui.column(Style::new().tag(1), |ui| {
            ui.add(Skeleton::new(100));
        });
        finish(&mut ui);
        let rect = ui.geometry().rect(1).expect("the placeholder is laid out");
        assert_eq!(rect.h, i32::from(TOUCH), "the bars leave no empty box");
    }
}
