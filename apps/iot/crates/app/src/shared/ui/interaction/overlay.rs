//! One overlay's latch and anchor: the trigger opens it at its bottom edge, the dismiss tag
//! closes it. The page keeps the picked value.

use crate::shared::intent::GestureIntent;
use crate::shared::ui::interaction::controller::{Controller, EventResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State {
    trigger: u16,
    dismiss: u16,
    open: bool,
    anchor: i16,
}

impl State {
    pub const fn new(trigger: u16, dismiss: u16) -> Self {
        Self {
            trigger,
            dismiss,
            open: false,
            anchor: 0,
        }
    }

    pub const fn open(&self) -> bool {
        self.open
    }

    pub const fn anchor(&self) -> i16 {
        self.anchor
    }

    pub fn close(&mut self) {
        self.open = false;
    }
}

impl Controller for State {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        let GestureIntent::Tap { tag, rect, .. } = *intent else {
            return EventResult::Ignored;
        };
        if tag == self.trigger {
            self.open = true;
            self.anchor = i16::try_from(rect.bottom()).unwrap_or(0);
            EventResult::Handled
        } else if self.open && tag == self.dismiss {
            self.open = false;
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn reset(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::Rect;

    fn tap(tag: u16, bottom: i32) -> GestureIntent {
        GestureIntent::Tap {
            id: 0,
            tag,
            value: 0,
            rect: Rect::new(0, bottom - 30, 10, 30),
        }
    }

    #[test]
    fn the_trigger_opens_at_its_bottom_edge() {
        let mut state = State::new(1, 2);
        assert!(state.handle_event(&tap(1, 40)).is_handled());
        assert!(state.open());
        assert_eq!(state.anchor(), 40);
    }

    #[test]
    fn only_the_open_overlay_takes_the_shared_dismiss() {
        let mut menu = State::new(1, 7);
        let mut sheet = State::new(2, 7);
        assert!(
            !menu.handle_event(&tap(7, 0)).is_handled(),
            "a closed overlay ignores the shared dismiss"
        );
        assert!(sheet.handle_event(&tap(2, 10)).is_handled());
        assert!(!menu.handle_event(&tap(7, 0)).is_handled());
        assert!(sheet.handle_event(&tap(7, 0)).is_handled());
        assert!(!sheet.open());
    }

    #[test]
    fn reset_closes_the_overlay() {
        let mut state = State::new(1, 2);
        state.handle_event(&tap(1, 40));
        state.reset();
        assert!(!state.open());
        assert_eq!(state.anchor(), 40, "the next open can still hang there");
    }
}
