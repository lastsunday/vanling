//! A track and a knob the page places by value.

use crate::ui::panel::TOUCH_MIN;
use crate::ui::{NodeId, Rect, SemanticKind, SemanticMark, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::controller::{Controller, EventResult};

pub const KNOB: i16 = 8;

/// The travel a finger at `x` covers on `track`, in whole percent. The knob's centre follows
/// the finger, so either half of the first and last knob still reads 0 and 100.
pub fn pct_at(track: Rect, x: i32) -> u8 {
    let travel = (track.w - i32::from(KNOB)).max(1);
    let local = (x - track.x - i32::from(KNOB) / 2).clamp(0, travel);
    u8::try_from(local * 100 / travel).unwrap_or(100)
}

/// The value a finger slid into the track, and the tag that track answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliderState {
    value: u8,
    tag: u16,
}

impl SliderState {
    pub const fn new(value: u8, tag: u16) -> Self {
        Self { value, tag }
    }

    pub const fn value(&self) -> u8 {
        self.value
    }

    pub fn set_value(&mut self, value: i32) {
        self.value = value.clamp(0, 100) as u8;
    }
}

impl Controller for SliderState {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        if let GestureIntent::Slide { tag, x, rect, .. } = *intent
            && tag == self.tag
        {
            self.value = pct_at(rect, i32::from(x));
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Slider {
    value: u8,
    width: i16,
    width_from: Option<fn(i16) -> i16>,
    state: State,
    tag: u16,
}

impl Slider {
    pub const fn new(value: u8) -> Self {
        Self {
            value,
            width: 0,
            width_from: None,
            state: State::NONE,
            tag: 0,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    /// Sets the width from the current content width.
    pub const fn width_from(mut self, width: fn(i16) -> i16) -> Self {
        self.width_from = Some(width);
        self
    }

    pub const fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Slider {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = Theme::of(ui.screen().theme);
        let width = if let Some(width) = self.width_from {
            width(ui.content_width() as i16).max(0)
        } else if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let travel = (width - KNOB).max(1);
        let left = (i32::from(travel) * i32::from(self.value.min(100)) / 100) as i16;
        let track = ui.color(theme.muted);
        let knob = ui.color(if self.state.has(State::DISABLED) {
            theme.muted
        } else if self.state.has(State::PRESSED) {
            theme.accent_pressed
        } else {
            theme.accent
        });
        let top = (TOUCH_MIN as i16 - 20) / 2;
        let id = ui.stack(
            Style::new()
                .width(width)
                .height(TOUCH_MIN as i16)
                .tag(self.tag)
                .slide(),
            |ui| {
                ui.node(
                    Style::new()
                        .absolute()
                        .left(0)
                        .top(top + 9)
                        .width(width)
                        .height(2)
                        .background(track),
                );
                ui.node(
                    Style::new()
                        .absolute()
                        .left(left)
                        .top(top + 2)
                        .size(KNOB, 16)
                        .background(knob),
                );
            },
        );
        ui.mark_semantic(
            id,
            SemanticMark::new(SemanticKind::Slider)
                .value(i32::from(self.value.min(100)))
                .pressed(self.state.has(State::PRESSED))
                .disabled(self.state.has(State::DISABLED)),
        );
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn a_slider_answers_the_full_touch_height() {
        let mut ui = headless();
        Slider::new(50).width(100).tag(1).build(&mut ui);
        finish(&mut ui);
        let rect = ui.geometry().rect(1).expect("the slider was laid out");
        assert_eq!(rect.w, 100);
        assert_eq!(rect.h, i32::from(TOUCH_MIN as i16));
    }
}
