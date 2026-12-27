use crate::drivers::input::{GestureEvent, InputEvent};
use crate::ui::{Layout, ScrollId, ScrollInfo, Ui};

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::model::ScrollBarMode;
use crate::shared::ui::interaction::pointer::MAX_LEASES;

use super::drag::{Drag, Halt, Press, lift};
use super::sample::{Act, Slide};
use super::state::{ScrollConfig, ScrollState};

/// A page's `N` scroll boxes and the fingers working them: the page composes this field and hands
/// it each input. A press over a control is remembered rather than claimed; the first sample past
/// [`DRAG_SLOP`] decides the axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scroll<const N: usize = 1> {
    pub(super) state: ScrollState<N>,
    /// One claim per finger: two regions can be worked at once, and a region already held keeps
    /// the finger it has.
    pub(super) drag: [Option<Drag>; MAX_LEASES],
    /// One remembered touch-down per finger: a second finger must not rewrite the first one's
    /// origin while that finger is still travelling.
    pub(super) press: [Option<Press>; MAX_LEASES],
    pub(super) slide: [Option<Slide>; MAX_LEASES],
    /// The finger that touched a moving box: its lift taps only when it never travelled.
    pub(super) halt: Option<Halt>,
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
    pub fn tracked(&self, id: u8) -> Option<u8> {
        self.drag
            .iter()
            .flatten()
            .find(|drag| drag.id == id)
            .map(|drag| drag.area)
    }

    /// The slot holding the finger's claim, so a lift can take it back out.
    pub fn drag_slot(&mut self, id: u8) -> Option<&mut Option<Drag>> {
        self.drag
            .iter_mut()
            .find(|slot| slot.is_some_and(|drag| drag.id == id))
    }

    /// Whether another finger already holds `area`.
    pub fn held(&self, area: u8) -> bool {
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

    /// Puts the first box at `offset`, for a caller that needs a control below the fold on screen.
    pub fn park(&mut self, offset: i16) {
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
    pub fn forget(&mut self, id: Option<u8>) {
        let Some(id) = id else {
            return;
        };
        self.drop_press(id);
        if self.halt.is_some_and(|halt| halt.id == id) {
            self.halt = None;
        }
    }

    pub fn press(&self, id: u8) -> Option<Press> {
        self.press
            .iter()
            .flatten()
            .find(|press| press.id == id)
            .copied()
    }

    pub fn remember_press(&mut self, press: Press) {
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

    pub fn take_press(&mut self, id: u8) -> Option<Press> {
        let slot = self
            .press
            .iter_mut()
            .find(|slot| slot.is_some_and(|held| held.id == id))?;
        slot.take()
    }

    pub fn drop_press(&mut self, id: u8) {
        self.take_press(id);
    }

    pub(super) fn slide(&self, id: u8) -> Option<Slide> {
        self.slide
            .iter()
            .flatten()
            .find(|slide| slide.id == id)
            .copied()
    }

    pub(super) fn remember_slide(&mut self, slide: Slide) {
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

    pub fn drop_slide(&mut self, id: u8) {
        if let Some(slot) = self
            .slide
            .iter_mut()
            .find(|slot| slot.is_some_and(|held| held.id == id))
        {
            *slot = None;
        }
    }

    /// Takes the finger's claim on a region; the first finger on a region wins until it lifts.
    pub fn claim(&mut self, id: u8, area: u8, y: i16, at_ms: u32) -> bool {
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

    pub fn release(&mut self, id: u8, area: u8, lines: i8, speed: u16, at_ms: Option<u32>) {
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

    pub(super) fn apply(&mut self, act: Act) {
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
}

fn area_id(index: usize) -> ScrollId {
    ScrollId::new(u16::try_from(index + 1).unwrap_or(u16::MAX))
}

fn area_ids<const N: usize>() -> [ScrollId; N] {
    core::array::from_fn(area_id)
}
