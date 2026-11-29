//! What the framework already knows about one input: the control under a press or a tap.
//!
//! A press and a tap carry a point, so they are hit once here and the result travels down;
//! a drag or a swipe carries only a finger, because the gesture belongs to whoever took it.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Hit, Layout, Rect};

#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    layout: &'a Layout,
    hit: Option<Hit>,
}

impl<'a> Target<'a> {
    pub fn new(layout: &'a Layout, event: &InputEvent) -> Self {
        let hit = match event {
            InputEvent::Gesture(GestureEvent::Press { x, y, .. })
            | InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) => {
                layout.hit(i32::from(*x), i32::from(*y))
            }
            _ => None,
        };
        Self { layout, hit }
    }

    pub fn layout(&self) -> &'a Layout {
        self.layout
    }

    pub fn hit(&self) -> Option<Hit> {
        self.hit
    }

    pub fn tag(&self) -> Option<u16> {
        self.hit.map(|hit| hit.tag)
    }

    /// The hit when it names `tag`, so a control reads only its own geometry.
    pub fn control(&self, tag: u16) -> Option<Hit> {
        self.hit.filter(|hit| hit.tag == tag)
    }

    pub fn rect(&self, tag: u16) -> Option<Rect> {
        self.layout.rect(tag)
    }
}
