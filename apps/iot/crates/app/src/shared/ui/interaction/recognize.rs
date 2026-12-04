//! Contact samples to taps, holds, drags and swipes: the product's half of the input path.
//! The board reports contacts; this is where they become gestures a page can read.

use iot_core::drivers::input::{
    EventAggregator, GestureEvent, InputEvent, LONG_PRESS_MS, MAX_TOUCH_POINTS, MOVE_DEADBAND_PX,
    PHANTOM_RADIUS_PX, PHANTOM_WINDOW_MS, TouchEvent, TouchPoint, TouchStatus, sq_dist,
    swipe_classify, travel_px,
};

const QUEUED_EVENTS: usize = 4;

struct EventQueue([Option<InputEvent>; QUEUED_EVENTS]);

impl EventQueue {
    const fn new() -> Self {
        Self([None; QUEUED_EVENTS])
    }

    /// Queues one event, keeping at most one pending `Drag` per finger: a finger that moved
    /// twice before the next poll owes the panel only its latest position, and queueing both
    /// starves a second finger out of a four-slot queue.
    fn push(&mut self, event: InputEvent) {
        if let InputEvent::Gesture(GestureEvent::Drag { id, .. }) = event
            && let Some(slot) = self.0.iter_mut().find(|slot| {
                matches!(
                    slot,
                    Some(InputEvent::Gesture(GestureEvent::Drag { id: held, .. })) if *held == id
                )
            })
        {
            *slot = Some(event);
            return;
        }
        if let Some(slot) = self.0.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(event);
            return;
        }
        // A raw sample is the overlay's news, not a gesture: it is the cheapest thing to
        // lose, and the next poll carries a fresher one.
        let fallback = self
            .0
            .iter()
            .position(|slot| matches!(slot, Some(InputEvent::Touch(_))))
            .unwrap_or(0);
        self.0[fallback] = Some(event);
    }

    fn pop(&mut self) -> Option<InputEvent> {
        let first = self.0[0].take();
        self.0.copy_within(1.., 0);
        self.0[QUEUED_EVENTS - 1] = None;
        first
    }

    fn drain(&mut self, emit: &mut dyn FnMut(InputEvent)) {
        while let Some(event) = self.pop() {
            emit(event);
        }
    }
}

pub struct TouchGestures {
    fingers: [FingerState; MAX_TOUCH_POINTS],
    parked: [Option<Parked>; MAX_TOUCH_POINTS],
    ghosted: bool,
    queued: EventQueue,
}

/// A contact the phantom rule turned away once, kept at the position it first appeared so
/// the eventual press still names the region the finger actually landed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parked {
    id: u8,
    x: u16,
    y: u16,
    at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FingerState {
    id: Option<u8>,
    pressed: bool,
    down_at_ms: Option<u64>,
    down_x: u16,
    down_y: u16,
    drag_x: u16,
    drag_y: u16,
    farthest: Option<(u16, u16, u16)>,
}

impl FingerState {
    const fn free() -> Self {
        Self {
            id: None,
            pressed: false,
            down_at_ms: None,
            down_x: 0,
            down_y: 0,
            drag_x: 0,
            drag_y: 0,
            farthest: None,
        }
    }
}

impl TouchGestures {
    pub fn new() -> Self {
        Self {
            fingers: [FingerState::free(); MAX_TOUCH_POINTS],
            parked: [None; MAX_TOUCH_POINTS],
            ghosted: false,
            queued: EventQueue::new(),
        }
    }

    fn parked_slot(&self, id: u8) -> Option<usize> {
        self.parked
            .iter()
            .position(|parked| parked.is_some_and(|parked| parked.id == id))
    }

    fn park(&mut self, id: u8, x: u16, y: u16, now_ms: u64) {
        if self.parked_slot(id).is_some() {
            return;
        }
        let slot = self.parked.iter().position(Option::is_none).unwrap_or(0);
        self.parked[slot] = Some(Parked {
            id,
            x,
            y,
            at_ms: now_ms,
        });
    }

    fn take_parked(&mut self, id: u8) -> Option<(u16, u16)> {
        let slot = self.parked_slot(id)?;
        self.parked[slot].take().map(|parked| (parked.x, parked.y))
    }

    fn forget_parked(&mut self, id: u8) {
        if let Some(slot) = self.parked_slot(id) {
            self.parked[slot] = None;
        }
    }

    fn prune_parked(&mut self, now_ms: u64) {
        let keep = 4 * PHANTOM_WINDOW_MS;
        for slot in &mut self.parked {
            if slot.is_some_and(|parked| now_ms.saturating_sub(parked.at_ms) > keep) {
                *slot = None;
            }
        }
    }

    fn slot_of(&self, id: u8) -> Option<usize> {
        self.fingers.iter().position(|f| f.id == Some(id))
    }

    fn free_slot(&self) -> Option<usize> {
        self.fingers.iter().position(|f| f.id.is_none())
    }

    fn is_phantom(&self, x: u16, y: u16, now_ms: u64) -> bool {
        let reach_sq = u32::from(PHANTOM_RADIUS_PX) * u32::from(PHANTOM_RADIUS_PX);
        self.fingers.iter().any(|f| {
            f.pressed
                && f.down_at_ms
                    .is_some_and(|at| now_ms.saturating_sub(at) <= PHANTOM_WINDOW_MS)
                && sq_dist(f.down_x, f.down_y, x, y) <= reach_sq
        })
    }

    fn forward(
        &mut self,
        fresh: &mut [Option<InputEvent>; 4],
        fallback: Option<InputEvent>,
    ) -> Option<InputEvent> {
        if let Some(older) = self.queued.pop() {
            for event in fresh.iter().flatten() {
                self.queued.push(*event);
            }
            if let Some(frame) = fallback
                && fresh.iter().all(Option::is_none)
            {
                self.queued.push(frame);
            }
            return Some(older);
        }
        let mut events = fresh.iter().flatten().copied();
        match events.next() {
            Some(first) => {
                for event in events {
                    self.queued.push(event);
                }
                Some(first)
            }
            None => fallback,
        }
    }

    fn classify(&mut self, sample: &TouchEvent, now_ms: u64, out: &mut [Option<InputEvent>; 4]) {
        let mut k = 0usize;
        let mut push = |event: InputEvent, out: &mut [Option<InputEvent>; 4]| {
            if k < out.len() {
                out[k] = Some(event);
            }
            k = k.saturating_add(1);
        };

        let mut saw_phantom = false;
        self.prune_parked(now_ms);
        for i in 0..sample.len {
            let point = sample.points[usize::from(i)];
            match point.status {
                TouchStatus::Down | TouchStatus::Contact => {
                    let slot = if let Some(slot) = self.slot_of(point.id) {
                        Some(slot)
                    } else if self.is_phantom(point.x, point.y, now_ms) {
                        saw_phantom = true;
                        self.park(point.id, point.x, point.y, now_ms);
                        None
                    } else if let Some(slot) = self.free_slot() {
                        self.fingers[slot].id = Some(point.id);
                        Some(slot)
                    } else {
                        None
                    };
                    if let Some(slot) = slot {
                        let parked = self.take_parked(point.id);
                        let armed = !self.fingers[slot].pressed;
                        if armed {
                            let (x, y) = parked.unwrap_or((point.x, point.y));
                            self.fingers[slot].pressed = true;
                            self.fingers[slot].down_at_ms = Some(now_ms);
                            self.fingers[slot].down_x = x;
                            self.fingers[slot].down_y = y;
                            self.fingers[slot].drag_x = point.x;
                            self.fingers[slot].drag_y = point.y;
                            self.fingers[slot].farthest = Some((0, point.x, point.y));
                        }
                        let far = travel_px(
                            self.fingers[slot].down_x,
                            self.fingers[slot].down_y,
                            point.x,
                            point.y,
                        );
                        if self.fingers[slot].farthest.is_none_or(|(d, _, _)| far > d) {
                            self.fingers[slot].farthest = Some((far, point.x, point.y));
                        }
                        if armed {
                            push(
                                InputEvent::Gesture(GestureEvent::Press {
                                    id: point.id,
                                    x: self.fingers[slot].down_x,
                                    y: self.fingers[slot].down_y,
                                }),
                                out,
                            );
                        } else if travel_px(
                            self.fingers[slot].drag_x,
                            self.fingers[slot].drag_y,
                            point.x,
                            point.y,
                        ) >= MOVE_DEADBAND_PX
                        {
                            self.fingers[slot].drag_x = point.x;
                            self.fingers[slot].drag_y = point.y;
                            push(
                                InputEvent::Gesture(GestureEvent::Drag {
                                    id: point.id,
                                    x: point.x,
                                    y: point.y,
                                    at_ms: u32::try_from(now_ms).unwrap_or(u32::MAX),
                                }),
                                out,
                            );
                        }
                    }
                }
                TouchStatus::Release => {
                    self.forget_parked(point.id);
                    let Some(slot) = self.slot_of(point.id) else {
                        continue;
                    };
                    let sibling_lift = (0..sample.len).any(|j| {
                        let p = sample.points[usize::from(j)];
                        p.status == TouchStatus::Release && p.id != point.id
                    });
                    if let Some(event) = self.resolve_release(slot, point, now_ms, sibling_lift) {
                        push(event, out);
                    }
                }
            }
        }

        if !saw_phantom {
            self.ghosted = false;
        } else if !self.ghosted {
            self.ghosted = true;
            push(InputEvent::Gesture(GestureEvent::Ghost), out);
        }
    }

    fn resolve_release(
        &mut self,
        slot: usize,
        point: TouchPoint,
        now_ms: u64,
        sibling_lift: bool,
    ) -> Option<InputEvent> {
        let (id, down_x, down_y, held, held_ms, farthest) = {
            let f = &mut self.fingers[slot];
            let id = f.id?;
            f.pressed = false;
            let down_at = f.down_at_ms.take()?;
            let held = now_ms.saturating_sub(down_at);
            let held_ms = u16::try_from(held.min(u64::from(u16::MAX))).unwrap_or(u16::MAX);
            let far = travel_px(f.down_x, f.down_y, point.x, point.y);
            if f.farthest.is_none_or(|(d, _, _)| far > d) {
                f.farthest = Some((far, point.x, point.y));
            }
            Some((id, f.down_x, f.down_y, held, held_ms, f.farthest))
        }?;
        self.fingers[slot].id = None;
        let at_ms = u32::try_from(now_ms).unwrap_or(u32::MAX);

        if let Some((_, end_x, end_y)) = farthest
            && let Some((direction, distance_px)) = swipe_classify(down_x, down_y, end_x, end_y)
        {
            return Some(InputEvent::Gesture(GestureEvent::Swipe {
                id,
                direction,
                x: down_x,
                y: down_y,
                end_x,
                end_y,
                held_ms,
                distance_px,
                at_ms,
            }));
        }
        if held >= LONG_PRESS_MS && !sibling_lift && !self.fingers.iter().any(|f| f.pressed) {
            return Some(InputEvent::Gesture(GestureEvent::LongPress {
                id,
                x: down_x,
                y: down_y,
                held_ms,
            }));
        }

        Some(InputEvent::Gesture(GestureEvent::Tap {
            id,
            x: down_x,
            y: down_y,
            held_ms,
            at_ms,
        }))
    }
}

impl Default for TouchGestures {
    fn default() -> Self {
        Self::new()
    }
}

impl EventAggregator for TouchGestures {
    fn feed(&mut self, event: InputEvent, now_ms: u64) -> Option<InputEvent> {
        let InputEvent::Touch(sample) = event else {
            return Some(event);
        };
        let mut backlog = [None; 4];
        self.classify(&sample, now_ms, &mut backlog);
        self.forward(&mut backlog, Some(InputEvent::Touch(sample)))
    }

    fn tick(&mut self, _now_ms: u64) -> Option<InputEvent> {
        self.queued.pop()
    }

    fn drain(&mut self, emit: &mut dyn FnMut(InputEvent)) {
        self.queued.drain(emit);
    }
}

#[cfg(test)]
mod tests;
