//! A field whose value is bullets until the caller reveals it.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Length, NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, FIELD_PAD, Theme};

/// The longest value the mask buffer holds; longer values truncate.
pub const MASKED: usize = 32;

#[derive(Clone, Copy, Debug)]
pub struct PasswordField<'a> {
    text: &'a [u8],
    masked: usize,
    reveal: bool,
    width: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> PasswordField<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            masked: text.len(),
            reveal: false,
            width: 0,
            tag: 0,
            theme: None,
        }
    }

    /// How many bullets to draw; the value may be longer than what the field shows.
    pub const fn masked(mut self, masked: usize) -> Self {
        self.masked = masked;
        self
    }

    pub const fn reveal(mut self, reveal: bool) -> Self {
        self.reveal = reveal;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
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

impl Widget for PasswordField<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let mut style = Style::new()
            .height(TOUCH_MIN as i16)
            .pad(FIELD_PAD)
            .radius(CORNER)
            .bordered()
            .nowrap()
            .color(ui.color(theme.foreground));
        if self.width > 0 {
            style = style.width(self.width);
        }
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        if self.reveal {
            return ui.text(self.text, style);
        }
        let run = [b'*'; MASKED];
        let count = self.masked.min(MASKED);
        ui.text(&run[..count], style.font_size(Length::Px(14)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn a_masked_field_draws_one_bullet_per_character() {
        let mut ui = headless();
        PasswordField::new(b"secret").width(120).build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.text_bytes(), 6);
    }

    #[test]
    fn a_revealed_field_draws_the_value() {
        let mut ui = headless();
        PasswordField::new(b"secret")
            .reveal(true)
            .width(120)
            .build(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.text_bytes(), 6);
    }
}
