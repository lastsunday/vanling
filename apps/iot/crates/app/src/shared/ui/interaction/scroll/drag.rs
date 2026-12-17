use iot_core::drivers::input::SwipeDirection;
use iot_core::ui::panel::GLYPH;

use super::state::{FLING_MAX_PX_S, STEP_LINES};

/// The thumb's width, and the shortest thumb a long list keeps.
pub const BAR: i16 = 2;
pub const MIN_THUMB: i32 = 8;

/// The overscroll at which the thumb reaches its shrunken floor: a fifth of the viewport.
const SHRINK_SPAN: i32 = 5;

/// How long after the last drag sample a lift may still read as a flick. Three touch scans:
/// past that the finger stopped moving without a new sample, so the tail velocity is stale.
pub const STILL_GAP_MS: u32 = 30;

/// How far a contact may travel before the arena decides between a tap and a drag: one glyph
/// cell less a pixel, so the decision follows the face rather than a copied number.
pub const DRAG_SLOP: i16 = GLYPH as i16 - 1;

/// Where a contact landed before the arena knows whether it is a tap or a drag. A tagged
/// control keeps its press here so the first drag sample can claim the region underneath and
/// replay the travel the finger already made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Press {
    pub id: u8,
    pub tag: u16,
    pub x: i16,
    pub y: i16,
}

/// One finger's claim on a region: where it pressed, how fast it has moved, and whether it did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drag {
    pub id: u8,
    pub area: u8,
    pub y: i16,
    pub at_ms: u32,
    /// Offset pixels per second, positive when the content moves up.
    pub velocity: i16,
    pub moved: bool,
}

impl Drag {
    pub const fn new(id: u8, area: u8, y: i16, at_ms: u32) -> Self {
        Self {
            id,
            area,
            y,
            at_ms,
            velocity: 0,
            moved: false,
        }
    }

    /// Takes the next sample and answers how far the content moved.
    pub fn step(&mut self, y: i16, at_ms: u32) -> i16 {
        let delta = i32::from(self.y) - i32::from(y);
        if self.at_ms != 0 {
            let dt = at_ms.saturating_sub(self.at_ms).max(1);
            let instant = (delta * 1000 / dt as i32)
                .clamp(-i32::from(FLING_MAX_PX_S), i32::from(FLING_MAX_PX_S))
                as i16;
            self.velocity = if self.velocity == 0 {
                instant
            } else {
                (self.velocity + instant) / 2
            };
        }
        self.y = y;
        self.at_ms = at_ms;
        self.moved = true;
        delta.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    }

    /// The speed a lift carries, when the drag tail is recent enough to be a flick.
    pub fn release(&self, at_ms: Option<u32>) -> i16 {
        match at_ms {
            Some(at_ms) if self.moved && at_ms.saturating_sub(self.at_ms) <= STILL_GAP_MS => {
                self.velocity
            }
            _ => 0,
        }
    }
}

/// The finger that stopped a glide, and whether it moved after: a lift that never travelled is
/// still a tap on the control it landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Halt {
    pub(super) id: u8,
    pub(super) moved: bool,
}

/// Lifts the drag `id` owns, answering the area it claimed and the speed it lends.
///
/// A lift from another finger must not stop the glide, so a mismatched id leaves the slot alone.
pub fn lift(slot: &mut Option<Drag>, id: u8, at_ms: Option<u32>) -> Option<(u8, i16)> {
    let drag = slot.take_if(|drag| drag.id == id)?;
    Some((drag.area, drag.release(at_ms)))
}

/// The thumb's top and height inside a viewport, or `None` when the content fits. Overscroll
/// shrinks the thumb to at most half its normal length while it stays pinned to the edge.
pub fn thumb(viewport: i32, offset: i16, max: i16, min: i32) -> Option<(i16, i16)> {
    let max = i32::from(max);
    if viewport <= 0 || max <= 0 {
        return None;
    }
    let offset = i32::from(offset);
    let gap = if offset < 0 {
        -offset
    } else {
        (offset - max).max(0)
    };
    let base = (viewport * viewport / (viewport + max)).clamp(min.min(viewport), viewport);
    let floor = (base / 2).max(4).min(viewport);
    let span = (viewport / SHRINK_SPAN).max(1);
    let shrink = (gap * 0xFF / span).min(0xFF);
    let height = base - (base - floor) * shrink / 0xFF;
    let travel = viewport - height;
    let top = if offset <= 0 {
        0
    } else if offset >= max {
        travel
    } else {
        travel * offset / max
    };
    Some((top as i16, height as i16))
}

/// The speed a swipe was released at, in px/s: its average over the whole gesture.
pub fn fling_speed(distance_px: u16, held_ms: u16) -> u16 {
    if held_ms == 0 {
        return 0;
    }
    let speed = u32::from(distance_px) * 1000 / u32::from(held_ms);
    u16::try_from(speed.min(u32::from(FLING_MAX_PX_S))).unwrap_or(FLING_MAX_PX_S)
}

/// The lines and release speed a vertical swipe asks of a scroll box; a sideways swipe is not
/// the box's.
pub fn swipe_lines(direction: SwipeDirection, distance_px: u16, held_ms: u16) -> (i8, u16) {
    let speed = fling_speed(distance_px, held_ms);
    match direction {
        SwipeDirection::Up => (STEP_LINES, speed),
        SwipeDirection::Down => (-STEP_LINES, speed),
        _ => (0, 0),
    }
}
