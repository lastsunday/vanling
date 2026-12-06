//! Scroll state for a page whose content outgrows its box: offsets, the fling after release, the
//! edge bounce, and the travel a thumb needs. A page measures its regions once, then drives them
//! with [`ScrollState::scroll`] and advances them with [`ScrollState::tick`].

use iot_core::drivers::input::{GestureEvent, InputEvent, SwipeDirection};
use iot_core::ui::{Layout, Rect, ScrollId, ScrollInfo, Ui};

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::model::ScrollBarMode;
use crate::shared::ui::interaction::pointer::MAX_LEASES;

/// A scroll frame blits the pixels already in the buffer and ships only the exposed strips,
/// so it fits the frame loop's 20 ms cadence; the shared 40 ms floor made a drag update once
/// every two frames, which read as a stutter.
pub const REPAINT_MS: u64 = 20;

/// The least release speed that starts a fling, in px/s.
pub const FLING_MIN_PX_S: u16 = 250;

/// The fastest a fling starts, whatever the swipe measured.
pub const FLING_MAX_PX_S: u16 = 1600;

/// The speed a glide stops at, in px/s.
pub const STOP_PX_S: i16 = 150;

/// Lines one swipe steps before the fling takes over.
pub const STEP_LINES: i8 = 3;

/// Pixels one line of the panel's default face occupies; a taller face says so with `set_line_px`.
pub const LINE_PX: i16 = iot_core::ui::panel::LINE as i16;

/// The layout-neutral switches a page sets for all its regions: edge bounce, the bar's mode,
/// and the pull threshold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollConfig {
    pub bounce: bool,
    pub bar: ScrollBarMode,
    /// How far past the top edge a page reads as a refresh pull, in px. `0` disables the
    /// gesture, and a region whose content fits stays immovable.
    pub pull: i16,
}

impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            bounce: true,
            bar: ScrollBarMode::Auto,
            pull: 0,
        }
    }
}

/// How long an auto bar stays fully opaque after the box stops, in milliseconds.
pub const BAR_HOLD_MS: u16 = 600;

/// How long the auto bar then takes to fade out, in milliseconds.
pub const BAR_FADE_MS: u16 = 300;

/// The most a region may be pulled past its top edge: the pull threshold, or a quarter viewport.
fn top_limit(config: ScrollConfig, viewport: i16, max: i16) -> i32 {
    if config.pull > 0 {
        (i32::from(viewport) / 4).max(i32::from(config.pull))
    } else if config.bounce && max > 0 {
        i32::from(viewport) / 4
    } else {
        0
    }
}

/// The live state of `N` named regions: where each shows, and how fast it is still moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollState<const N: usize> {
    areas: [ScrollInfo; N],
    velocity: [i16; N],
    line_px: [i16; N],
    held: [bool; N],
    /// How long each region's auto bar has left before it is gone, in milliseconds.
    bar_ms: [u16; N],
    config: ScrollConfig,
}

impl<const N: usize> Default for ScrollState<N> {
    fn default() -> Self {
        Self {
            areas: [ScrollInfo::default(); N],
            velocity: [0; N],
            line_px: [LINE_PX; N],
            held: [false; N],
            bar_ms: [0; N],
            config: ScrollConfig::default(),
        }
    }
}

impl<const N: usize> ScrollState<N> {
    /// Reads each region's rectangle and travel out of a laid-out declaration.
    pub fn measure(&mut self, ui: &Ui<'_, '_>, ids: [ScrollId; N], config: ScrollConfig) {
        for (area, id) in self.areas.iter_mut().zip(ids) {
            *area = ui.scroll_info(id).unwrap_or_default();
        }
        self.velocity = [0; N];
        self.bar_ms = [0; N];
        self.config = config;
    }

    /// Reads one region's box and content extent without a declaration: a page that paints
    /// its own rows, rather than declaring one node per row.
    pub fn measure_box(&mut self, rect: Rect, content: i16, config: ScrollConfig) {
        if let Some(slot) = self.areas.first_mut() {
            *slot = ScrollInfo {
                id: ScrollId::new(1),
                rect,
                offset: 0,
                content: content.max(0),
                viewport: rect.h.max(0) as i16,
            };
        }
        self.velocity = [0; N];
        self.bar_ms = [0; N];
        self.config = config;
    }

    /// Refreshes one region's box and travel from a fresh layout, keeping its offset and any
    /// glide: the page remeasures the frame it just declared.
    pub fn remeasure_at(&mut self, index: usize, area: Option<ScrollInfo>) {
        let Some(slot) = self.areas.get_mut(index) else {
            return;
        };
        let Some(area) = area else {
            // A page that stops declaring a region (focus mode) must forget its box: a stale
            // rect lets the next drag claim pixels the frame no longer paints. The offset stays
            // so leaving focus returns to the same place.
            slot.id = ScrollId::default();
            slot.rect = Rect::default();
            slot.content = 0;
            slot.viewport = 0;
            self.velocity[index] = 0;
            self.held[index] = false;
            self.bar_ms[index] = 0;
            return;
        };
        slot.id = area.id;
        slot.rect = area.rect;
        slot.content = area.content;
        slot.viewport = area.viewport;
    }

    pub fn areas(&self) -> &[ScrollInfo; N] {
        &self.areas
    }

    /// Stops every glide without moving the offsets: a touch on a moving box means "stay".
    pub fn stop(&mut self) {
        self.velocity = [0; N];
        self.held = [false; N];
    }

    /// Gives up a held region without a fling or a line step: the gesture became the page's.
    pub fn let_go(&mut self, area: u8) {
        let index = usize::from(area);
        if index >= N {
            return;
        }
        self.held[index] = false;
        self.velocity[index] = 0;
    }

    /// The height of one line in `area`, which a swipe steps by.
    pub fn set_line_px(&mut self, area: u8, px: i16) {
        if let Some(slot) = self.line_px.get_mut(usize::from(area)) {
            *slot = px.max(1);
        }
    }

    pub fn config(&self) -> ScrollConfig {
        self.config
    }

    pub fn set_config(&mut self, config: ScrollConfig) {
        self.config = config;
    }

    /// Whether any region's auto bar still has time left: the frame keeps ticking through hold
    /// and fade.
    pub fn bar_active(&self) -> bool {
        self.areas
            .iter()
            .zip(&self.bar_ms)
            .any(|(area, ms)| area.max() > 0 && *ms > 0)
    }

    /// One region's bar opacity: `On` is solid, `Off` is clear, and `Auto` fades that region
    /// over its last [`BAR_FADE_MS`] after holding for [`BAR_HOLD_MS`]. Each region has its own
    /// timer, so a region that never moved keeps its bar hidden.
    pub fn bar_alpha(&self, index: usize, mode: ScrollBarMode) -> u8 {
        let Some(&ms) = self.bar_ms.get(index) else {
            return 0;
        };
        match mode {
            ScrollBarMode::Off => 0,
            ScrollBarMode::On => 0xFF,
            ScrollBarMode::Auto if ms > 0 && ms < BAR_FADE_MS => {
                (u32::from(ms) * 0xFF / u32::from(BAR_FADE_MS)) as u8
            }
            ScrollBarMode::Auto if ms > 0 => 0xFF,
            ScrollBarMode::Auto => 0,
        }
    }

    /// The region a panel point falls in, as the index the intents name it by.
    pub fn area_at(&self, x: i32, y: i32) -> Option<u8> {
        self.areas
            .iter()
            .position(|area| !area.id.is_none() && area.rect.contains(x, y))
            .and_then(|index| u8::try_from(index).ok())
    }

    /// Steps `lines` and starts a fling at `speed`, which is what one swipe asks for.
    pub fn scroll(&mut self, area: u8, lines: i8, speed: u16) {
        let index = usize::from(area);
        if index >= N {
            return;
        }
        let slot = self.areas[index];
        if slot.id.is_none() {
            return;
        }
        self.held[index] = false;
        let max = i32::from(slot.max());
        let limit = top_limit(self.config, slot.viewport, slot.max());
        if max == 0 && limit == 0 {
            self.areas[index].offset = 0;
            self.velocity[index] = 0;
            return;
        }
        let bottom = self.bottom_limit(slot);
        let line_px = self.line_px[index];
        let moved = i32::from(slot.offset) + i32::from(lines) * i32::from(line_px);
        let offset = moved.clamp(-limit, max + bottom) as i16;
        let speed = i16::try_from(speed.min(FLING_MAX_PX_S)).unwrap_or(i16::MAX);
        let velocity = if speed >= FLING_MIN_PX_S as i16 {
            if lines < 0 { -speed } else { speed }
        } else {
            0
        };
        if offset != slot.offset || velocity != 0 {
            self.bar_ms[index] = BAR_HOLD_MS + BAR_FADE_MS;
        }
        self.areas[index].offset = offset;
        self.velocity[index] = velocity;
    }

    /// Moves a region by `delta` pixels with the finger down; past an edge the travel is halved.
    pub fn drag(&mut self, area: u8, delta: i16) {
        let index = usize::from(area);
        if index >= N {
            return;
        }
        let slot = self.areas[index];
        if slot.id.is_none() {
            return;
        }
        self.held[index] = true;
        self.velocity[index] = 0;
        let max = i32::from(slot.max());
        let top = top_limit(self.config, slot.viewport, slot.max());
        if max == 0 && top == 0 {
            self.areas[index].offset = 0;
            return;
        }
        let bottom = self.bottom_limit(slot);
        let offset = i32::from(slot.offset);
        let delta = i32::from(delta);
        let target = offset + delta;
        let damped = if delta > 0 && target > max {
            if offset >= max {
                offset + delta / 2
            } else {
                max + (target - max) / 2
            }
        } else if delta < 0 && target < 0 {
            if offset <= 0 {
                offset + delta / 2
            } else {
                target / 2
            }
        } else {
            target
        };
        let offset = damped.clamp(-top, max + bottom) as i16;
        if offset != slot.offset {
            self.bar_ms[index] = BAR_HOLD_MS + BAR_FADE_MS;
        }
        self.areas[index].offset = offset;
    }

    /// Lets go at `speed` px/s: below the fling threshold the region just comes home.
    pub fn fling(&mut self, area: u8, speed: i16) {
        let index = usize::from(area);
        if index >= N || self.areas[index].id.is_none() {
            return;
        }
        self.held[index] = false;
        let cap = FLING_MAX_PX_S as i16;
        let speed = speed.clamp(-cap, cap);
        let velocity = if speed.unsigned_abs() >= FLING_MIN_PX_S {
            speed
        } else {
            0
        };
        let area = self.areas[index];
        if velocity != 0
            || i32::from(area.offset) < 0
            || i32::from(area.offset) > i32::from(area.max())
        {
            self.bar_ms[index] = BAR_HOLD_MS + BAR_FADE_MS;
        }
        self.velocity[index] = velocity;
    }

    /// Advances every region one frame: the glide decays, an edge gives, a bounce comes home.
    pub fn tick(&mut self, step_ms: u16) {
        for index in 0..N {
            let area = self.areas[index];
            if area.id.is_none() {
                continue;
            }
            if self.held[index] {
                if self.bar_ms[index] > 0 {
                    self.bar_ms[index] = BAR_HOLD_MS + BAR_FADE_MS;
                }
                continue;
            }
            let max = i32::from(area.max());
            let top = top_limit(self.config, area.viewport, area.max());
            let bottom = self.bottom_limit(area);
            let mut offset = i32::from(area.offset);
            let mut velocity = i32::from(self.velocity[index]);

            if velocity != 0 {
                offset += velocity * i32::from(step_ms) / 1000;
                velocity -= velocity / 8;
                if (velocity > 0 && offset > max) || (velocity < 0 && offset < 0) {
                    velocity -= velocity / 2;
                }
                if velocity.abs() < i32::from(STOP_PX_S) {
                    velocity = 0;
                }
                offset = offset.clamp(-top, max + bottom);
            }

            if velocity == 0 && !(0..=max).contains(&offset) {
                let edge = offset.clamp(0, max);
                let gap = edge - offset;
                offset = if gap.abs() <= 1 {
                    edge
                } else {
                    offset + gap / 2
                };
            }

            self.velocity[index] = velocity as i16;
            self.areas[index].offset = offset as i16;
            if velocity != 0 || offset < 0 || offset > max {
                self.bar_ms[index] = BAR_HOLD_MS + BAR_FADE_MS;
            } else {
                self.bar_ms[index] = self.bar_ms[index].saturating_sub(step_ms);
            }
        }
    }

    /// Whether any region still has to move: a glide in flight or a bounce on its way home.
    pub fn moving(&self) -> bool {
        self.areas
            .iter()
            .zip(&self.velocity)
            .zip(&self.held)
            .any(|((area, velocity), held)| {
                !area.id.is_none()
                    && !*held
                    && (*velocity != 0
                        || area.offset < 0
                        || i32::from(area.offset) > i32::from(area.max()))
            })
    }

    /// Drops every offset and glide: the page is no longer shown.
    pub fn reset(&mut self) {
        for area in &mut self.areas {
            area.offset = 0;
        }
        self.velocity = [0; N];
        self.held = [false; N];
        self.bar_ms = [0; N];
    }

    /// Sets a region's content extent after measurement, for a page whose rows grow or
    /// shrink; the offset comes back inside the new travel.
    pub fn set_content(&mut self, area: u8, content: i16) {
        let Some(slot) = self.areas.get_mut(usize::from(area)) else {
            return;
        };
        if slot.id.is_none() {
            return;
        }
        slot.content = content.max(0);
        let top = top_limit(self.config, slot.viewport, slot.max());
        slot.offset = i32::from(slot.offset).clamp(-top, i32::from(slot.max())) as i16;
    }

    /// How far past the top edge a region is pulled, in px; `0` at rest.
    pub fn pull(&self, area: u8) -> i16 {
        self.areas
            .get(usize::from(area))
            .map_or(0, |slot| (-slot.offset).max(0))
    }

    /// How far past the bottom edge a region may go: a quarter viewport, or zero if it fits
    /// or bounce is off.
    fn bottom_limit(&self, area: ScrollInfo) -> i32 {
        if self.config.bounce && area.max() > 0 {
            i32::from(area.viewport) / 4
        } else {
            0
        }
    }
}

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
pub const DRAG_SLOP: i16 = iot_core::ui::panel::GLYPH as i16 - 1;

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
struct Halt {
    id: u8,
    moved: bool,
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

/// One finger dragging a control sideways. The page owns the preview; the box only keeps the
/// origin so the next sample reports travel from where the finger landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slide {
    id: u8,
    tag: u16,
    x0: i16,
}

/// What the scroll box itself makes of one input: the page never sees these, only the answers
/// it is handed back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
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

/// A page's `N` scroll boxes and the fingers working them: the page composes this field and
/// hands it each input, so the runtime owns no offsets and no page changes its face for one.
///
/// A press over a control is remembered rather than claimed. The first sample past
/// [`DRAG_SLOP`] decides the axis: mostly vertical claims the region under the press and
/// replays the travel already made; mostly horizontal over a slide control is handed to the
/// page, which owns the live offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scroll<const N: usize = 1> {
    state: ScrollState<N>,
    /// One claim per finger: two regions can be worked at once, and a region already held keeps
    /// the finger it has.
    drag: [Option<Drag>; MAX_LEASES],
    /// One remembered touch-down per finger: a second finger must not rewrite the first one's
    /// origin while that finger is still travelling.
    press: [Option<Press>; MAX_LEASES],
    slide: [Option<Slide>; MAX_LEASES],
    /// The finger that touched a moving box: its lift taps only when it never travelled.
    halt: Option<Halt>,
}

impl<const N: usize> Default for Scroll<N> {
    fn default() -> Self {
        Self {
            state: ScrollState::default(),
            drag: [None; MAX_LEASES],
            press: [None; MAX_LEASES],
            slide: [None; MAX_LEASES],
            halt: None,
        }
    }
}

impl<const N: usize> Scroll<N> {
    /// Reads the regions out of a laid-out declaration with the default config.
    pub fn measure_declared(&mut self, ui: &Ui<'_, '_>) {
        self.measure(ui, area_ids(), ScrollConfig::default());
    }

    /// Reads the regions the page declared, as `ScrollId::new(index + 1)`.
    pub fn measure(&mut self, ui: &Ui<'_, '_>, ids: [ScrollId; N], config: ScrollConfig) {
        self.state.measure(ui, ids, config);
    }

    /// Refreshes every region's box from the layout the painter just produced, keeping the
    /// offsets and any glide.
    pub fn remeasure(&mut self, layout: &Layout) {
        for index in 0..N {
            let id = area_id(index);
            self.state.remeasure_at(index, layout.scroll(id));
        }
    }

    pub fn area(&self) -> ScrollInfo {
        self.state.areas()[0]
    }

    pub fn areas(&self) -> &[ScrollInfo; N] {
        self.state.areas()
    }

    pub fn config(&self) -> ScrollConfig {
        self.state.config()
    }

    pub fn set_config(&mut self, config: ScrollConfig) {
        self.state.set_config(config);
    }

    pub fn bar_active(&self) -> bool {
        self.state.bar_active()
    }

    pub fn bar_alpha(&self, index: usize, mode: ScrollBarMode) -> u8 {
        self.state.bar_alpha(index, mode)
    }

    pub fn set_line_px(&mut self, area: u8, px: i16) {
        self.state.set_line_px(area, px);
    }

    pub fn drag(&mut self, area: u8, delta: i16) {
        self.state.drag(area, delta);
    }

    pub fn fling(&mut self, area: u8, speed: i16) {
        self.state.fling(area, speed);
    }

    pub fn scroll(&mut self, area: u8, lines: i8, speed: u16) {
        self.state.scroll(area, lines, speed);
    }

    pub fn moving(&self) -> bool {
        self.state.moving()
    }

    pub fn tick(&mut self, step_ms: u16) {
        self.state.tick(step_ms);
    }

    pub fn area_at(&self, x: i32, y: i32) -> Option<u8> {
        self.state.area_at(x, y)
    }

    /// The region the finger already works, if any.
    fn tracked(&self, id: u8) -> Option<u8> {
        self.drag
            .iter()
            .flatten()
            .find(|drag| drag.id == id)
            .map(|drag| drag.area)
    }

    /// The slot holding the finger's claim, so a lift can take it back out.
    fn drag_slot(&mut self, id: u8) -> Option<&mut Option<Drag>> {
        self.drag
            .iter_mut()
            .find(|slot| slot.is_some_and(|drag| drag.id == id))
    }

    /// Whether another finger already holds `area`.
    fn held(&self, area: u8) -> bool {
        self.drag.iter().flatten().any(|drag| drag.area == area)
    }

    /// Whether this finger has a touch-down still remembered in the box.
    pub fn holds(&self, id: u8) -> bool {
        self.press(id).is_some()
    }

    /// Whether this finger already owns the gesture: a scroll or slide in flight, or the touch
    /// that stopped a glide. The page must not read that finger's lift as a tap unless the
    /// touch never travelled.
    pub fn owns(&self, id: u8) -> bool {
        self.tracked(id).is_some()
            || self.slide(id).is_some()
            || self.halt.is_some_and(|halt| halt.id == id)
    }

    /// Stops the glide and remembers whose touch did it: its lift taps only if it never moved.
    pub fn stop(&mut self, id: u8) {
        self.state.stop();
        self.drop_press(id);
        self.halt = Some(Halt { id, moved: false });
    }

    /// Gives up this finger's claim without a fling or a line step: the gesture became the
    /// page's own, and its lift belongs to the page too.
    pub fn let_go(&mut self, id: u8) {
        if let Some(drag) = self.drag_slot(id).and_then(Option::take) {
            self.state.let_go(drag.area);
        }
        self.drop_press(id);
        self.drop_slide(id);
        if self.halt.is_some_and(|halt| halt.id == id) {
            self.halt = None;
        }
    }

    /// The page is no longer shown: drop every offset and every finger.
    pub fn reset(&mut self) {
        self.state.reset();
        self.drag = [None; MAX_LEASES];
        self.press = [None; MAX_LEASES];
        self.slide = [None; MAX_LEASES];
        self.halt = None;
    }

    /// Puts the first box at `offset`, for tests that need a control below the fold on screen.
    #[cfg(test)]
    pub(crate) fn park(&mut self, offset: i16) {
        let delta = offset.wrapping_sub(self.state.areas()[0].offset);
        self.state.drag(0, delta);
    }

    /// The one input entry. `claimed` is what the page's own sources made of the event; the
    /// box answers with the intent the page still has to handle, or `None` when it took the
    /// input for itself (a drag, a fling, a lift it owns).
    pub fn feed(
        &mut self,
        op: &InputIntent,
        layout: &Layout,
        claimed: Option<GestureIntent>,
    ) -> Option<GestureIntent> {
        if let InputEvent::Gesture(GestureEvent::Press { id, x, y }) = op.event
            && self.moving()
        {
            // The touch stops the glide and still reads as a press: a lift without travel taps
            // the control the finger landed on, not the row that slid under it.
            self.stop(id);
            let (px, py) = (i32::from(x), i32::from(y));
            let tag = layout.at(px, py).unwrap_or(0);
            if !layout.blocked(px, py) && (tag != 0 || self.area_at(px, py).is_some()) {
                self.apply(Act::Press { id, tag, x, y });
            }
            return None;
        }
        if let Some(halt) = self.halt
            && op.id() == Some(halt.id)
        {
            let lift = matches!(op.event, InputEvent::Gesture(GestureEvent::Tap { .. }));
            if lift && !halt.moved {
                // The stop did not travel: hand the lift to the page as the tap it is.
                self.halt = None;
            } else if matches!(op.event, InputEvent::Gesture(GestureEvent::Drag { .. })) {
                self.halt = Some(Halt {
                    moved: true,
                    ..halt
                });
            }
        }
        if !op.id().is_some_and(|id| self.owns(id))
            && let Some(intent) = claimed
        {
            self.forget(op.id());
            return Some(intent);
        }
        let act = self.sample(op, layout)?;
        let intent = match act {
            Act::Slide { id, tag, dx, x } => Some(GestureIntent::Slide {
                id,
                tag,
                dx,
                x,
                rect: layout.rect(tag).unwrap_or_default(),
            }),
            Act::SlideEnd { id, tag, dx, x } => Some(GestureIntent::SlideEnd {
                id,
                tag,
                dx,
                x,
                rect: layout.rect(tag).unwrap_or_default(),
            }),
            _ => None,
        };
        self.apply(act);
        intent
    }

    /// Hands the page's answer back: the box keeps no claim on a finger the page spoke for.
    fn forget(&mut self, id: Option<u8>) {
        let Some(id) = id else {
            return;
        };
        self.drop_press(id);
        if self.halt.is_some_and(|halt| halt.id == id) {
            self.halt = None;
        }
    }

    fn press(&self, id: u8) -> Option<Press> {
        self.press
            .iter()
            .flatten()
            .find(|press| press.id == id)
            .copied()
    }

    fn remember_press(&mut self, press: Press) {
        if let Some(slot) = self
            .press
            .iter_mut()
            .find(|slot| slot.is_some_and(|held| held.id == press.id))
        {
            *slot = Some(press);
            return;
        }
        if let Some(slot) = self.press.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(press);
            return;
        }
        self.press[MAX_LEASES - 1] = Some(press);
    }

    fn take_press(&mut self, id: u8) -> Option<Press> {
        let slot = self
            .press
            .iter_mut()
            .find(|slot| slot.is_some_and(|held| held.id == id))?;
        slot.take()
    }

    fn drop_press(&mut self, id: u8) {
        self.take_press(id);
    }

    fn slide(&self, id: u8) -> Option<Slide> {
        self.slide
            .iter()
            .flatten()
            .find(|slide| slide.id == id)
            .copied()
    }

    fn remember_slide(&mut self, slide: Slide) {
        if let Some(slot) = self
            .slide
            .iter_mut()
            .find(|slot| slot.is_some_and(|held| held.id == slide.id))
        {
            *slot = Some(slide);
            return;
        }
        if let Some(slot) = self.slide.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(slide);
            return;
        }
        self.slide[MAX_LEASES - 1] = Some(slide);
    }

    fn drop_slide(&mut self, id: u8) {
        if let Some(slot) = self
            .slide
            .iter_mut()
            .find(|slot| slot.is_some_and(|held| held.id == id))
        {
            *slot = None;
        }
    }

    /// Takes the finger's claim on a region; the first finger on a region wins until it lifts.
    fn claim(&mut self, id: u8, area: u8, y: i16, at_ms: u32) -> bool {
        if self.tracked(id).is_some() || self.held(area) || self.slide.iter().any(Option::is_some) {
            return false;
        }
        let Some(slot) = self.drag.iter_mut().find(|slot| slot.is_none()) else {
            return false;
        };
        self.state.drag(area, 0);
        *slot = Some(Drag::new(id, area, y, at_ms));
        true
    }

    fn release(&mut self, id: u8, area: u8, lines: i8, speed: u16, at_ms: Option<u32>) {
        self.drop_press(id);
        if self.halt.is_some_and(|halt| halt.id == id) {
            self.halt = None;
        }
        self.drop_slide(id);
        if let Some(slot) = self.drag_slot(id)
            && let Some((area, speed)) = lift(slot, id, at_ms)
        {
            self.state.fling(area, speed);
        }
        self.state
            .scroll(area, lines, if lines == 0 { 0 } else { speed });
    }

    fn apply(&mut self, act: Act) {
        match act {
            Act::Press { id, tag, x, y, .. } => {
                let x = i16::try_from(x).unwrap_or(i16::MAX);
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                self.remember_press(Press { id, tag, x, y });
                if tag == 0
                    && let Some(area) = self.area_at(i32::from(x), i32::from(y))
                {
                    self.claim(id, area, y, 0);
                    self.drop_press(id);
                }
            }
            Act::Grab { id, area, y } => {
                self.drop_press(id);
                self.claim(id, area, y, 0);
            }
            Act::Drag {
                id, x, y, at_ms, ..
            } => {
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                if let Some(drag) = self.drag.iter_mut().flatten().find(|drag| drag.id == id) {
                    let delta = drag.step(y, at_ms);
                    self.state.drag(drag.area, delta);
                } else if let Some(press) = self.take_press(id) {
                    if let Some(area) = self.area_at(i32::from(press.x), i32::from(press.y)) {
                        let free = self.drag.iter().position(Option::is_none);
                        if let Some(index) = free
                            && !self.held(area)
                        {
                            self.state.drag(area, 0);
                            let mut drag = Drag::new(id, area, press.y, 0);
                            let delta = drag.step(y, at_ms);
                            self.state.drag(area, delta);
                            self.drag[index] = Some(drag);
                        }
                    }
                } else if let Some(area) = self.area_at(i32::from(x), i32::from(y)) {
                    self.claim(id, area, y, at_ms);
                }
            }
            Act::Slide { id, tag, .. } => {
                if self.slide(id).is_none()
                    && let Some(x0) = self
                        .take_press(id)
                        .filter(|press| press.tag == tag)
                        .map(|press| press.x)
                {
                    self.remember_slide(Slide { id, tag, x0 });
                }
            }
            Act::SlideEnd { id, .. } => {
                self.drop_slide(id);
                self.drop_press(id);
            }
            Act::Release {
                id,
                area,
                lines,
                speed,
                at_ms,
                ..
            } => self.release(id, area, lines, speed, at_ms),
        }
    }

    /// The act the box claims from one raw event. `layout` says which control was hit and
    /// whether it takes a sideways drag of its own; the box remembers the rest.
    fn sample(&self, op: &InputIntent, layout: &Layout) -> Option<Act> {
        let act = Some;
        // The region belongs to one finger: another finger's lift must not release it.
        let area = |x: u16, y: u16| {
            let (x, y) = (i32::from(x), i32::from(y));
            if layout.blocked(x, y) {
                None
            } else {
                self.area_at(x, y)
            }
        };
        let hit = |x: i32, y: i32| layout.at(x, y).unwrap_or(0);
        let slide = |x: i32, y: i32| layout.slides(x, y);
        match op.event {
            InputEvent::Gesture(GestureEvent::Tap {
                id, x, y, at_ms, ..
            }) => {
                if let Some(open) = self.slide(id) {
                    return act(Act::SlideEnd {
                        id,
                        tag: open.tag,
                        dx: 0,
                        x,
                    });
                }
                if let Some(area) = self.tracked(id) {
                    return act(Act::Release {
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
                    return act(Act::Release {
                        id,
                        area: area(x, y).unwrap_or(0),
                        lines: 0,
                        speed: 0,
                        at_ms: Some(at_ms),
                        x,
                        y,
                    });
                }
                None
            }
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                let tag = hit(i32::from(x), i32::from(y));
                if tag == 0 && area(x, y).is_none() {
                    return None;
                }
                act(Act::Press { id, tag, x, y })
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                if self.tracked(id).is_some() {
                    return act(Act::Drag { id, x, y, at_ms });
                }
                if let Some(open) = self.slide(id) {
                    let dx = i32::from(x) - i32::from(open.x0);
                    return act(Act::Slide {
                        id,
                        tag: open.tag,
                        dx: clamp(dx),
                        x,
                    });
                }
                if let Some(press) = self.press(id) {
                    let dx = i32::from(x) - i32::from(press.x);
                    let dy = i32::from(y) - i32::from(press.y);
                    let slides = slide(i32::from(press.x), i32::from(press.y));
                    // A slide control follows the finger from its first sample: a tap's
                    // jitter must not turn into a scroll of the box under it.
                    if press.tag != 0 && slides && dx.abs() >= dy.abs() {
                        return act(Act::Slide {
                            id,
                            tag: press.tag,
                            dx: clamp(dx),
                            x,
                        });
                    }
                    if dx.abs() < i32::from(DRAG_SLOP) && dy.abs() < i32::from(DRAG_SLOP) {
                        return None;
                    }
                    return act(Act::Drag { id, x, y, at_ms });
                }
                if let Some(area) = area(x, y) {
                    return act(Act::Grab {
                        id,
                        area,
                        y: i16::try_from(y).unwrap_or(i16::MAX),
                    });
                }
                if layout.blocked(i32::from(x), i32::from(y)) {
                    return None;
                }
                act(Act::Drag { id, x, y, at_ms })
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
            }) => {
                if let Some(open) = self.slide(id) {
                    return act(Act::SlideEnd {
                        id,
                        tag: open.tag,
                        dx: clamp(i32::from(end_x) - i32::from(open.x0)),
                        x: end_x,
                    });
                }
                if matches!(direction, SwipeDirection::Left | SwipeDirection::Right) {
                    let tag = hit(i32::from(x), i32::from(y));
                    if tag != 0 && slide(i32::from(x), i32::from(y)) {
                        return act(Act::SlideEnd {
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
                    .or_else(|| area(end_x, end_y))
                    .or_else(|| area(x, y));
                let area = match area {
                    Some(area) => area,
                    None if self.halt.is_some_and(|halt| halt.id == id) => 0,
                    None => return None,
                };
                act(Act::Release {
                    id,
                    area,
                    lines,
                    speed,
                    at_ms: Some(at_ms),
                    x,
                    y,
                })
            }
            InputEvent::Gesture(GestureEvent::LongPress { id, x, y, .. }) => {
                if let Some(open) = self.slide(id) {
                    return act(Act::SlideEnd {
                        id,
                        tag: open.tag,
                        dx: 0,
                        x,
                    });
                }
                let area = match self.tracked(id).or_else(|| area(x, y)) {
                    Some(area) => area,
                    None if self.halt.is_some_and(|halt| halt.id == id) => 0,
                    None => return None,
                };
                act(Act::Release {
                    id,
                    area,
                    lines: 0,
                    speed: 0,
                    at_ms: None,
                    x,
                    y,
                })
            }
            _ => None,
        }
    }
}

fn area_id(index: usize) -> ScrollId {
    ScrollId::new(u16::try_from(index + 1).unwrap_or(u16::MAX))
}

fn area_ids<const N: usize>() -> [ScrollId; N] {
    core::array::from_fn(area_id)
}

fn clamp(value: i32) -> i16 {
    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::{BoxConstraints, PX, Screen, Style, Ui};

    const AREA: ScrollId = ScrollId::new(1);

    /// One region, 40 px tall over `content` px of run, measured the way a page measures.
    fn state(content: i16, config: ScrollConfig) -> ScrollState<1> {
        let mut ui = Ui::headless(100, 40, Screen::default());
        ui.scroll(Style::new().height(40).scroll_area(AREA), |ui| {
            ui.node(Style::new().height(content));
        });
        ui.layout(BoxConstraints::tight(100 * PX, 40 * PX));
        let mut state = ScrollState::default();
        state.measure(&ui, [AREA], config);
        state
    }

    fn settle(state: &mut ScrollState<1>) -> i16 {
        for _ in 0..1_000 {
            if !state.moving() {
                return state.areas()[0].offset;
            }
            state.tick(20);
        }
        panic!("the scroll never came to rest");
    }

    #[test]
    fn a_swipe_speed_is_its_average_over_the_whole_gesture() {
        assert_eq!(fling_speed(120, 100), 1200);
        assert_eq!(fling_speed(0, 100), 0);
        assert_eq!(fling_speed(10, 0), 0);
        assert_eq!(
            fling_speed(2_000, 100),
            FLING_MAX_PX_S,
            "a fast flick is capped"
        );
    }

    #[test]
    fn a_fling_glides_for_a_share_of_its_release_speed() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, STEP_LINES, 1_600);
        assert_eq!(state.areas()[0].offset, 36, "the swipe steps first");
        let rest = settle(&mut state);
        let glide = i32::from(rest - 36);
        assert!(
            (220..=290).contains(&glide),
            "a 1600 px/s fling travelled {glide} px"
        );
    }

    #[test]
    fn a_downward_swipe_at_the_top_comes_home_to_the_top() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, -STEP_LINES, 1_600);
        assert_eq!(state.velocity[0], -1_600, "the fling follows the swipe");
        assert_eq!(settle(&mut state), 0);
    }

    #[test]
    fn a_downward_swipe_below_the_top_moves_up() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, STEP_LINES, 0);
        let before = state.areas()[0].offset;
        state.scroll(0, -STEP_LINES, 1_600);
        assert_eq!(state.areas()[0].offset, before - 36);
        assert_eq!(state.velocity[0], -1_600);
        assert_eq!(settle(&mut state), 0);
    }

    #[test]
    fn a_drag_follows_the_finger_and_damps_past_the_edge() {
        let mut state = state(100, ScrollConfig::default());
        state.drag(0, 30);
        assert_eq!(state.areas()[0].offset, 30);
        state.drag(0, 100);
        assert_eq!(
            state.areas()[0].offset,
            70,
            "the edge gives a quarter viewport"
        );
        state.drag(0, 100);
        assert_eq!(state.areas()[0].offset, 70, "it never passes the limit");
        state.drag(0, -100);
        assert_eq!(state.areas()[0].offset, -10, "the other edge gives too");
    }

    #[test]
    fn a_held_region_does_not_spring_until_the_finger_lifts() {
        let mut state = state(100, ScrollConfig::default());
        state.drag(0, 100);
        state.tick(20);
        assert_eq!(state.areas()[0].offset, 70);
        assert!(!state.moving(), "the finger owns the offset");
        state.fling(0, 0);
        assert_eq!(settle(&mut state), 60);
    }

    #[test]
    fn let_go_keeps_the_offset_and_lets_the_edge_spring() {
        let mut state = state(100, ScrollConfig::default());
        state.drag(0, 100);
        state.let_go(0);
        assert_eq!(state.areas()[0].offset, 70, "the offset stays");
        assert!(settle(&mut state) < 70, "the past-edge travel comes home");
    }

    #[test]
    fn a_release_flings_in_the_direction_it_was_dragged() {
        let mut state = state(1_000, ScrollConfig::default());
        state.drag(0, 40);
        state.fling(0, -800);
        assert_eq!(state.velocity[0], -800);
        assert!(state.moving());
        assert_eq!(settle(&mut state), 0, "it keeps moving up");
    }

    #[test]
    fn a_slow_release_does_not_fling() {
        let mut state = state(1_000, ScrollConfig::default());
        state.fling(0, 100);
        assert_eq!(state.velocity[0], 0);
        assert!(!state.moving());
    }

    #[test]
    fn a_slow_release_steps_without_a_fling() {
        let config = ScrollConfig {
            bounce: false,
            ..ScrollConfig::default()
        };
        let mut state = state(1_000, config);
        state.scroll(0, -STEP_LINES, 200);
        assert_eq!(state.areas()[0].offset, 0, "the top edge clamps the step");
        assert_eq!(state.velocity[0], 0);
        assert!(!state.moving());
    }

    #[test]
    fn the_bottom_edge_gives_and_comes_home() {
        let mut state = state(100, ScrollConfig::default());
        state.scroll(0, 10, 1_600);
        assert_eq!(state.areas()[0].offset, 70, "max plus a quarter viewport");
        let mut deepest = 0;
        for _ in 0..1_000 {
            if !state.moving() {
                break;
            }
            state.tick(20);
            deepest = deepest.max(state.areas()[0].offset);
        }
        assert_eq!(state.areas()[0].offset, 60, "it comes back to the edge");
        assert!(deepest <= 70, "the bounce never passes its limit");
    }

    #[test]
    fn a_region_that_fits_never_moves() {
        let mut state = state(20, ScrollConfig::default());
        state.scroll(0, 10, 1_600);
        assert_eq!(state.areas()[0].offset, 0);
        assert!(!state.moving());
    }

    #[test]
    fn the_bounce_switch_clamps_at_the_edge() {
        let config = ScrollConfig {
            bounce: false,
            ..ScrollConfig::default()
        };
        let mut state = state(100, config);
        state.scroll(0, 10, 0);
        assert_eq!(state.areas()[0].offset, 60);
        assert!(!state.moving());
    }

    #[test]
    fn a_point_finds_the_region_it_landed_in() {
        let state = state(100, ScrollConfig::default());
        assert_eq!(state.area_at(10, 10), Some(0));
        assert_eq!(state.area_at(10, 50), None);
        assert_eq!(state.area_at(-1, 10), None);
    }

    #[test]
    fn a_hidden_page_drops_its_offsets_and_its_glide() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, STEP_LINES, 1_600);
        state.reset();
        assert_eq!(state.areas()[0].offset, 0);
        assert!(!state.moving());
    }

    #[test]
    fn the_three_modes_choose_the_bar() {
        let mut state = state(1_000, ScrollConfig::default());
        assert_eq!(state.bar_alpha(0, ScrollBarMode::Off), 0);
        assert_eq!(
            state.bar_alpha(0, ScrollBarMode::Auto),
            0,
            "nothing moved yet"
        );
        assert_eq!(state.bar_alpha(0, ScrollBarMode::On), 0xFF);
        state.scroll(0, STEP_LINES, 0);
        assert_eq!(state.bar_alpha(0, ScrollBarMode::Auto), 0xFF);
    }

    #[test]
    fn a_touch_without_travel_does_not_show_the_bar() {
        let mut state = state(1_000, ScrollConfig::default());
        state.drag(0, 0);
        state.tick(20);
        assert!(!state.bar_active(), "a bare hold starts no bar");
        state.fling(0, 0);
        state.tick(20);
        assert!(!state.bar_active(), "nothing moved");
    }

    #[test]
    fn an_auto_bar_holds_then_fades_after_the_box_stops() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, STEP_LINES, 0);
        assert_eq!(state.bar_alpha(0, ScrollBarMode::Auto), 0xFF);
        let mut elapsed = 0;
        while state.bar_active() {
            state.tick(20);
            elapsed += 20;
            let alpha = state.bar_alpha(0, ScrollBarMode::Auto);
            if elapsed <= u16::from(BAR_HOLD_MS) {
                assert_eq!(alpha, 0xFF, "the hold stays solid");
            } else if elapsed < u16::from(BAR_HOLD_MS + BAR_FADE_MS) {
                assert!(alpha > 0 && alpha < 0xFF, "the fade ramps down");
            }
        }
        assert_eq!(elapsed, BAR_HOLD_MS + BAR_FADE_MS);
        assert_eq!(state.bar_alpha(0, ScrollBarMode::Auto), 0);
    }

    #[test]
    fn a_moving_box_keeps_its_bar_up() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, STEP_LINES, 1_600);
        state.tick(20);
        assert!(state.moving());
        assert_eq!(state.bar_ms[0], BAR_HOLD_MS + BAR_FADE_MS);
    }

    /// Two regions side by side, both overflowing, without a declaration.
    fn two_regions() -> ScrollState<2> {
        let mut state = ScrollState::default();
        state.areas = [
            ScrollInfo {
                id: ScrollId::new(1),
                rect: Rect::new(0, 0, 100, 40),
                offset: 0,
                content: 240,
                viewport: 40,
            },
            ScrollInfo {
                id: ScrollId::new(2),
                rect: Rect::new(0, 40, 100, 40),
                offset: 0,
                content: 240,
                viewport: 40,
            },
        ];
        state
    }

    #[test]
    fn each_region_keeps_its_own_bar_timer() {
        let mut state = two_regions();
        state.scroll(1, STEP_LINES, 0);
        assert_eq!(
            state.bar_alpha(0, ScrollBarMode::Auto),
            0,
            "the untouched region stays clear"
        );
        assert_eq!(state.bar_alpha(1, ScrollBarMode::Auto), 0xFF);
        assert!(state.bar_active());

        for _ in 0..(u32::from(BAR_HOLD_MS + BAR_FADE_MS) / 20) {
            state.tick(20);
        }
        assert!(!state.bar_active(), "the moved region's bar has faded");
        assert_eq!(state.bar_alpha(1, ScrollBarMode::Auto), 0);
    }

    #[test]
    fn an_overscrolled_thumb_shrinks_at_the_edge() {
        let (_, rest) = thumb(40, 50, 100, MIN_THUMB).expect("a bar");
        let (top, shrunk) = thumb(40, -10, 100, MIN_THUMB).expect("a bar");
        assert_eq!(top, 0, "the thumb stays pinned to the top");
        assert!(shrunk < rest, "overscroll shortens the thumb");
        let (bottom_top, bottom) = thumb(40, 110, 100, MIN_THUMB).expect("a bar");
        assert_eq!(bottom, shrunk);
        assert_eq!(bottom_top, 40 - bottom, "and pinned to the bottom");
    }

    #[test]
    fn a_partial_pull_only_partly_shrinks_the_thumb() {
        let (_, rest) = thumb(40, 0, 100, MIN_THUMB).expect("a bar");
        let (_, pulled) = thumb(40, -4, 100, MIN_THUMB).expect("a bar");
        assert!(pulled < rest && pulled > MIN_THUMB as i16);
    }

    #[test]
    fn a_long_thumb_stops_at_the_shrunken_floor() {
        let (_, height) = thumb(40, -10, 1_000, MIN_THUMB).expect("a bar");
        assert_eq!(
            height, 4,
            "at least half the normal length, never below 4 px"
        );
    }

    const PULL: ScrollConfig = ScrollConfig {
        bounce: true,
        bar: ScrollBarMode::Auto,
        pull: 44,
    };

    #[test]
    fn a_pull_region_gives_at_the_top_even_when_its_content_fits() {
        let mut state = state(20, PULL);
        state.drag(0, -100);
        assert_eq!(
            state.areas()[0].offset,
            -44,
            "the pull limit, not the quarter"
        );
        assert_eq!(state.pull(0), 44);
        state.fling(0, 0);
        assert_eq!(settle(&mut state), 0, "a released pull comes home");
        assert_eq!(state.pull(0), 0);
    }

    #[test]
    fn a_pull_limit_is_the_wider_of_the_quarter_and_the_threshold() {
        let tight = ScrollConfig {
            bounce: true,
            bar: ScrollBarMode::Auto,
            pull: 8,
        };
        let mut tight_state = state(1_000, tight);
        tight_state.drag(0, -100);
        assert_eq!(
            tight_state.areas()[0].offset,
            -10,
            "a quarter of the viewport wins"
        );
        let mut pulled = state(20, PULL);
        pulled.drag(0, -100);
        assert_eq!(
            pulled.areas()[0].offset,
            -44,
            "with no travel, the threshold is all"
        );
    }

    #[test]
    fn a_short_region_without_pull_still_never_moves() {
        let mut state = state(20, ScrollConfig::default());
        state.drag(0, -100);
        assert_eq!(state.areas()[0].offset, 0);
        assert_eq!(state.pull(0), 0);
    }

    #[test]
    fn a_new_content_extent_brings_a_scrolled_region_back_inside_it() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, 10, 0);
        assert!(state.areas()[0].offset > 0);
        state.set_content(0, 20);
        assert_eq!(
            state.areas()[0].offset,
            0,
            "the old offset is past the new end"
        );
        state.set_content(0, 1_000);
        assert_eq!(state.areas()[0].max(), 960);
    }

    #[test]
    fn a_pulled_region_holds_its_pull_when_the_rows_shrink() {
        let mut state = state(20, PULL);
        state.drag(0, -100);
        state.set_content(0, 10);
        assert_eq!(state.areas()[0].offset, -44);
    }

    #[test]
    fn a_region_the_page_stops_declaring_forgets_its_box_but_keeps_its_offset() {
        let mut state = state(1_000, ScrollConfig::default());
        state.scroll(0, 10, 0);
        let offset = state.areas()[0].offset;
        assert!(offset > 0);
        state.remeasure_at(0, None);
        let area = state.areas()[0];
        assert!(area.id.is_none());
        assert_eq!(area.rect, Rect::default());
        assert_eq!(area.content, 0);
        assert_eq!(area.viewport, 0);
        assert_eq!(
            area.offset, offset,
            "leaving focus returns to the same place"
        );
        assert!(!state.moving());
    }
}
