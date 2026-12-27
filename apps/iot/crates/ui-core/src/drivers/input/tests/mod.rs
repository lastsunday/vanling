//! The input path's tests, one file per piece of it: the button scanner, the tracker that keeps ids on fingers, and the classifier that turns samples into gestures.

use super::*;
use crate::demand::DemandKey;

/// A stand-in's pressed flag is atomic rather than a `Cell`: `InputSource` carries `Send`,
/// so a double that could not cross a core could not stand in for a driver either.
struct Pressed(core::sync::atomic::AtomicBool);

impl Pressed {
    const fn new(pressed: bool) -> Self {
        Self(core::sync::atomic::AtomicBool::new(pressed))
    }

    fn get(&self) -> bool {
        self.0.load(core::sync::atomic::Ordering::Relaxed)
    }

    fn set(&self, pressed: bool) {
        self.0.store(pressed, core::sync::atomic::Ordering::Relaxed);
    }
}

mod button;
mod classifier;
mod tracker;

/// A transition is what a page cannot rebuild from a later sample; every gesture that starts
/// or ends something must say so, or the ring may drop it and the page never learns.
#[test]
fn every_gesture_with_a_terminal_semantic_is_a_lifecycle_event() {
    let lifecycle = [
        InputEvent::Button(ButtonEvent::Click),
        InputEvent::Gesture(GestureEvent::Press { id: 0, x: 0, y: 0 }),
        InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: 0,
            y: 0,
            held_ms: 0,
            at_ms: 0,
        }),
        InputEvent::Gesture(GestureEvent::Swipe {
            id: 0,
            direction: SwipeDirection::Up,
            x: 0,
            y: 0,
            end_x: 0,
            end_y: 0,
            held_ms: 0,
            distance_px: 0,
            at_ms: 0,
        }),
        InputEvent::Gesture(GestureEvent::LongPress {
            id: 0,
            x: 0,
            y: 0,
            held_ms: 0,
        }),
    ];
    for event in lifecycle {
        assert!(event.is_lifecycle(), "{event:?} is a transition");
    }
    for event in [
        InputEvent::Gesture(GestureEvent::Drag {
            id: 0,
            x: 0,
            y: 0,
            at_ms: 0,
        }),
        InputEvent::Gesture(GestureEvent::Ghost),
    ] {
        assert!(!event.is_lifecycle(), "{event:?} is a position");
    }
}
