pub mod remote;

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU8, AtomicU16, Ordering};

use super::motion::MotionBatch;
use crate::config::MotionConfig;
use crate::demand::DemandKey;

/// How a button's clicks are folded. `Single` emits on the lift that saw it; `Double` and
/// `Triple` hold the click for [`DOUBLE_CLICK_WINDOW_MS`] so later presses can join it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClickPattern {
    #[default]
    Single,
    Double,
    Triple,
}

impl ClickPattern {
    const fn code(self) -> u8 {
        match self {
            Self::Single => 0,
            Self::Double => 1,
            Self::Triple => 2,
        }
    }

    const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Double,
            2 => Self::Triple,
            _ => Self::Single,
        }
    }
}

/// The device-wide click policy, read on every poll so a runtime change applies at once.
pub struct ClickConfig {
    pattern: AtomicU8,
    window_ms: AtomicU16,
}

impl ClickConfig {
    pub const fn new(pattern: ClickPattern, window_ms: u16) -> Self {
        Self {
            pattern: AtomicU8::new(pattern.code()),
            window_ms: AtomicU16::new(window_ms),
        }
    }

    pub fn pattern(&self) -> ClickPattern {
        ClickPattern::from_code(self.pattern.load(Ordering::Relaxed))
    }

    pub fn window_ms(&self) -> u64 {
        u64::from(self.window_ms.load(Ordering::Relaxed))
    }

    pub fn set(&self, pattern: ClickPattern, window_ms: u16) {
        self.window_ms.store(window_ms, Ordering::Relaxed);
        self.pattern.store(pattern.code(), Ordering::Relaxed);
    }
}

/// The device's one button policy: `Single` until something asks for more.
static CLICKS: ClickConfig = ClickConfig::new(ClickPattern::Single, DOUBLE_CLICK_WINDOW_MS as u16);

pub fn clicks() -> &'static ClickConfig {
    &CLICKS
}

/// A physical button, reported as `true` when pressed.
pub trait Button {
    fn is_pressed(&self) -> bool;
}

/// A physical button the board wired, advertised to remote views by source id and label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonInfo {
    pub id: u8,
    pub label: &'static str,
}

/// A button gesture after debounce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonEvent {
    Click,
    DoubleClick,
    TripleClick,
    LongPress,
}

/// A discrete touch gesture folded from the raw contact stream by the product's recognizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureEvent {
    Press {
        id: u8,
        x: u16,
        y: u16,
    },
    /// A finger that is still down has moved. The page follows it live; the release is still
    /// the [`Self::Swipe`] or [`Self::Tap`] the whole gesture resolves to.
    Drag {
        id: u8,
        x: u16,
        y: u16,
        at_ms: u32,
    },
    Ghost,
    Tap {
        id: u8,
        x: u16,
        y: u16,
        held_ms: u16,
        at_ms: u32,
    },
    Swipe {
        id: u8,
        direction: SwipeDirection,
        x: u16,
        y: u16,
        end_x: u16,
        end_y: u16,
        held_ms: u16,
        distance_px: u16,
        /// When the lift was seen, on the same clock as a [`Self::Drag`]'s `at_ms`. A consumer
        /// that tracked the finger live needs it to tell a flick from a drag that stopped
        /// moving before the lift: the last sample can be arbitrarily old.
        at_ms: u32,
    },
    LongPress {
        id: u8,
        x: u16,
        y: u16,
        held_ms: u16,
    },
}

/// Dominant travel direction of a resolved [`GestureEvent::Swipe`]: the slide vector's
/// octant, with a ±22.5° diagonal band (`|dx|*12 >= |dy|*5`) read as diagonal and
/// everything steeper folding to the nearest straight axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipeDirection {
    Up,
    Down,
    Left,
    Right,
    UpLeft,
    UpRight,
    DownLeft,
    DownRight,
}

impl SwipeDirection {
    /// Numpad digit for the on-panel readout (8/2/4/6 axes, 7/9/1/3 the diagonals; `5`
    /// reserved).
    pub const fn code(self) -> u8 {
        match self {
            SwipeDirection::Up => 8,
            SwipeDirection::Down => 2,
            SwipeDirection::Left => 4,
            SwipeDirection::Right => 6,
            SwipeDirection::UpLeft => 7,
            SwipeDirection::UpRight => 9,
            SwipeDirection::DownLeft => 1,
            SwipeDirection::DownRight => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    Button(ButtonEvent),
    Touch(TouchEvent),
    Gesture(GestureEvent),
    ChipGesture(u8),
    Motion(MotionBatch),
}

impl InputEvent {
    /// Whether this event is a transition rather than a position: a page that misses it either
    /// never starts a gesture or never ends one, so the ring must make room for it. Drag and a
    /// raw frame are positions, superseded by the next poll.
    pub const fn is_lifecycle(&self) -> bool {
        matches!(
            self,
            Self::Button(_)
                | Self::Gesture(
                    GestureEvent::Press { .. }
                        | GestureEvent::Swipe { .. }
                        | GestureEvent::Tap { .. }
                        | GestureEvent::LongPress { .. }
                )
        )
    }
}

pub const BUTTON_SCAN_MS: u64 = 10;

/// Shared base tick of the app's input loop.
pub const INPUT_BASE_MS: u64 = 5;

/// Minimum hold before a lift may read as [`GestureEvent::LongPress`]: the press must have
/// held the panel *alone* and never travelled to [`SWIPE_MIN_DISTANCE_PX`].
pub const LONG_PRESS_MS: u64 = 600;

/// How long a click sequence stays pending while the driver waits for the next click. Short
/// enough that a single click still feels immediate on a lamp with no panel to explain it.
pub const DOUBLE_CLICK_WINDOW_MS: u64 = 250;

/// Minimum press travel ever observed (px, Euclidean) that reads as a
/// [`GestureEvent::Swipe`] — a quarter of the 240-px panel, so a tap's drift never reaches
/// it.
pub const SWIPE_MIN_DISTANCE_PX: u16 = 60;

/// Smallest dominant-direction travel (px) that re-reads as live movement while a finger is
/// down; below it the per-finger direction row keeps its last axis instead of flickering
/// with a stationary contact's micro-drift.
pub const MOVE_DEADBAND_PX: u16 = 2;

/// Farthest a second contact may land from an already-down finger and still read as a
/// self-cap phantom (the duplicate the controller echoes on press-in) rather than a real
/// second finger. One fingertip wide, so two side-by-side fingers still read as two.
pub const PHANTOM_RADIUS_PX: u16 = 16;

/// How recently a finger's down edge may be for a nearby second contact to count as its
/// phantom echo — one touch-scan cadence: a genuine second finger lands later or farther, a
/// self-cap echo duplicates the same frame's contact.
pub const PHANTOM_WINDOW_MS: u64 = TOUCH_SCAN_MS;

/// How many fingers the touch path tracks side-by-side: the FT6336 self-capacitance panel
/// exposes exactly two, and the live-point/last-gesture/ run-counter tuple is dimensioned
/// to that ceiling.
pub const MAX_TRACKED_POINTS: usize = 2;

/// Gesture kind a finger most recently resolved, recorded in [`FingerLast::kind`]; `0` =
/// none yet.
pub const FINGER_NONE: u8 = 0;
pub const FINGER_TAP: u8 = 1;
pub const FINGER_LONG_PRESS: u8 = 2;
pub const FINGER_SWIPE: u8 = 3;

/// The gesture one tracked finger last resolved, so the overlay can answer per finger what
/// it did: `kind` the `FINGER_*` code, `value` the measured hold (ms) or swipe travel (px).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FingerLast {
    pub kind: u8,
    pub value: u16,
}

impl FingerLast {
    pub const fn empty() -> Self {
        Self {
            kind: FINGER_NONE,
            value: 0,
        }
    }
}

const DEBOUNCE_SAMPLES: u32 = 3;

/// Maximum contacts one touch event carries, matching Android's `MotionEvent.MAX_POINTERS`:
/// 10-point controllers can report one extra, and unused slots cost nothing in a transient
/// `Copy` value.
pub const MAX_TOUCH_POINTS: usize = 16;

/// Touch poll cadence, a whole multiple of [`INPUT_BASE_MS`] so the touch
/// source lands on the same shared grid. 10 ms keeps ~2 catch windows within a
/// 20 ms threshold dropout for marginal contacts.
pub const TOUCH_SCAN_MS: u64 = 10;

/// Consecutive absent samples that confirm a contact release, so a single-frame dropout of
/// a held contact does not read as a lift.
pub const RELEASE_CONFIRM_SAMPLES: u8 = 3;

/// Per-contact lifecycle: appeared / tracked / left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchStatus {
    Down,
    Contact,
    Release,
}

/// A tracked contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchPoint {
    pub id: u8,
    pub x: u16,
    pub y: u16,
    pub status: TouchStatus,
}

/// Snapshot of every contact in one sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchEvent {
    pub points: [TouchPoint; MAX_TOUCH_POINTS],
    pub len: u8,
}

/// One contact as the controller reported it, before [`TouchContinuity`] gives it a tracked
/// id: its position, and the controller's own slot number when it reports one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawPoint {
    pub x: u16,
    pub y: u16,
    /// [`RawPoint::NO_ID`] when the controller does not number its contacts.
    pub hw_id: u8,
}

impl RawPoint {
    pub const NO_ID: u8 = u8::MAX;

    pub const fn new(x: u16, y: u16, hw_id: u8) -> Self {
        Self { x, y, hw_id }
    }
}

/// Maps raw touch-panel coordinates into framebuffer space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchMap {
    pub swap_xy: bool,
    pub mirror_x: bool,
    pub mirror_y: bool,
}

impl TouchMap {
    /// Raw coordinates are already in framebuffer space.
    #[cfg(test)]
    pub const IDENTITY: Self = Self {
        swap_xy: false,
        mirror_x: false,
        mirror_y: false,
    };

    pub fn map(&self, (x, y): (u16, u16), width: u16, height: u16) -> (u16, u16) {
        let (x, y) = if self.swap_xy { (y, x) } else { (x, y) };
        let x = if self.mirror_x { width - 1 - x } else { x };
        let y = if self.mirror_y { height - 1 - y } else { y };
        (x, y)
    }
}

/// `XH[7:6]` event bits of an FT5x06-family (FT6336) touch point: `0b00` the down edge and
/// `0b10` a held contact both carry live coordinates; `0b01` is the lift frame.
pub fn ft6x06_point_is_live(xh: u8) -> bool {
    matches!((xh >> 6) & 0x03, 0b00 | 0b10)
}

fn dominant_axis(dx: i32, dy: i32) -> SwipeDirection {
    let ax = dx.unsigned_abs();
    let ay = dy.unsigned_abs();
    let (max, min) = if ax >= ay { (ax, ay) } else { (ay, ax) };
    if min * 12 >= max * 5 {
        match (dy > 0, dx > 0) {
            (true, true) => SwipeDirection::DownRight,
            (true, false) => SwipeDirection::DownLeft,
            (false, true) => SwipeDirection::UpRight,
            (false, false) => SwipeDirection::UpLeft,
        }
    } else if ax >= ay {
        if dx > 0 {
            SwipeDirection::Right
        } else {
            SwipeDirection::Left
        }
    } else if dy > 0 {
        SwipeDirection::Down
    } else {
        SwipeDirection::Up
    }
}

/// Direction of the latest frame-to-frame move while a finger is down: `None` within
/// `deadband_px` (jitter reads as holding still), else the same answer as
/// [`GestureEvent::Swipe`] so the live arrow and the slide digit never disagree.
pub fn direction_between(
    from_x: u16,
    from_y: u16,
    to_x: u16,
    to_y: u16,
    deadband_px: u16,
) -> Option<SwipeDirection> {
    let dx = i32::from(to_x) - i32::from(from_x);
    let dy = i32::from(to_y) - i32::from(from_y);
    let drift = dx.unsigned_abs().max(dy.unsigned_abs());
    (drift >= u32::from(deadband_px)).then(|| dominant_axis(dx, dy))
}

pub fn travel_px(from_x: u16, from_y: u16, to_x: u16, to_y: u16) -> u16 {
    swipe_distance(sq_dist(from_x, from_y, to_x, to_y))
}

/// Classifies a displacement into a swipe: `None` under [`SWIPE_MIN_DISTANCE_PX`], else the
/// dominant destination octant and travel in pixels.
pub fn swipe_classify(
    from_x: u16,
    from_y: u16,
    to_x: u16,
    to_y: u16,
) -> Option<(SwipeDirection, u16)> {
    let dx = i32::from(to_x) - i32::from(from_x);
    let dy = i32::from(to_y) - i32::from(from_y);
    let distance_px = travel_px(from_x, from_y, to_x, to_y);
    if distance_px < SWIPE_MIN_DISTANCE_PX {
        return None;
    }
    Some((dominant_axis(dx, dy), distance_px))
}

// Euclidean length of a displacement for the swipe distance digit; nothing
// panel-sized can overflow `u16`, so saturate rather than wrap.
fn swipe_distance(sq: u32) -> u16 {
    u16::try_from(isqrt_u32(sq)).unwrap_or(u16::MAX)
}

pub fn sq_dist(x0: u16, y0: u16, x1: u16, y1: u16) -> u32 {
    let dx = (x0 as i32 - x1 as i32).unsigned_abs();
    let dy = (y0 as i32 - y1 as i32).unsigned_abs();
    dx * dx + dy * dy
}

fn isqrt_u32(n: u32) -> u32 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x / 2 + 1;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// Poll-based input source.
pub trait InputSource {
    /// The name a diagnostic line calls this source by. The board decides what it wired;
    /// the driver knows which kind of part it is.
    fn name(&self) -> &'static str;

    fn poll(&mut self, now_ms: u64) -> Option<InputEvent>;

    fn held(&self) -> bool {
        false
    }

    fn set_demand_collecting(&mut self, _now_ms: u64, _collecting: bool) {}

    fn accepts_slower_poll(&self) -> bool {
        true
    }

    fn configure_for(
        &mut self,
        wanted: Option<MotionConfig>,
    ) -> Result<Option<MotionConfig>, MotionConfig> {
        let _ = wanted;
        Ok(None)
    }
}

/// Combines/coalesces raw input events into higher-level gestures.
pub trait EventAggregator {
    fn feed(&mut self, event: InputEvent, now_ms: u64) -> Option<InputEvent>;

    fn tick(&mut self, _now_ms: u64) -> Option<InputEvent> {
        None
    }

    /// Hands over every event still queued after the last [`EventAggregator::feed`], oldest
    /// first: one sample can resolve more than one gesture, and a caller that takes only the
    /// first leaves the rest a tick behind.
    fn drain(&mut self, _emit: &mut dyn FnMut(InputEvent)) {}
}

/// Identity aggregator — passes every event through unchanged.
pub struct PassThrough;

impl EventAggregator for PassThrough {
    fn feed(&mut self, event: InputEvent, _now_ms: u64) -> Option<InputEvent> {
        Some(event)
    }
}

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

pub struct ClickAggregator {
    config: &'static ClickConfig,
    first_click_at_ms: Option<u64>,
    second_click_at_ms: Option<u64>,
    queued: EventQueue,
}

impl ClickAggregator {
    pub const fn new(config: &'static ClickConfig) -> Self {
        Self {
            config,
            first_click_at_ms: None,
            second_click_at_ms: None,
            queued: EventQueue::new(),
        }
    }

    fn window_ms(&self) -> u64 {
        self.config.window_ms()
    }

    fn pending_event(&self) -> Option<InputEvent> {
        self.first_click_at_ms?;
        Some(InputEvent::Button(if self.second_click_at_ms.is_some() {
            ButtonEvent::DoubleClick
        } else {
            ButtonEvent::Click
        }))
    }

    fn clear_pending(&mut self) {
        self.first_click_at_ms = None;
        self.second_click_at_ms = None;
    }

    fn expire(&mut self, now_ms: u64) {
        let deadline = self.second_click_at_ms.or(self.first_click_at_ms);
        let Some(deadline) = deadline else {
            return;
        };
        if now_ms.saturating_sub(deadline) > self.window_ms()
            && let Some(event) = self.pending_event()
        {
            self.clear_pending();
            self.queued.push(event);
        }
    }
}

impl Default for ClickAggregator {
    fn default() -> Self {
        Self::new(clicks())
    }
}

impl EventAggregator for ClickAggregator {
    fn feed(&mut self, event: InputEvent, now_ms: u64) -> Option<InputEvent> {
        let pattern = self.config.pattern();
        if pattern == ClickPattern::Single {
            self.clear_pending();
            self.queued.push(event);
            return self.queued.pop();
        }
        self.expire(now_ms);
        let generated = match event {
            InputEvent::Button(ButtonEvent::Click) => match self.first_click_at_ms {
                None => {
                    self.first_click_at_ms = Some(now_ms);
                    None
                }
                Some(_) if self.second_click_at_ms.is_some() => {
                    if pattern == ClickPattern::Triple {
                        self.clear_pending();
                        Some(InputEvent::Button(ButtonEvent::TripleClick))
                    } else {
                        self.clear_pending();
                        self.first_click_at_ms = Some(now_ms);
                        Some(InputEvent::Button(ButtonEvent::DoubleClick))
                    }
                }
                Some(first) => {
                    if now_ms.saturating_sub(first) <= self.window_ms() {
                        self.second_click_at_ms = Some(now_ms);
                        None
                    } else {
                        self.first_click_at_ms = Some(now_ms);
                        Some(InputEvent::Button(ButtonEvent::Click))
                    }
                }
            },
            _ => {
                if let Some(pending) = self.pending_event() {
                    self.clear_pending();
                    self.queued.push(pending);
                }
                Some(event)
            }
        };
        if let Some(event) = generated {
            self.queued.push(event);
        }
        self.queued.pop()
    }

    fn tick(&mut self, now_ms: u64) -> Option<InputEvent> {
        self.expire(now_ms);
        self.queued.pop()
    }

    fn drain(&mut self, emit: &mut dyn FnMut(InputEvent)) {
        self.queued.drain(emit);
    }
}

/// Tracks raw per-sample contact lists into id-stable `TouchEvent`s by nearest-neighbor id
/// matching, so event order can shuffle without breaking identity.
#[derive(Debug, Clone, Copy)]
pub struct TouchContinuity {
    points: [TrackerPoint; MAX_TRACKED_POINTS],
    next_id: u8,
    absent: u8,
}

#[derive(Debug, Clone, Copy)]
struct TrackerPoint {
    id: u8,
    /// The controller's slot this contact came from, or [`RawPoint::NO_ID`].
    hw: u8,
    x: u16,
    y: u16,
    active: bool,
    /// Samples this contact has been missing for while its release was still confirmable.
    gap: u8,
}

impl TouchContinuity {
    /// Farthest a raw point may move between samples to keep its id: wide enough for a
    /// full-cadence fast flick, far below the panel diagonal so a two-finger pinch keeps
    /// the fingers separate.
    pub const MAX_REACH_PX: u16 = 80;

    /// The same reach for a point that reappears after a sample it was missing from. The
    /// contact may have lifted and a new finger landed nearby, so only a move that no finger
    /// could have made in the gap (a dropped sample at the far end of a flick) rejoins it.
    pub const REACQUIRE_REACH_PX: u16 = 24;

    pub const fn new() -> Self {
        Self {
            points: [TrackerPoint {
                id: 0,
                hw: RawPoint::NO_ID,
                x: 0,
                y: 0,
                active: false,
                gap: 0,
            }; MAX_TRACKED_POINTS],
            next_id: 0,
            absent: 0,
        }
    }

    /// Feed one raw sample (framebuffer space); emits only when the contact set or a
    /// tracked position changed.
    pub fn update(&mut self, raw: &[RawPoint]) -> Option<TouchEvent> {
        let mut event = TouchEvent {
            points: [TouchPoint {
                id: 0,
                x: 0,
                y: 0,
                status: TouchStatus::Down,
            }; MAX_TOUCH_POINTS],
            len: 0,
        };
        let mut matched = [None; MAX_TRACKED_POINTS];
        self.assign(raw, &mut matched);
        let mut consumed = [false; MAX_TRACKED_POINTS];
        for slot in matched.iter().flatten() {
            consumed[*slot] = true;
        }
        let mut changed = false;

        for (index, &point) in raw.iter().take(MAX_TRACKED_POINTS).enumerate() {
            let (rx, ry) = (point.x, point.y);
            let point = match matched[index] {
                Some(i) => {
                    let tracker = &mut self.points[i];
                    changed |= tracker.x != rx || tracker.y != ry;
                    tracker.x = rx;
                    tracker.y = ry;
                    tracker.hw = point.hw_id;
                    tracker.gap = 0;
                    TouchPoint {
                        id: tracker.id,
                        x: rx,
                        y: ry,
                        status: TouchStatus::Contact,
                    }
                }
                None => {
                    let id = self.allocate_id();
                    let Some(slot) = self.points.iter().position(|p| !p.active) else {
                        break;
                    };
                    self.points[slot] = TrackerPoint {
                        id,
                        hw: point.hw_id,
                        x: rx,
                        y: ry,
                        active: true,
                        gap: 0,
                    };
                    consumed[slot] = true;
                    changed = true;
                    TouchPoint {
                        id,
                        x: rx,
                        y: ry,
                        status: TouchStatus::Down,
                    }
                }
            };
            event.points[event.len as usize] = point;
            event.len += 1;
        }

        self.confirm_releases(&mut event, &consumed, &mut changed);

        changed.then_some(event)
    }

    fn confirm_releases(
        &mut self,
        event: &mut TouchEvent,
        consumed: &[bool; MAX_TRACKED_POINTS],
        changed: &mut bool,
    ) {
        let pending = self
            .points
            .iter()
            .enumerate()
            .filter(|&(i, p)| p.active && !consumed[i])
            .count();
        for (i, tracker) in self.points.iter_mut().enumerate() {
            if tracker.active && !consumed[i] {
                tracker.gap = tracker.gap.saturating_add(1);
            }
        }
        if pending > 0 {
            self.absent = self.absent.saturating_add(1);
        } else {
            self.absent = 0;
        }

        if self.absent >= RELEASE_CONFIRM_SAMPLES {
            self.absent = 0;
            for (i, tracker) in self.points.iter_mut().enumerate() {
                if tracker.active && !consumed[i] {
                    if (event.len as usize) < MAX_TOUCH_POINTS {
                        event.points[event.len as usize] = TouchPoint {
                            id: tracker.id,
                            x: tracker.x,
                            y: tracker.y,
                            status: TouchStatus::Release,
                        };
                        event.len += 1;
                    }
                    tracker.active = false;
                    *changed = true;
                }
            }
        }
    }

    /// Pairs each raw point with at most one live tracker, nearest first, so a new finger landing
    /// near a tracked one cannot inherit its id. The controller's slot only breaks an exact tie.
    fn assign(&self, raw: &[RawPoint], matched: &mut [Option<usize>; MAX_TRACKED_POINTS]) {
        const PAIRS: usize = MAX_TRACKED_POINTS * MAX_TRACKED_POINTS;
        let mut pairs = [(0u32, 0u8, 0u8); PAIRS];
        let mut len = 0;
        for (ri, &point) in raw.iter().take(MAX_TRACKED_POINTS).enumerate() {
            for (ti, tracker) in self.points.iter().enumerate() {
                if !tracker.active {
                    continue;
                }
                let reach = if tracker.gap == 0 {
                    Self::MAX_REACH_PX
                } else {
                    Self::REACQUIRE_REACH_PX
                };
                let dist = sq_dist(tracker.x, tracker.y, point.x, point.y);
                if dist <= u32::from(reach).pow(2) {
                    pairs[len] = (dist, ri as u8, ti as u8);
                    len += 1;
                }
            }
        }
        for i in 1..len {
            let mut j = i;
            while j > 0 && self.pair_precedes(pairs[j], pairs[j - 1], raw) {
                pairs.swap(j, j - 1);
                j -= 1;
            }
        }
        let mut taken = [false; MAX_TRACKED_POINTS];
        for &(_, ri, ti) in &pairs[..len] {
            let (ri, ti) = (usize::from(ri), usize::from(ti));
            if matched[ri].is_some() || taken[ti] {
                continue;
            }
            matched[ri] = Some(ti);
            taken[ti] = true;
        }
    }

    fn pair_precedes(&self, a: (u32, u8, u8), b: (u32, u8, u8), raw: &[RawPoint]) -> bool {
        a.0 < b.0 || (a.0 == b.0 && self.slot_agrees(a, raw) && !self.slot_agrees(b, raw))
    }

    fn slot_agrees(&self, pair: (u32, u8, u8), raw: &[RawPoint]) -> bool {
        let hw = raw[usize::from(pair.1)].hw_id;
        hw != RawPoint::NO_ID && self.points[usize::from(pair.2)].hw == hw
    }

    fn allocate_id(&mut self) -> u8 {
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            if !self.points.iter().any(|p| p.active && p.id == id) {
                return id;
            }
        }
    }
}

impl Default for TouchContinuity {
    fn default() -> Self {
        Self::new()
    }
}

/// A polled input source scheduled at its own cadence, paired with the aggregator that
/// turns its raw samples into the events the intent layer's `recognize` packages.
pub struct PollEntry {
    source_id: u8,
    key: DemandKey,
    source: Box<dyn InputSource + Send>,
    aggregator: Box<dyn EventAggregator + Send>,
    board_cadence_ms: u64,
    cadence_ms: u64,
    next_at_ms: u64,
    active: bool,
    button: Option<ButtonInfo>,
}

impl PollEntry {
    pub fn new(
        source_id: u8,
        key: DemandKey,
        source: Box<dyn InputSource + Send>,
        aggregator: Box<dyn EventAggregator + Send>,
        cadence_ms: u64,
    ) -> Self {
        Self {
            source_id,
            key,
            source,
            aggregator,
            board_cadence_ms: cadence_ms,
            cadence_ms,
            next_at_ms: cadence_ms,
            active: true,
            button: None,
        }
    }

    /// A board button wired as an interaction source: debounced clicks folded by the device's
    /// [`clicks`] policy at the shared button cadence.
    pub fn button(source_id: u8, button: impl Button + Send + 'static) -> Self {
        Self::button_named(source_id, "button", button)
    }

    /// A board button with the label its board gives it for remote capability reporting.
    pub fn button_named(
        source_id: u8,
        label: &'static str,
        button: impl Button + Send + 'static,
    ) -> Self {
        let mut entry = Self::new(
            source_id,
            DemandKey::INTERACTION,
            Box::new(ButtonScanner::new(button)),
            Box::new(ClickAggregator::default()),
            BUTTON_SCAN_MS,
        );
        entry.button = Some(ButtonInfo {
            id: source_id,
            label,
        });
        entry
    }

    /// The physical button descriptor when this entry is a board button.
    pub const fn button_info(&self) -> Option<ButtonInfo> {
        self.button
    }

    /// Whether the demand wants this source polled.
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Turns polling on or off.
    pub fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        if active {
            self.next_at_ms = 0;
        }
    }

    /// Moves the source's cadence. The board's wiring is the floor in either direction; below it
    /// is refused rather than clamped, because a caller that ignored the floor must not shorten a
    /// source whose debounce windows were measured against it. A reading already scheduled stays.
    pub fn set_cadence_ms(&mut self, cadence_ms: u64) {
        if cadence_ms < self.board_cadence_ms || cadence_ms == self.cadence_ms {
            return;
        }
        self.cadence_ms = cadence_ms;
    }

    /// Passes the switch on to the source behind it.
    pub fn set_collecting(&mut self, now_ms: u64, collecting: bool) {
        self.source.set_demand_collecting(now_ms, collecting);
    }

    /// Whether a latency budget may stretch this source's cadence.
    pub fn accepts_slower_poll(&self) -> bool {
        self.source.accepts_slower_poll()
    }

    pub fn configure_for(
        &mut self,
        wanted: Option<MotionConfig>,
    ) -> Result<Option<MotionConfig>, MotionConfig> {
        self.source.configure_for(wanted)
    }

    /// The wiring-order identity the board assigned this input, driving intent routing (a
    /// button on source `n` targets light instance `n`).
    pub fn source_id(&self) -> u8 {
        self.source_id
    }

    pub const fn key(&self) -> DemandKey {
        self.key
    }

    /// The name the source behind this entry answers to in the overlay.
    pub fn name(&self) -> &'static str {
        self.source.name()
    }

    /// A whole multiple of the shared base tick, which a demand may have stretched.
    pub fn cadence_ms(&self) -> u64 {
        self.cadence_ms
    }

    /// The floor a demand cannot cross, and the value a plan is derived from.
    pub fn board_cadence_ms(&self) -> u64 {
        self.board_cadence_ms
    }

    /// When this source is next due on the shared grid.
    pub fn next_at_ms(&self) -> u64 {
        self.next_at_ms
    }

    /// Poll the source, then fold the raw sample (or the tick that stands in for it)
    /// through the aggregator.
    pub fn poll(&mut self, now_ms: u64) -> Option<InputEvent> {
        match self.source.poll(now_ms) {
            Some(event) => self.aggregator.feed(event, now_ms),
            None => self.aggregator.tick(now_ms),
        }
    }

    /// Poll once and hand over everything the sample resolved, oldest first: two moving
    /// fingers resolve two drags, and taking only the first leaves the second a cadence
    /// behind.
    pub fn poll_all(&mut self, now_ms: u64, emit: &mut dyn FnMut(InputEvent)) {
        if let Some(event) = self.poll(now_ms) {
            emit(event);
        }
        self.aggregator.drain(emit);
    }

    pub fn advance_past(&mut self, now_ms: u64) {
        if self.next_at_ms > now_ms {
            return;
        }
        if self.cadence_ms == 0 {
            self.next_at_ms = now_ms.wrapping_add(1);
            return;
        }
        let behind = now_ms - self.next_at_ms;
        let cells = behind / self.cadence_ms + 1;
        self.next_at_ms = self
            .next_at_ms
            .wrapping_add(cells.wrapping_mul(self.cadence_ms));
    }

    /// Whether the control behind this source is down right now, which the poll cadence
    /// cannot answer between two due readings.
    pub fn held(&self) -> bool {
        self.source.held()
    }
}

/// Device-side recognition for raw press/release edges, sharing the click policy with
/// physical buttons while leaving hold duration and click folding on the device.
pub struct ButtonRecognizer {
    pressed_since_ms: Option<u64>,
    clicks: ClickAggregator,
}

impl ButtonRecognizer {
    pub fn new() -> Self {
        Self {
            pressed_since_ms: None,
            clicks: ClickAggregator::default(),
        }
    }

    /// Records a down edge; a duplicate down is ignored.
    pub fn press(&mut self, now_ms: u64) -> bool {
        if self.pressed_since_ms.is_some() {
            return false;
        }
        self.pressed_since_ms = Some(now_ms);
        true
    }

    /// Turns the held duration into a click or long-press and folds it through the click policy.
    pub fn release(&mut self, now_ms: u64, emit: &mut dyn FnMut(InputEvent)) -> bool {
        let Some(pressed_at) = self.pressed_since_ms.take() else {
            return false;
        };
        let event = if now_ms.saturating_sub(pressed_at) >= LONG_PRESS_MS {
            ButtonEvent::LongPress
        } else {
            ButtonEvent::Click
        };
        if let Some(out) = self.clicks.feed(InputEvent::Button(event), now_ms) {
            emit(out);
        }
        self.clicks.drain(emit);
        true
    }

    /// Expires any click sequence waiting inside the device click window.
    pub fn tick(&mut self, now_ms: u64, emit: &mut dyn FnMut(InputEvent)) {
        while let Some(out) = self.clicks.tick(now_ms) {
            emit(out);
        }
        self.clicks.drain(emit);
    }

    /// Drops a held press and any pending click without producing an action.
    pub fn cancel(&mut self) {
        self.pressed_since_ms = None;
        self.clicks = ClickAggregator::default();
    }

    pub const fn held(&self) -> bool {
        self.pressed_since_ms.is_some()
    }
}

impl Default for ButtonRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

/// Debounced button scanner, distinguishing clicks from long-presses by hold duration.
pub struct ButtonScanner<B: Button> {
    button: B,
    pressed: bool,
    held_since_ms: u64,
    same_count: u32,
}

impl<B: Button> ButtonScanner<B> {
    pub fn new(button: B) -> Self {
        Self {
            button,
            pressed: false,
            held_since_ms: 0,
            same_count: 0,
        }
    }

    fn read(&mut self, now_ms: u64) -> Option<ButtonEvent> {
        let raw = self.button.is_pressed();

        if raw == self.pressed {
            self.same_count = 0;
            return None;
        }

        self.same_count += 1;
        if self.same_count < DEBOUNCE_SAMPLES {
            return None;
        }

        self.same_count = 0;
        self.pressed = raw;

        if raw {
            self.held_since_ms = now_ms;
            None
        } else {
            let held = now_ms.saturating_sub(self.held_since_ms);
            Some(if held >= LONG_PRESS_MS {
                ButtonEvent::LongPress
            } else {
                ButtonEvent::Click
            })
        }
    }
}

impl<B: Button> InputSource for ButtonScanner<B> {
    fn name(&self) -> &'static str {
        "button"
    }

    fn poll(&mut self, now_ms: u64) -> Option<InputEvent> {
        self.read(now_ms).map(InputEvent::Button)
    }

    fn held(&self) -> bool {
        self.pressed || self.button.is_pressed()
    }
}

#[cfg(test)]
mod tests;
