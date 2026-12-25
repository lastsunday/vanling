//! Two knobs on one track: the low and high ends of a range.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::controller::{Controller, EventResult};
use crate::shared::ui::widgets::slider::{KNOB, pct_at};

/// The pair a finger moves: the nearer end follows the point, and the ends never cross.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeState {
    low: u8,
    high: u8,
    tag: u16,
}

impl RangeState {
    pub const fn new(low: u8, high: u8, tag: u16) -> Self {
        Self {
            low: if low < high { low } else { high },
            high: if low < high { high } else { low },
            tag,
        }
    }

    pub const fn low(&self) -> u8 {
        self.low
    }

    pub const fn high(&self) -> u8 {
        self.high
    }
}

impl Controller for RangeState {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        if let GestureIntent::Slide { tag, x, rect, .. } = *intent
            && tag == self.tag
        {
            let point = pct_at(rect, i32::from(x));
            if point.abs_diff(self.low) <= point.abs_diff(self.high) {
                self.low = point.min(self.high);
            } else {
                self.high = point.max(self.low);
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RangeSlider {
    low: u8,
    high: u8,
    width: i16,
    state: State,
    tag: u16,
}

impl RangeSlider {
    pub const fn new(low: u8, high: u8) -> Self {
        Self {
            low,
            high,
            width: 0,
            state: State::NONE,
            tag: 0,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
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

impl Widget for RangeSlider {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = Theme::of(ui.screen().theme);
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let travel = (width - KNOB).max(1);
        let at = |value: u8| (i32::from(travel) * i32::from(value.min(100)) / 100) as i16;
        let (low, high) = (at(self.low.min(self.high)), at(self.high));
        let track = ui.color(theme.muted);
        let fill = ui.color(if self.state.has(State::DISABLED) {
            theme.muted
        } else {
            theme.accent
        });
        let knob = ui.color(theme.accent);
        let top = (TOUCH_MIN as i16 - 20) / 2;
        ui.stack(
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
                        .left(low)
                        .top(top + 9)
                        .width((high - low).max(0))
                        .height(2)
                        .background(fill),
                );
                ui.node(
                    Style::new()
                        .absolute()
                        .left(low)
                        .top(top + 2)
                        .size(KNOB, 16)
                        .background(knob),
                );
                ui.node(
                    Style::new()
                        .absolute()
                        .left(high)
                        .top(top + 2)
                        .size(KNOB, 16)
                        .background(knob),
                );
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};
    use iot_core::ui::Rect;

    #[test]
    fn a_slide_moves_the_nearer_end_and_keeps_the_order() {
        let mut state = RangeState::new(20, 80, 1);
        let rect = Rect::new(0, 0, 100, 44);
        let intent = GestureIntent::Slide {
            id: 0,
            tag: 1,
            x: 10,
            dx: 0,
            rect,
        };
        assert_eq!(state.handle_event(&intent), EventResult::Handled);
        assert!(state.low() <= state.high());
        let far = GestureIntent::Slide {
            id: 0,
            tag: 1,
            x: 90,
            dx: 0,
            rect,
        };
        state.handle_event(&far);
        assert!(state.low() <= state.high());
    }

    #[test]
    fn the_track_is_a_touch_target() {
        let mut ui = headless();
        RangeSlider::new(20, 80).width(100).tag(1).build(&mut ui);
        finish(&mut ui);
        let rect = ui.geometry().rect(1).expect("the track was laid out");
        assert_eq!(rect.w, 100);
        assert_eq!(rect.h, i32::from(TOUCH_MIN as i16));
    }
}
