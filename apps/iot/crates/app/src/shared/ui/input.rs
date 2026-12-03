//! The two gesture readings every control's resolver shares.

use iot_core::drivers::input::GestureEvent;

/// The point a tap landed on, when the event is a tap.
pub fn tap<T>(gesture: &GestureEvent, read: impl FnOnce(i32, i32) -> Option<T>) -> Option<T> {
    let GestureEvent::Tap { x, y, .. } = gesture else {
        return None;
    };
    read(i32::from(*x), i32::from(*y))
}

/// The finger a gesture carries. Every gesture names one.
pub fn id(gesture: &GestureEvent) -> u8 {
    match gesture {
        GestureEvent::Press { id, .. }
        | GestureEvent::Drag { id, .. }
        | GestureEvent::Tap { id, .. }
        | GestureEvent::Swipe { id, .. }
        | GestureEvent::LongPress { id, .. } => *id,
        GestureEvent::Ghost => 0,
    }
}

/// The millisecond clock a gesture carries, zero for the ones that carry none.
pub fn at_ms(gesture: &GestureEvent) -> u32 {
    match gesture {
        GestureEvent::Tap { at_ms, .. }
        | GestureEvent::Drag { at_ms, .. }
        | GestureEvent::Swipe { at_ms, .. } => *at_ms,
        _ => 0,
    }
}
