use iot_core::ui::panel::LINE;
use iot_core::ui::{Rect, ScrollId, ScrollInfo, Ui};

use crate::shared::model::ScrollBarMode;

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
pub const LINE_PX: i16 = LINE as i16;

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
    pub(super) areas: [ScrollInfo; N],
    pub(super) velocity: [i16; N],
    line_px: [i16; N],
    held: [bool; N],
    /// How long each region's auto bar has left before it is gone, in milliseconds.
    pub(super) bar_ms: [u16; N],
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
