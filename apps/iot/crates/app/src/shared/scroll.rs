//! The page's scroll host: one finger, one region, and the arena that decides whether that
//! finger tapped a control, scrolled the box, or dragged a slide.
//!
//! A press over a control is remembered rather than claimed. The first sample past
//! [`DRAG_SLOP`] decides the axis: mostly vertical claims the region under the press and
//! replays the travel already made; mostly horizontal over a slide control is handed to the
//! page, which owns the live offset. Without the remembered press, a scroll that started on a
//! control lost its first few pixels and a drag could not tell a tap from a slide.

use iot_core::drivers::input::{GestureEvent, InputEvent, SwipeDirection};
use iot_core::ui::{Layout, MAX_SCROLL_AREAS, Rect, ScrollId, ScrollInfo, Ui};

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::page;
use crate::shared::snapshot::{FrameSnapshot, ScrollAreaViewData, ScrollShift};
use crate::shared::surface::{View, finish, headless};
use crate::shared::ui::pointer::MAX_LEASES;
use crate::shared::ui::scroll::{
    BAR, DRAG_SLOP, Drag, Press, STEP_LINES, ScrollConfig, ScrollState, fling_speed, lift,
};

/// A scroll frame blits the pixels already in the buffer and ships only the exposed strips,
/// so it fits the frame loop's 20 ms cadence; the shared 40 ms floor made a drag update once
/// every two frames, which read as a stutter.
pub const REPAINT_MS: u64 = 20;

/// One finger dragging a control sideways. The page owns the preview; the arena only keeps the
/// origin so the next sample can keep reporting travel from where the finger landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slide {
    id: u8,
    tag: u16,
    x0: i16,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scroller {
    scroll: ScrollState<1>,
    drag: Option<Drag>,
    /// One remembered touch-down per finger: a second finger must not rewrite the first one's
    /// origin while that finger is still travelling.
    press: [Option<Press>; MAX_LEASES],
    slide: [Option<Slide>; MAX_LEASES],
    /// The finger that touched a moving box: it owns the lift that would otherwise tap a row
    /// that slid under it.
    halt: Option<u8>,
}

impl Scroller {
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

    fn clear_presses(&mut self) {
        self.press = [None; MAX_LEASES];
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

    /// A scroller measured from the page's default declaration, so the first frame already
    /// knows its box.
    pub fn measured(view: View) -> Self {
        let mut ui = headless();
        view(&FrameSnapshot::default(), &mut ui);
        finish(&mut ui);
        let mut scroller = Self::default();
        scroller.measure(&ui, page::AREA, ScrollConfig::default());
        scroller
    }

    pub fn measure(&mut self, ui: &Ui<'_, '_>, id: ScrollId, config: ScrollConfig) {
        self.scroll.measure(ui, [id], config);
    }

    /// Refreshes the box from the layout the painter just produced, keeping the offset.
    pub fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure_box(layout.scroll(page::AREA));
    }

    pub fn area(&self) -> ScrollInfo {
        self.scroll.areas()[0]
    }

    pub fn areas(&self) -> &[ScrollInfo; 1] {
        self.scroll.areas()
    }

    pub fn config(&self) -> ScrollConfig {
        self.scroll.config()
    }

    pub fn drag(&mut self, area: u8, delta: i16) {
        self.scroll.drag(area, delta);
    }

    pub fn fling(&mut self, area: u8, speed: i16) {
        self.scroll.fling(area, speed);
    }

    pub fn scroll(&mut self, area: u8, lines: i8, speed: u16) {
        self.scroll.scroll(area, lines, speed);
    }

    pub fn moving(&self) -> bool {
        self.scroll.moving()
    }

    /// Whether this finger already owns the gesture: a scroll or slide in flight, or the touch
    /// that stopped a glide. The page must not read that finger's lift as a tap.
    pub fn owns(&self, id: u8) -> bool {
        self.drag.is_some_and(|drag| drag.id == id)
            || self.slide(id).is_some()
            || self.halt == Some(id)
    }

    /// Stops the glide and remembers whose touch did it, so the lift is not read as a tap.
    pub fn stop(&mut self, id: u8) {
        self.scroll.stop();
        self.drop_press(id);
        self.halt = Some(id);
    }

    /// Whether a finger already owns this gesture: a scroll or a slide in flight. A page that
    /// reads its own canvas must not answer the lift that belongs to that gesture.
    pub fn dragging(&self) -> bool {
        self.drag.is_some() || self.slide.iter().any(Option::is_some)
    }

    pub fn area_at(&self, x: i32, y: i32) -> Option<u8> {
        self.scroll.area_at(x, y)
    }

    pub fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
    }

    /// Puts the box at `offset`, for tests that need a control below the fold on screen.
    #[cfg(test)]
    pub(crate) fn park(&mut self, offset: i16) {
        let delta = offset.wrapping_sub(self.scroll.areas()[0].offset);
        self.scroll.drag(0, delta);
    }

    pub fn reset(&mut self) {
        self.scroll.reset();
        self.drag = None;
        self.clear_presses();
        self.slide = [None; MAX_LEASES];
        self.halt = None;
    }

    /// The region as the view draws it: box, thumb gutter, offset and whether a thumb belongs.
    pub fn view(&self) -> ScrollAreaViewData {
        let area = self.area();
        let max = area.max();
        ScrollAreaViewData {
            rect: area.rect,
            header: Rect::default(),
            gutter: Rect::new(
                area.rect.right() + i32::from(BAR),
                area.rect.y,
                i32::from(BAR),
                area.rect.h,
            ),
            offset: area.offset,
            max,
            bar: self.scroll.config().bar && max > 0,
        }
    }

    /// Takes the finger's claim on a region; the first one wins until it lifts.
    pub fn claim(&mut self, id: u8, area: u8, y: i16, at_ms: u32) -> bool {
        if self.drag.is_some() || self.slide.iter().any(Option::is_some) {
            return false;
        }
        self.scroll.drag(area, 0);
        self.drag = Some(Drag::new(id, area, y, at_ms));
        true
    }

    /// Runs one gesture intent; answers the release speed when the intent was a lift.
    pub fn apply(&mut self, intent: GestureIntent) -> Option<i16> {
        match intent {
            GestureIntent::Tap { .. } | GestureIntent::Key { .. } | GestureIntent::Pad { .. } => {
                self.clear_presses();
            }
            GestureIntent::Slide { id, tag, .. } => {
                if self.slide(id).is_none()
                    && let Some(x0) = self
                        .take_press(id)
                        .filter(|press| press.tag == tag)
                        .map(|press| press.x)
                {
                    self.remember_slide(Slide { id, tag, x0 });
                }
            }
            GestureIntent::SlideEnd { id, .. } => {
                self.drop_slide(id);
                self.drop_press(id);
            }
            GestureIntent::Point { .. } => self.clear_presses(),
            GestureIntent::Wheel { .. } | GestureIntent::WheelEnd { .. } => {}
            GestureIntent::Press { id, tag, x, y, .. } => {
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
            GestureIntent::Grab { id, area, y } => {
                self.drop_press(id);
                self.claim(id, area, y, 0);
            }
            GestureIntent::Drag {
                id,
                tag: 0,
                x,
                y,
                at_ms,
            } => {
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                if let Some(drag) = self.drag.as_mut().filter(|drag| drag.id == id) {
                    let delta = drag.step(y, at_ms);
                    self.scroll.drag(drag.area, delta);
                } else if let Some(press) = self.take_press(id) {
                    if let Some(area) = self.area_at(i32::from(press.x), i32::from(press.y)) {
                        self.scroll.drag(area, 0);
                        let mut drag = Drag::new(id, area, press.y, 0);
                        let delta = drag.step(y, at_ms);
                        self.scroll.drag(area, delta);
                        self.drag = Some(drag);
                    }
                } else if let Some(area) = self.area_at(i32::from(x), i32::from(y)) {
                    self.claim(id, area, y, at_ms);
                }
            }
            // A page that tagged the drag is moving its own control.
            GestureIntent::Drag { .. } => {}
            GestureIntent::Release {
                id,
                area,
                lines,
                speed,
                at_ms,
                ..
            } => {
                self.drop_press(id);
                if self.halt == Some(id) {
                    self.halt = None;
                }
                self.drop_slide(id);
                let mut released = None;
                if let Some((area, speed)) = lift(&mut self.drag, id, at_ms) {
                    self.scroll.fling(area, speed);
                    released = Some(speed);
                }
                self.scroll
                    .scroll(area, lines, if lines == 0 { 0 } else { speed });
                return released;
            }
            GestureIntent::Scroll { area, lines, speed } => {
                self.scroll.scroll(area, lines, speed);
            }
        }
        None
    }

    /// The sample the scroll box claims: drags only, never a `Tap` for the page. `layout` says
    /// which control was hit and whether it takes a horizontal drag of its own; the arena
    /// remembers the rest.
    pub fn sample(&self, op: &InputIntent, layout: &iot_core::ui::Layout) -> Option<GestureIntent> {
        let gesture = Some;
        // The region belongs to one finger: another finger's lift must not release it.
        let tracked = |id: u8| self.drag.filter(|drag| drag.id == id).map(|drag| drag.area);
        let area = |x: u16, y: u16| self.area_at(i32::from(x), i32::from(y));
        let hit = |x: i32, y: i32| layout.at(x, y).unwrap_or(0);
        let slide = |x: i32, y: i32| layout.slides(x, y);
        match op.event {
            InputEvent::Gesture(GestureEvent::Tap {
                id, x, y, at_ms, ..
            }) => {
                if let Some(open) = self.slide(id) {
                    return gesture(GestureIntent::SlideEnd {
                        id,
                        tag: open.tag,
                        dx: 0,
                    });
                }
                if let Some(area) = tracked(id) {
                    return gesture(GestureIntent::Release {
                        id,
                        area,
                        lines: 0,
                        speed: 0,
                        at_ms: Some(at_ms),
                        x,
                        y,
                    });
                }
                if self.halt == Some(id) {
                    return gesture(GestureIntent::Release {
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
                if self.halt == Some(id) {
                    return None;
                }
                let tag = hit(i32::from(x), i32::from(y));
                if tag == 0 && area(x, y).is_none() {
                    return None;
                }
                gesture(GestureIntent::Press {
                    id,
                    tag,
                    value: 0,
                    x,
                    y,
                })
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                if self.drag.as_ref().is_some_and(|drag| drag.id == id) {
                    return gesture(GestureIntent::Drag {
                        id,
                        tag: 0,
                        x,
                        y,
                        at_ms,
                    });
                }
                if let Some(open) = self.slide(id) {
                    let dx = i32::from(x) - i32::from(open.x0);
                    return gesture(GestureIntent::Slide {
                        id,
                        tag: open.tag,
                        dx: clamp(dx),
                    });
                }
                if let Some(press) = self.press(id) {
                    let dx = i32::from(x) - i32::from(press.x);
                    let dy = i32::from(y) - i32::from(press.y);
                    if dx.abs() < i32::from(DRAG_SLOP) && dy.abs() < i32::from(DRAG_SLOP) {
                        return None;
                    }
                    let slides = slide(i32::from(press.x), i32::from(press.y));
                    if press.tag != 0 && slides && dx.abs() > dy.abs() {
                        return gesture(GestureIntent::Slide {
                            id,
                            tag: press.tag,
                            dx: clamp(dx),
                        });
                    }
                    return gesture(GestureIntent::Drag {
                        id,
                        tag: 0,
                        x,
                        y,
                        at_ms,
                    });
                }
                if let Some(area) = area(x, y) {
                    return gesture(GestureIntent::Grab {
                        id,
                        area,
                        y: i16::try_from(y).unwrap_or(i16::MAX),
                    });
                }
                gesture(GestureIntent::Drag {
                    id,
                    tag: 0,
                    x,
                    y,
                    at_ms,
                })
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
                    return gesture(GestureIntent::SlideEnd {
                        id,
                        tag: open.tag,
                        dx: clamp(i32::from(end_x) - i32::from(open.x0)),
                    });
                }
                if matches!(direction, SwipeDirection::Left | SwipeDirection::Right) {
                    let tag = hit(i32::from(x), i32::from(y));
                    if tag != 0 && slide(i32::from(x), i32::from(y)) {
                        return gesture(GestureIntent::SlideEnd {
                            id,
                            tag,
                            dx: clamp(i32::from(end_x) - i32::from(x)),
                        });
                    }
                }
                let (lines, speed) = match direction {
                    SwipeDirection::Up => (STEP_LINES, fling_speed(distance_px, held_ms)),
                    SwipeDirection::Down => (-STEP_LINES, fling_speed(distance_px, held_ms)),
                    _ => (0, 0),
                };
                let area = tracked(id)
                    .or_else(|| area(end_x, end_y))
                    .or_else(|| area(x, y));
                let area = match area {
                    Some(area) => area,
                    None if self.halt == Some(id) => 0,
                    None => return None,
                };
                gesture(GestureIntent::Release {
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
                    return gesture(GestureIntent::SlideEnd {
                        id,
                        tag: open.tag,
                        dx: 0,
                    });
                }
                let area = match tracked(id).or_else(|| area(x, y)) {
                    Some(area) => area,
                    None if self.halt == Some(id) => 0,
                    None => return None,
                };
                gesture(GestureIntent::Release {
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

fn clamp(value: i32) -> i16 {
    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

/// One page's pure scroll shift, when nothing but the offsets inside its boxes moved.
pub fn shift(
    prev: &crate::shared::snapshot::FrameSnapshot,
    next: &crate::shared::snapshot::FrameSnapshot,
) -> Option<ScrollShift> {
    if prev.page != next.page || prev.pages.settled() != next.pages.settled() {
        return None;
    }
    let (before, was_moving) = prev.pages.scroll(prev.page);
    let (after, is_moving) = next.pages.scroll(next.page);
    if before.len() != after.len() || after.is_empty() {
        return None;
    }
    let count = after.len().min(MAX_SCROLL_AREAS);
    let mut shift = [0i16; MAX_SCROLL_AREAS];
    for slot in 0..count {
        if before[slot].rect.w <= 0 || before[slot].rect.h <= 0 {
            return None;
        }
        shift[slot] = after[slot].offset.wrapping_sub(before[slot].offset);
    }
    if !(was_moving && !is_moving) && shift[..count].iter().all(|&delta| delta == 0) {
        return None;
    }
    Some(ScrollShift::new(&after[..count], &shift[..count]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};
    use iot_core::ui::Style;

    const AREA: ScrollId = ScrollId::new(1);
    const TAG: u16 = 7;

    /// A box 100 px tall over 400 px of run, with a control covering its whole box.
    fn rig(slide: bool) -> (Scroller, iot_core::ui::Layout) {
        let mut ui = headless();
        ui.scroll(
            Style::new().width(180).height(100).scroll_area(AREA),
            |ui| {
                let style = Style::new().width(180).height(400).tag(TAG);
                ui.node(if slide { style.slide() } else { style });
            },
        );
        finish(&mut ui);
        let mut scroll = Scroller::default();
        scroll.measure(&ui, AREA, ScrollConfig::default());
        (scroll, ui.geometry())
    }

    fn at(x: u16, y: u16) -> InputIntent {
        InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Press { id: 0, x, y }),
        }
    }

    fn drag(x: u16, y: u16) -> InputIntent {
        InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Drag {
                id: 0,
                x,
                y,
                at_ms: 20,
            }),
        }
    }

    fn tap(x: u16, y: u16) -> InputIntent {
        InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 40,
                at_ms: 40,
            }),
        }
    }

    fn send(
        page: &mut Scroller,
        op: &InputIntent,
        layout: &iot_core::ui::Layout,
    ) -> Option<GestureIntent> {
        let intent = page.sample(op, layout)?;
        page.apply(intent);
        Some(intent)
    }

    /// The same event, sent by another finger.
    fn by(id: u8, mut op: InputIntent) -> InputIntent {
        match &mut op.event {
            InputEvent::Gesture(
                GestureEvent::Press { id: slot, .. }
                | GestureEvent::Drag { id: slot, .. }
                | GestureEvent::Tap { id: slot, .. },
            ) => *slot = id,
            _ => unreachable!("the helpers only build press, drag and tap"),
        }
        op
    }

    #[test]
    fn a_drag_from_a_control_claims_the_region_and_replays_its_first_travel() {
        let (mut page, layout) = rig(false);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let from = u16::try_from(rect.bottom() - 10).unwrap();
        assert_eq!(
            send(&mut page, &at(x, from), &layout),
            Some(GestureIntent::Press {
                id: 0,
                tag: TAG,
                value: 0,
                x,
                y: from
            })
        );
        assert_eq!(
            send(&mut page, &drag(x, from - 20), &layout),
            Some(GestureIntent::Drag {
                id: 0,
                tag: 0,
                x,
                y: from - 20,
                at_ms: 20
            })
        );
        assert_eq!(
            page.area().offset,
            20,
            "the travel made before the axis lock is not lost"
        );
    }

    #[test]
    fn a_tap_after_a_press_is_left_to_the_page() {
        let (mut page, layout) = rig(false);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        send(&mut page, &at(x, y), &layout);
        assert_eq!(
            page.sample(&tap(x, y), &layout),
            None,
            "the scroller answers drags; the tap names a tag only the page knows"
        );
        assert_eq!(page.area().offset, 0, "a tap does not move the box");
    }

    #[test]
    fn travel_below_the_slop_waits_and_then_replays_from_the_press() {
        let (mut page, layout) = rig(false);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        send(&mut page, &at(x, y), &layout);
        assert_eq!(send(&mut page, &drag(x, y - 3), &layout), None);
        send(&mut page, &drag(x, y - 10), &layout);
        assert_eq!(page.area().offset, 10);
    }

    #[test]
    fn travel_past_the_slop_but_under_a_swipe_moves_the_box_and_ends_as_a_release() {
        let (mut page, layout) = rig(false);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        send(&mut page, &at(x, y), &layout);
        assert!(matches!(
            send(&mut page, &drag(x, y - 40), &layout),
            Some(GestureIntent::Drag { .. })
        ));
        assert_eq!(page.area().offset, 40, "the box follows a 40 px travel");
        assert!(
            matches!(
                send(&mut page, &tap(x, y - 40), &layout),
                Some(GestureIntent::Release { .. })
            ),
            "a lift under the swipe floor still belongs to the box, not the page"
        );
    }

    #[test]
    fn a_second_fingers_lift_does_not_release_the_first_fingers_drag() {
        let (mut page, layout) = rig(false);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.bottom() - 10).unwrap();
        send(&mut page, &at(x, y), &layout);
        send(&mut page, &by(0, drag(x, y - 40)), &layout);
        let moved = page.area().offset;
        assert!(moved > 0 && page.owns(0), "finger 0 drags the box");

        for op in [by(1, at(x, y))] {
            if let Some(intent) = page.sample(&op, &layout) {
                page.apply(intent);
            }
        }
        assert_eq!(
            page.sample(&by(1, tap(x, y)), &layout),
            None,
            "finger 1's lift is not the box's lift"
        );
        assert!(
            page.owns(0),
            "finger 1's lift belongs to finger 1, not the drag in flight"
        );
        assert_eq!(
            page.area().offset,
            moved,
            "the box did not move on that lift"
        );

        send(&mut page, &by(0, drag(x, y - 80)), &layout);
        assert!(
            page.area().offset > moved,
            "finger 0's drag still follows its own hand"
        );
    }

    #[test]
    fn a_second_press_does_not_rewrite_the_first_fingers_origin() {
        let (mut page, layout) = rig(true);
        let rect = page.area().rect;
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        let first = u16::try_from(rect.x + 20).unwrap();
        let second = u16::try_from(rect.x + 60).unwrap();
        send(&mut page, &by(0, at(first, y)), &layout);
        send(&mut page, &by(1, at(second, y)), &layout);
        assert_eq!(
            page.sample(&by(0, drag(first + 30, y)), &layout),
            Some(GestureIntent::Slide {
                id: 0,
                tag: TAG,
                dx: 30,
            }),
            "finger 0's slide is measured from its own press, not finger 1's"
        );
    }

    #[test]
    fn a_horizontal_drag_over_a_slide_control_is_not_a_scroll() {
        let (mut page, layout) = rig(true);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        send(&mut page, &at(x, y), &layout);
        assert_eq!(
            send(&mut page, &drag(x + 30, y + 2), &layout),
            Some(GestureIntent::Slide {
                id: 0,
                tag: TAG,
                dx: 30
            })
        );
        assert_eq!(page.area().offset, 0, "a slide does not scroll the box");
        assert_eq!(
            send(&mut page, &drag(x - 30, y + 2), &layout),
            Some(GestureIntent::Slide {
                id: 0,
                tag: TAG,
                dx: -30
            })
        );
        assert_eq!(
            send(&mut page, &tap(x - 30, y + 2), &layout),
            Some(GestureIntent::SlideEnd {
                id: 0,
                tag: TAG,
                dx: 0
            })
        );
    }

    #[test]
    fn a_vertical_drag_over_a_slide_control_still_scrolls() {
        let (mut page, layout) = rig(true);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        send(&mut page, &at(x, y), &layout);
        assert!(matches!(
            send(&mut page, &drag(x + 2, y - 20), &layout),
            Some(GestureIntent::Drag { .. })
        ));
        assert_eq!(page.area().offset, 20);
    }

    #[test]
    fn a_horizontal_swipe_on_a_slide_control_reports_its_travel_once() {
        let (mut page, layout) = rig(true);
        let rect = page.area().rect;
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        let swipe = InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Swipe {
                id: 0,
                direction: SwipeDirection::Left,
                x,
                y,
                end_x: x.wrapping_sub(80),
                end_y: y,
                held_ms: 40,
                distance_px: 80,
                at_ms: 40,
            }),
        };
        assert_eq!(
            send(&mut page, &swipe, &layout),
            Some(GestureIntent::SlideEnd {
                id: 0,
                tag: TAG,
                dx: -80
            })
        );
    }
}
