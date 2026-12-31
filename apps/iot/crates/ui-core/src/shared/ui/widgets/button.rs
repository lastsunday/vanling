//! A tappable label: filled, outlined or bare.

use crate::ui::panel::TOUCH_MIN;
use crate::ui::{Length, NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::{ButtonKind, Theme};

#[derive(Clone, Copy, Debug)]
pub struct Button<'a> {
    label: &'a [u8],
    kind: ButtonKind,
    state: State,
    width: i16,
    visual_height: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> Button<'a> {
    pub const fn new(label: &'a [u8]) -> Self {
        Self {
            label,
            kind: ButtonKind::Filled,
            state: State::NONE,
            width: 0,
            visual_height: 0,
            tag: 0,
            theme: None,
        }
    }

    pub const fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub const fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    /// Keeps the touch target at [`TOUCH_MIN`] while drawing a shorter face. Compact rows use
    /// this so a dense list reads as controls rather than a stack of full-height keys.
    pub const fn visual_height(mut self, height: i16) -> Self {
        self.visual_height = height;
        self
    }

    /// Marks the box so a page can find it in the laid-out declaration.
    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Button<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let fg = theme.on_button(ui, self.kind, self.state);
        let label = Style::new()
            .ellipsis()
            .color(fg)
            .text_align(TextAlign::Center)
            .font_size(Length::Px(12));
        if self.visual_height > 0 {
            let mut outer = Style::new()
                .height(TOUCH_MIN as i16)
                .center()
                .middle()
                .tag(self.tag);
            if self.width > 0 {
                outer = outer.width(self.width);
            }
            let mut face = theme
                .button(ui, self.kind, self.state)
                .height(self.visual_height);
            if self.width > 0 {
                face = face.width(self.width);
            }
            return ui.column(outer, |ui| {
                ui.column(face, |ui| {
                    ui.text(self.label, label);
                });
            });
        }
        let mut box_style = theme.button(ui, self.kind, self.state).tag(self.tag);
        if self.width > 0 {
            box_style = box_style.width(self.width);
        }
        ui.column(box_style, |ui| {
            ui.text(self.label, label);
        })
    }
}
