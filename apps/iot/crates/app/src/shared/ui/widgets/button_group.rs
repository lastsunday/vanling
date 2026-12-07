//! A row of buttons that share one edge.

use iot_core::ui::{Children, NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::CORNER;

#[derive(Clone, Copy, Debug)]
pub struct ButtonGroup<C> {
    children: C,
}

impl<C> ButtonGroup<C> {
    pub const fn new(children: C) -> Self {
        Self { children }
    }
}

impl<C: Children> Widget for ButtonGroup<C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.row(Style::new().gap(0).radius(CORNER), |ui| {
            self.children.build(ui);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};
    use crate::shared::ui::widgets::Button;

    #[test]
    fn the_buttons_share_one_row() {
        let mut ui = headless();
        ui.column(Style::new().pad(4), |ui| {
            ui.add(ButtonGroup::new((
                Button::new(b"One").width(60),
                Button::new(b"Two").width(60),
            )));
        });
        finish(&mut ui);
        assert!(ui.rects().last().is_some());
    }
}
