//! The third shape: a control that owns a finger and one view value, and is walked before the
//! page's own tags. It never reads `DeviceState`, never paints and never declares geometry.

use crate::shared::intent::GestureIntent;

/// What one control made of an event. A handled event stops at the control; an ignored one
/// falls through to the next controller and then to the page's own tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventResult {
    Ignored,
    Handled,
}

impl EventResult {
    pub const fn is_handled(self) -> bool {
        matches!(self, Self::Handled)
    }
}

/// A control with its own input and view state. The page owns it as a field; the declaration
/// already routes the intents, so the control only says whether they were its own.
pub trait Controller {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult;

    /// One frame of the control's own clock.
    fn tick(&mut self, _step_ms: u16) {}

    /// The page or the finger is gone: drop the hold, keep the view.
    fn reset(&mut self) {}
}

impl Controller for () {
    fn handle_event(&mut self, _intent: &GestureIntent) -> EventResult {
        EventResult::Ignored
    }
}

impl<T: Controller + ?Sized> Controller for &mut T {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        (**self).handle_event(intent)
    }

    fn tick(&mut self, step_ms: u16) {
        (**self).tick(step_ms);
    }

    fn reset(&mut self) {
        (**self).reset();
    }
}

impl<T: Controller> Controller for Option<T> {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        self.as_mut()
            .map_or(EventResult::Ignored, |control| control.handle_event(intent))
    }

    fn tick(&mut self, step_ms: u16) {
        if let Some(control) = self.as_mut() {
            control.tick(step_ms);
        }
    }

    fn reset(&mut self) {
        if let Some(control) = self.as_mut() {
            control.reset();
        }
    }
}

macro_rules! controller_tuple {
    ($(($ty:ident, $val:ident)),+) => {
        impl<$($ty: Controller),+> Controller for ($($ty,)+) {
            fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
                let ($($val,)+) = self;
                $(
                    if $val.handle_event(intent).is_handled() {
                        return EventResult::Handled;
                    }
                )+
                EventResult::Ignored
            }

            fn tick(&mut self, step_ms: u16) {
                let ($($val,)+) = self;
                $($val.tick(step_ms);)+
            }

            fn reset(&mut self) {
                let ($($val,)+) = self;
                $($val.reset();)+
            }
        }
    };
}

controller_tuple!((A, a));
controller_tuple!((A, a), (B, b));
controller_tuple!((A, a), (B, b), (C, c));
controller_tuple!((A, a), (B, b), (C, c), (D, d));
controller_tuple!((A, a), (B, b), (C, c), (D, d), (E, e));
controller_tuple!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f));
controller_tuple!((A, a), (B, b), (C, c), (D, d), (E, e), (F, f), (G, g));
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i),
    (J, j)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i),
    (J, j),
    (K, k)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i),
    (J, j),
    (K, k),
    (L, l)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i),
    (J, j),
    (K, k),
    (L, l),
    (M, m)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i),
    (J, j),
    (K, k),
    (L, l),
    (M, m),
    (N, n)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i),
    (J, j),
    (K, k),
    (L, l),
    (M, m),
    (N, n),
    (O, o)
);
controller_tuple!(
    (A, a),
    (B, b),
    (C, c),
    (D, d),
    (E, e),
    (F, f),
    (G, g),
    (H, h),
    (I, i),
    (J, j),
    (K, k),
    (L, l),
    (M, m),
    (N, n),
    (O, o),
    (P, p)
);

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::Rect;

    #[derive(Default)]
    struct TapCounter {
        taps: u8,
        ticks: u16,
        resets: u8,
    }

    impl Controller for TapCounter {
        fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
            if matches!(intent, GestureIntent::Tap { .. }) {
                self.taps += 1;
                EventResult::Handled
            } else {
                EventResult::Ignored
            }
        }

        fn tick(&mut self, step_ms: u16) {
            self.ticks = self.ticks.saturating_add(step_ms);
        }

        fn reset(&mut self) {
            self.resets += 1;
        }
    }

    fn tap() -> GestureIntent {
        GestureIntent::Tap {
            id: 0,
            tag: 1,
            value: 0,
            rect: Rect::default(),
        }
    }

    #[test]
    fn the_first_handled_control_short_circuits_the_rest() {
        let mut first = TapCounter::default();
        let mut second = TapCounter::default();
        let mut both = (&mut first, &mut second);
        assert!(both.handle_event(&tap()).is_handled());
        assert_eq!(first.taps, 1);
        assert_eq!(second.taps, 0, "the second control never saw the tap");
    }

    #[test]
    fn an_ignored_control_passes_the_event_on() {
        let mut first = TapCounter::default();
        let mut second = TapCounter::default();
        let mut both = (&mut first, &mut second);
        let press = GestureIntent::Press {
            id: 0,
            tag: 1,
            value: 0,
            x: 0,
            y: 0,
            rect: Rect::default(),
        };
        assert!(!both.handle_event(&press).is_handled());
        assert_eq!(first.taps + second.taps, 0);
    }

    #[test]
    fn the_page_clock_and_reset_reach_every_control() {
        let mut first = TapCounter::default();
        let mut second = TapCounter::default();
        let mut both = (&mut first, &mut second);
        both.tick(40);
        both.reset();
        assert_eq!((first.ticks, second.ticks), (40, 40));
        assert_eq!((first.resets, second.resets), (1, 1));
    }
}
