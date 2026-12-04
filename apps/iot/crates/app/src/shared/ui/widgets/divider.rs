//! A one-pixel rule between blocks.

use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Divider {
    width: i16,
    theme: Option<&'static Theme>,
}

impl Divider {
    pub const fn new() -> Self {
        Self {
            width: 0,
            theme: None,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl Default for Divider {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for Divider {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let width = if self.width > 0 {
            self.width
        } else {
            ui.width() as i16
        };
        let fg = ui.color(theme.muted);
        ui.node(Style::new().width(width).height(1).background(fg))
    }
}
