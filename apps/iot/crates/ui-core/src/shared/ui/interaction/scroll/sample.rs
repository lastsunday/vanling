use crate::drivers::input::{GestureEvent, InputEvent, SwipeDirection};
use crate::ui::Layout;

use crate::shared::intent::InputIntent;

use super::Scroll;
use super::drag::{DRAG_SLOP, swipe_lines};

/// One finger dragging a control sideways. The page owns the preview; the box only keeps the
/// origin so the next sample reports travel from where the finger landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Slide {
    pub(super) id: u8,
    pub(super) tag: u16,
    pub(super) x0: i16,
}

/// What the scroll box itself makes of one input: the page never sees these, only the answers
/// it is handed back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Press {
        id: u8,
        tag: u16,
        x: u16,
        y: u16,
    },
    Drag {
        id: u8,
        x: u16,
        y: u16,
        at_ms: u32,
    },
    Slide {
        id: u8,
        tag: u16,
        dx: i16,
        x: u16,
    },
    SlideEnd {
        id: u8,
        tag: u16,
        dx: i16,
        x: u16,
    },
    Grab {
        id: u8,
        area: u8,
        y: i16,
    },
    Release {
        id: u8,
        area: u8,
        lines: i8,
        speed: u16,
        at_ms: Option<u32>,
        x: u16,
        y: u16,
    },
}

/// A swipe as one sample, so the tail of the gesture can be read without the other arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SwipeSample {
    pub(super) id: u8,
    pub(super) direction: SwipeDirection,
    pub(super) x: u16,
    pub(super) y: u16,
    pub(super) end_x: u16,
    pub(super) end_y: u16,
    pub(super) held_ms: u16,
    pub(super) distance_px: u16,
    pub(super) at_ms: u32,
}

impl<const N: usize> Scroll<N> {
    /// The act the box claims from one raw event. `layout` says which control was hit and
    /// whether it takes a sideways drag of its own; the box remembers the rest.
    pub(super) fn sample(&self, op: &InputIntent, layout: &Layout) -> Option<Act> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Tap {
                id, x, y, at_ms, ..
            }) => self.tap_act(id, x, y, at_ms, layout),
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                self.press_act(id, x, y, layout)
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                self.drag_act(id, x, y, at_ms, layout)
            }
            InputEvent::Gesture(GestureEvent::Swipe {
                id,
                direction,
                x,
                y,
                end_x,
                end_y,
                held_ms,
                distance_px,
                at_ms,
            }) => self.swipe_act(
                SwipeSample {
                    id,
                    direction,
                    x,
                    y,
                    end_x,
                    end_y,
                    held_ms,
                    distance_px,
                    at_ms,
                },
                layout,
            ),
            InputEvent::Gesture(GestureEvent::LongPress { id, x, y, .. }) => {
                self.long_press_act(id, x, y, layout)
            }
            _ => None,
        }
    }

    pub(super) fn tap_act(
        &self,
        id: u8,
        x: u16,
        y: u16,
        at_ms: u32,
        layout: &Layout,
    ) -> Option<Act> {
        if let Some(open) = self.slide(id) {
            return Some(Act::SlideEnd {
                id,
                tag: open.tag,
                dx: 0,
                x,
            });
        }
        if let Some(area) = self.tracked(id) {
            return Some(Act::Release {
                id,
                area,
                lines: 0,
                speed: 0,
                at_ms: Some(at_ms),
                x,
                y,
            });
        }
        if self.halt.is_some_and(|halt| halt.id == id) {
            return Some(Act::Release {
                id,
                area: self.area_at_layout(layout, x, y).unwrap_or(0),
                lines: 0,
                speed: 0,
                at_ms: Some(at_ms),
                x,
                y,
            });
        }
        None
    }

    pub(super) fn press_act(&self, id: u8, x: u16, y: u16, layout: &Layout) -> Option<Act> {
        let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
        if tag == 0 && self.area_at_layout(layout, x, y).is_none() {
            return None;
        }
        Some(Act::Press { id, tag, x, y })
    }

    pub(super) fn drag_act(
        &self,
        id: u8,
        x: u16,
        y: u16,
        at_ms: u32,
        layout: &Layout,
    ) -> Option<Act> {
        if self.tracked(id).is_some() {
            return Some(Act::Drag { id, x, y, at_ms });
        }
        if let Some(open) = self.slide(id) {
            let dx = i32::from(x) - i32::from(open.x0);
            return Some(Act::Slide {
                id,
                tag: open.tag,
                dx: clamp(dx),
                x,
            });
        }
        if let Some(press) = self.press(id) {
            let dx = i32::from(x) - i32::from(press.x);
            let dy = i32::from(y) - i32::from(press.y);
            let slides = layout.slides(i32::from(press.x), i32::from(press.y));
            // A slide control follows the finger from its first sample: a tap's
            // jitter must not turn into a scroll of the box under it.
            if press.tag != 0 && slides && dx.abs() >= dy.abs() {
                return Some(Act::Slide {
                    id,
                    tag: press.tag,
                    dx: clamp(dx),
                    x,
                });
            }
            if dx.abs() < i32::from(DRAG_SLOP) && dy.abs() < i32::from(DRAG_SLOP) {
                return None;
            }
            return Some(Act::Drag { id, x, y, at_ms });
        }
        if let Some(area) = self.area_at_layout(layout, x, y) {
            return Some(Act::Grab {
                id,
                area,
                y: i16::try_from(y).unwrap_or(i16::MAX),
            });
        }
        if layout.blocked(i32::from(x), i32::from(y)) {
            return None;
        }
        Some(Act::Drag { id, x, y, at_ms })
    }

    pub(super) fn swipe_act(&self, swipe: SwipeSample, layout: &Layout) -> Option<Act> {
        let SwipeSample {
            id,
            direction,
            x,
            y,
            end_x,
            end_y,
            held_ms,
            distance_px,
            at_ms,
        } = swipe;
        if let Some(open) = self.slide(id) {
            return Some(Act::SlideEnd {
                id,
                tag: open.tag,
                dx: clamp(i32::from(end_x) - i32::from(open.x0)),
                x: end_x,
            });
        }
        if matches!(direction, SwipeDirection::Left | SwipeDirection::Right) {
            let tag = layout.at(i32::from(x), i32::from(y)).unwrap_or(0);
            if tag != 0 && layout.slides(i32::from(x), i32::from(y)) {
                return Some(Act::SlideEnd {
                    id,
                    tag,
                    dx: clamp(i32::from(end_x) - i32::from(x)),
                    x: end_x,
                });
            }
        }
        let (lines, speed) = swipe_lines(direction, distance_px, held_ms);
        let area = self
            .tracked(id)
            .or_else(|| self.area_at_layout(layout, end_x, end_y))
            .or_else(|| self.area_at_layout(layout, x, y));
        let area = match area {
            Some(area) => area,
            None if self.halt.is_some_and(|halt| halt.id == id) => 0,
            None => return None,
        };
        Some(Act::Release {
            id,
            area,
            lines,
            speed,
            at_ms: Some(at_ms),
            x,
            y,
        })
    }

    pub(super) fn long_press_act(&self, id: u8, x: u16, y: u16, layout: &Layout) -> Option<Act> {
        if let Some(open) = self.slide(id) {
            return Some(Act::SlideEnd {
                id,
                tag: open.tag,
                dx: 0,
                x,
            });
        }
        let area = match self
            .tracked(id)
            .or_else(|| self.area_at_layout(layout, x, y))
        {
            Some(area) => area,
            None if self.halt.is_some_and(|halt| halt.id == id) => 0,
            None => return None,
        };
        Some(Act::Release {
            id,
            area,
            lines: 0,
            speed: 0,
            at_ms: None,
            x,
            y,
        })
    }

    /// The region under a panel point, unless a control blocks it.
    pub(super) fn area_at_layout(&self, layout: &Layout, x: u16, y: u16) -> Option<u8> {
        let (x, y) = (i32::from(x), i32::from(y));
        if layout.blocked(x, y) {
            None
        } else {
            self.area_at(x, y)
        }
    }
}

fn clamp(value: i32) -> i16 {
    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}
