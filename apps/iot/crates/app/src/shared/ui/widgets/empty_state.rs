//! What a box says when it has nothing to show, or the load failed.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Empty,
    Error,
    Success,
    Warning,
}

#[derive(Clone, Copy, Debug)]
pub struct EmptyState<'a> {
    title: &'a [u8],
    hint: &'a [u8],
    tone: Tone,
    action: Option<(&'a [u8], u16)>,
    width: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> EmptyState<'a> {
    pub const fn new(title: &'a [u8], hint: &'a [u8]) -> Self {
        Self {
            title,
            hint,
            tone: Tone::Empty,
            action: None,
            width: 0,
            tag: 0,
            theme: None,
        }
    }

    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub const fn action(mut self, label: &'a [u8], tag: u16) -> Self {
        self.action = Some((label, tag));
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

impl Widget for EmptyState<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let mark: &[u8] = match self.tone {
            Tone::Empty => b"[]",
            Tone::Error => b"!!",
            Tone::Success => b"OK",
            Tone::Warning => b"!?",
        };
        let paper = match self.tone {
            Tone::Empty => theme.muted,
            Tone::Error => theme.danger,
            Tone::Success => theme.accent,
            Tone::Warning => theme.accent_pressed,
        };
        let paper = ui.color(paper);
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        let accent = ui.color(theme.accent);
        let mut style = Style::new().gap(2).center().tag(self.tag);
        if self.width > 0 {
            style = style.width(self.width);
        }
        ui.column(style, |ui| {
            ui.text(
                mark,
                Style::new()
                    .nowrap()
                    .color(paper)
                    .text_align(TextAlign::Center),
            );
            ui.text(
                self.title,
                Style::new()
                    .ellipsis()
                    .color(fg)
                    .text_align(TextAlign::Center),
            );
            ui.text(
                self.hint,
                Style::new()
                    .ellipsis()
                    .color(muted)
                    .text_align(TextAlign::Center),
            );
            if let Some((label, tag)) = self.action {
                ui.text(
                    label,
                    Style::new()
                        .height(TOUCH_MIN as i16)
                        .center()
                        .nowrap()
                        .color(accent)
                        .text_align(TextAlign::Center)
                        .tag(tag),
                );
            }
        })
    }
}
