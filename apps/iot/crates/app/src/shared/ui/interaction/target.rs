//! What the framework already knows about one input: the frame it belongs to and, for a finger
//! already down, the control it landed on.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Hit, Layout};

#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    layout: &'a Layout,
    held: Option<Hit>,
}

impl<'a> Target<'a> {
    pub fn new(layout: &'a Layout) -> Self {
        Self { layout, held: None }
    }

    /// The same frame with the control the finger landed on, when the runtime kept it.
    pub fn with_held(layout: &'a Layout, tag: u16) -> Self {
        Self {
            layout,
            held: (tag != 0).then(|| layout.by_tag(tag)).flatten(),
        }
    }

    pub fn layout(&self) -> &'a Layout {
        self.layout
    }

    /// The control this finger landed on, if the runtime still holds the lease.
    pub fn held(&self) -> Option<Hit> {
        self.held
    }

    pub fn path(&self, x: i32, y: i32) -> impl Iterator<Item = Hit> + '_ {
        self.layout.path(x, y)
    }
}

/// The point an event carries, if it carries one.
pub fn point(event: &InputEvent) -> Option<(i32, i32)> {
    let InputEvent::Gesture(gesture) = event else {
        return None;
    };
    let (x, y) = match gesture {
        GestureEvent::Press { x, y, .. }
        | GestureEvent::Drag { x, y, .. }
        | GestureEvent::Tap { x, y, .. }
        | GestureEvent::LongPress { x, y, .. }
        | GestureEvent::Swipe { x, y, .. } => (*x, *y),
        GestureEvent::Ghost => return None,
    };
    Some((i32::from(x), i32::from(y)))
}
