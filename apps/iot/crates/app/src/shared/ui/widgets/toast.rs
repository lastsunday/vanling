//! A short notice over the page: a raised paper with a tone-coloured edge and one optional
//! action.

use iot_core::ui::panel::{MARGIN, TOUCH_MIN};
use iot_core::ui::{NodeId, Style, TextAlign, Ui, Widget};

use crate::shared::ui::foundation::theme::{CORNER, Theme};

/// The notice's layer: over the page, under nothing the page draws.
pub const Z: u8 = 30;

const BOTTOM: i16 = MARGIN as i16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Info,
    Success,
    Warn,
    Error,
}

#[derive(Clone, Copy, Debug)]
pub struct Toast<'a> {
    text: &'a [u8],
    action: Option<(&'a [u8], u16)>,
    tone: Tone,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> Toast<'a> {
    pub const fn new(text: &'a [u8]) -> Self {
        Self {
            text,
            action: None,
            tone: Tone::Info,
            tag: 0,
            theme: None,
        }
    }

    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub const fn action(mut self, label: &'a [u8], tag: u16) -> Self {
        self.action = if label.is_empty() {
            None
        } else {
            Some((label, tag))
        };
        self
    }

    /// The tag the whole box answers: a tap on the notice takes it down.
    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for Toast<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let tone = match self.tone {
            Tone::Info => theme.accent,
            Tone::Success => theme.success,
            Tone::Warn => theme.warning,
            Tone::Error => theme.danger,
        };
        let paper = ui.color(theme.surface);
        let ink = ui.color(theme.foreground);
        let tone = ui.color(tone);
        let width = (ui.viewport().width as i16 - 2 * MARGIN as i16).max(0);
        let style = Style::new()
            .absolute()
            .left(MARGIN as i16)
            .bottom(BOTTOM)
            .width(width)
            .radius(CORNER)
            .pad(4)
            .background(paper)
            .bordered()
            .color(tone)
            .tag(self.tag)
            .z_index(Z);
        match self.action {
            Some((label, tag)) => ui.row(style.middle().between().gap(4), |ui| {
                ui.text(self.text, Style::new().nowrap().color(ink));
                ui.text(
                    label,
                    Style::new()
                        .width(TOUCH_MIN as i16)
                        .height(TOUCH_MIN as i16 - 8)
                        .center()
                        .nowrap()
                        .text_align(TextAlign::Center)
                        .color(tone)
                        .tag(tag),
                );
            }),
            None => ui.row(style.middle(), |ui| {
                ui.text(self.text, Style::new().nowrap().color(ink));
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use iot_core::light::rgb565;
    use iot_core::ui::panel::PANEL_COLUMNS;
    use iot_core::ui::{BoxConstraints, Canvas, Color, PX, PaintScreen, Rect};

    const W: usize = PANEL_COLUMNS;
    const H: usize = 60;

    fn tone_color(tone: Tone) -> Color {
        let theme = Theme::PANEL;
        match tone {
            Tone::Info => theme.accent,
            Tone::Success => theme.success,
            Tone::Warn => theme.warning,
            Tone::Error => theme.danger,
        }
    }

    fn render(tone: Tone) -> (Vec<u8>, Rect) {
        let mut frame = [0u8; W * H * 2];
        let mut canvas = Canvas::new(&mut frame, W, H, None);
        let mut ui = Ui::new(&mut canvas, PaintScreen::default());
        ui.add(Toast::new(b"SAVED").tone(tone).tag(1));
        // A flex parent places its out-of-flow children only beside one that flows.
        ui.node(Style::new().width(1).height(1));
        ui.paint(BoxConstraints::tight(W as i32 * PX, H as i32 * PX));
        let rect = ui.geometry().rect(1).expect("the notice is laid out");
        let frame = ui
            .into_canvas()
            .expect("a canvas was handed in")
            .frame()
            .to_vec();
        (frame, rect)
    }

    fn pixel(frame: &[u8], x: i32, y: i32) -> u16 {
        let at = (y as usize * W + x as usize) * 2;
        u16::from_be_bytes([frame[at], frame[at + 1]])
    }

    #[test]
    fn every_tone_wears_the_surface_and_its_own_edge() {
        let paper = rgb565(Theme::PANEL.surface.rgb888());
        let mut edges = Vec::new();
        for tone in [Tone::Info, Tone::Success, Tone::Warn, Tone::Error] {
            let (frame, rect) = render(tone);
            let edge = rgb565(tone_color(tone).rgb888());
            assert_eq!(
                pixel(&frame, rect.right() - 3, rect.y + rect.h / 2),
                paper,
                "{tone:?} keeps the raised paper"
            );
            assert_eq!(
                pixel(&frame, rect.x + rect.w / 2, rect.y),
                edge,
                "{tone:?} draws its edge"
            );
            edges.push(edge);
        }
        edges.sort_unstable();
        edges.dedup();
        assert_eq!(edges.len(), 4, "the four tones are four edges");
    }
}
