//! Which frame a finger belongs to: the one it landed on, not the one now under it.
//!
//! A lift carries the coordinates of the touch-down, but the picture under those coordinates
//! has moved if the finger flung or dragged a box in between. Re-hitting at the lift would name
//! the row that slid under the finger, so the whole gesture is read against the frame it
//! landed on. A page turn takes every held finger with it: the lifts still owed die here.
//!
//! A finger first seen while moving takes the frame it is first seen on; that is the only
//! geometry the framework can honestly attribute to it, and it keeps the lift consistent.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Layout;

use crate::shared::ui::interaction::scroll::DRAG_SLOP;

/// Two contacts, because the panel exposes two.
pub const MAX_LEASES: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lease {
    surface: u8,
    page: u8,
    id: u8,
    /// The control the finger landed on, or 0 for a point that hit nothing.
    tag: u16,
    x0: u16,
    y0: u16,
    /// Whether the finger has travelled past the slop since it landed.
    moved: bool,
    picture: Layout,
    seen: u64,
}

/// The geometry one event is read against.
///
/// A layout travels by value: boxing it would allocate once per input event on the panel path.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    At(Layout),
    /// The finger landed on a page that has since been left; its events stop here.
    Gone,
}

/// One lease per held finger, plus the lifts a page turn still owes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pointers {
    page: u8,
    seq: u64,
    leases: [Option<Lease>; MAX_LEASES],
    orphans: [Option<(u8, u8)>; MAX_LEASES],
}

impl Pointers {
    /// The frame `event` is read against. `page` is the page the device is on now; a change
    /// since the last event revokes every lease and remembers whose lift is still owed.
    pub fn observe(
        &mut self,
        surface: u8,
        page: u8,
        event: &InputEvent,
        current: &Layout,
    ) -> Picture {
        if self.page != page {
            self.revoke(page);
        }
        let Some((id, kind)) = finger(event) else {
            return Picture::At(*current);
        };
        match kind {
            Kind::Down => {
                self.forget(surface, id);
                self.keep(surface, page, id, event, *current);
                Picture::At(*current)
            }
            Kind::Move => match self.lease(surface, id) {
                Some(picture) => {
                    self.touch(surface, id);
                    self.travel(surface, id, event);
                    Picture::At(picture)
                }
                None if self.waits(surface, id) => Picture::Gone,
                None => {
                    self.keep(surface, page, id, event, *current);
                    Picture::At(*current)
                }
            },
            Kind::Up => match self.take(surface, id) {
                Some(picture) => Picture::At(picture),
                None if self.forget(surface, id) => Picture::Gone,
                None => Picture::At(*current),
            },
        }
    }

    fn revoke(&mut self, page: u8) {
        let leases = core::mem::replace(&mut self.leases, [None; MAX_LEASES]);
        for lease in leases.into_iter().flatten() {
            let slot = self.orphans.iter().position(Option::is_none).unwrap_or(0);
            self.orphans[slot] = Some((lease.surface, lease.id));
        }
        self.page = page;
    }

    fn waits(&self, surface: u8, id: u8) -> bool {
        self.orphans
            .iter()
            .flatten()
            .any(|&orphan| orphan == (surface, id))
    }

    fn forget(&mut self, surface: u8, id: u8) -> bool {
        let Some(slot) = self
            .orphans
            .iter()
            .position(|orphan| *orphan == Some((surface, id)))
        else {
            return false;
        };
        self.orphans[slot] = None;
        true
    }

    fn lease(&self, surface: u8, id: u8) -> Option<Layout> {
        self.leases
            .iter()
            .flatten()
            .find(|lease| lease.surface == surface && lease.id == id)
            .map(|lease| lease.picture)
    }

    fn touch(&mut self, surface: u8, id: u8) {
        let seen = self.next();
        if let Some(lease) = self
            .leases
            .iter_mut()
            .flatten()
            .find(|lease| lease.surface == surface && lease.id == id)
        {
            lease.seen = seen;
        }
    }

    /// Marks a held finger as travelling once it is past the slop, so a control can tell a
    /// press it is still holding from a gesture that has already left.
    fn travel(&mut self, surface: u8, id: u8, event: &InputEvent) {
        let Some((x, y)) = point(event) else {
            return;
        };
        if let Some(lease) = self
            .leases
            .iter_mut()
            .flatten()
            .find(|lease| lease.surface == surface && lease.id == id)
        {
            let dx = i32::from(x) - i32::from(lease.x0);
            let dy = i32::from(y) - i32::from(lease.y0);
            lease.moved |= dx.abs() >= i32::from(DRAG_SLOP) || dy.abs() >= i32::from(DRAG_SLOP);
        }
    }

    /// The control this finger landed on, or 0. Read before [`Self::observe`], which takes the
    /// lease on the lift.
    pub fn tag(&self, page: u8, id: u8) -> u16 {
        self.leases
            .iter()
            .flatten()
            .find(|lease| lease.page == page && lease.id == id)
            .map_or(0, |lease| lease.tag)
    }

    /// The control held down on `page`, or 0: what the framework supplies as `PRESSED`.
    pub fn pressed(&self, page: u8) -> u16 {
        self.held(page, false)
    }

    /// The control a travelling finger still owns on `page`, or 0: what the framework supplies
    /// as `DRAGGED`.
    pub fn dragged(&self, page: u8) -> u16 {
        self.held(page, true)
    }

    fn held(&self, page: u8, moved: bool) -> u16 {
        self.leases
            .iter()
            .flatten()
            .filter(|lease| lease.page == page && lease.tag != 0 && (!moved || lease.moved))
            .max_by_key(|lease| lease.seen)
            .map_or(0, |lease| lease.tag)
    }

    fn take(&mut self, surface: u8, id: u8) -> Option<Layout> {
        let slot = self.leases.iter().position(|slot| {
            slot.is_some_and(|lease| lease.surface == surface && lease.id == id)
        })?;
        self.leases[slot].take().map(|lease| lease.picture)
    }

    /// A hardware id is only ever two contacts, so a third lease is by definition the oldest:
    /// the panel cannot be holding it, and keeping it would freeze a later lift on its frame.
    fn keep(&mut self, surface: u8, page: u8, id: u8, event: &InputEvent, picture: Layout) {
        let (x0, y0) = point(event).unwrap_or((0, 0));
        let tag = picture.at(i32::from(x0), i32::from(y0)).unwrap_or(0);
        let lease = Lease {
            surface,
            page,
            id,
            tag,
            x0,
            y0,
            moved: false,
            picture,
            seen: self.next(),
        };
        if let Some(slot) = self
            .leases
            .iter_mut()
            .find(|slot| slot.is_some_and(|held| held.surface == surface && held.id == id))
        {
            *slot = Some(lease);
            return;
        }
        if let Some(slot) = self.leases.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(lease);
            return;
        }
        let victim = self
            .leases
            .iter()
            .enumerate()
            .min_by_key(|(_, slot)| slot.map_or(0, |held| held.seen))
            .map_or(0, |(slot, _)| slot);
        self.leases[victim] = Some(lease);
    }

    fn next(&mut self) -> u64 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Down,
    Move,
    Up,
}

fn finger(event: &InputEvent) -> Option<(u8, Kind)> {
    let InputEvent::Gesture(gesture) = event else {
        return None;
    };
    Some(match gesture {
        GestureEvent::Press { id, .. } => (*id, Kind::Down),
        GestureEvent::Drag { id, .. } => (*id, Kind::Move),
        GestureEvent::Tap { id, .. }
        | GestureEvent::Swipe { id, .. }
        | GestureEvent::LongPress { id, .. } => (*id, Kind::Up),
        GestureEvent::Ghost => return None,
    })
}

fn point(event: &InputEvent) -> Option<(u16, u16)> {
    let InputEvent::Gesture(gesture) = event else {
        return None;
    };
    Some(match gesture {
        GestureEvent::Press { x, y, .. }
        | GestureEvent::Drag { x, y, .. }
        | GestureEvent::Tap { x, y, .. }
        | GestureEvent::LongPress { x, y, .. } => (*x, *y),
        GestureEvent::Swipe { x, y, .. } => (*x, *y),
        GestureEvent::Ghost => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(page: u8) -> Layout {
        let mut layout = Layout::EMPTY;
        layout.set_page(page);
        layout
    }

    fn press(id: u8) -> InputEvent {
        InputEvent::Gesture(GestureEvent::Press { id, x: 10, y: 10 })
    }

    fn drag(id: u8) -> InputEvent {
        InputEvent::Gesture(GestureEvent::Drag {
            id,
            x: 10,
            y: 60,
            at_ms: 1,
        })
    }

    fn tap(id: u8) -> InputEvent {
        InputEvent::Gesture(GestureEvent::Tap {
            id,
            x: 10,
            y: 10,
            held_ms: 10,
            at_ms: 20,
        })
    }

    fn picture(observed: Picture) -> u8 {
        match observed {
            Picture::At(layout) => layout.page(),
            Picture::Gone => panic!("a held finger's event was taken by a page turn"),
        }
    }

    #[test]
    fn a_lift_reads_the_frame_the_finger_landed_on() {
        let mut pointers = Pointers::default();
        let down = at(1);
        let moved = at(2);
        assert_eq!(picture(pointers.observe(0, 1, &press(0), &down)), 1);
        assert_eq!(picture(pointers.observe(0, 1, &drag(0), &moved)), 1);
        assert_eq!(picture(pointers.observe(0, 1, &tap(0), &moved)), 1);
    }

    #[test]
    fn a_page_turn_ends_the_finger_that_stayed_down() {
        let mut pointers = Pointers::default();
        pointers.observe(0, 1, &press(0), &at(1));
        assert_eq!(pointers.observe(0, 2, &tap(0), &at(2)), Picture::Gone);
        assert!(matches!(
            pointers.observe(0, 2, &tap(0), &at(2)),
            Picture::At(_)
        ));
    }

    #[test]
    fn a_bare_tap_is_read_where_it_lands() {
        let mut pointers = Pointers::default();
        assert_eq!(picture(pointers.observe(0, 1, &tap(0), &at(1))), 1);
    }

    #[test]
    fn a_new_press_clears_the_lift_a_page_turn_owed() {
        let mut pointers = Pointers::default();
        pointers.observe(0, 1, &press(0), &at(1));
        assert_eq!(pointers.observe(0, 2, &drag(0), &at(2)), Picture::Gone);
        assert!(matches!(
            pointers.observe(0, 2, &press(0), &at(2)),
            Picture::At(_)
        ));
        assert!(matches!(
            pointers.observe(0, 2, &tap(0), &at(2)),
            Picture::At(_)
        ));
    }

    #[test]
    fn a_finger_first_seen_moving_owns_the_frame_it_appeared_on() {
        let mut pointers = Pointers::default();
        let seen = at(1);
        let later = at(2);
        assert_eq!(picture(pointers.observe(0, 1, &drag(5), &seen)), 1);
        assert_eq!(picture(pointers.observe(0, 1, &tap(5), &later)), 1);
    }

    #[test]
    fn two_fingers_keep_their_own_frames() {
        let mut pointers = Pointers::default();
        let first = at(1);
        let second = at(2);
        assert_eq!(picture(pointers.observe(0, 1, &press(0), &first)), 1);
        assert_eq!(picture(pointers.observe(0, 1, &press(1), &second)), 2);
        assert_eq!(picture(pointers.observe(0, 1, &tap(0), &second)), 1);
        assert_eq!(picture(pointers.observe(0, 1, &tap(1), &first)), 2);
    }

    #[test]
    fn a_third_finger_evicts_the_least_recently_seen_lease() {
        let mut pointers = Pointers::default();
        let one = at(1);
        let two = at(2);
        let three = at(3);
        pointers.observe(0, 1, &press(0), &one);
        pointers.observe(0, 1, &press(1), &two);
        pointers.observe(0, 1, &drag(1), &two);
        pointers.observe(0, 1, &press(2), &three);
        assert!(matches!(
            pointers.observe(0, 1, &tap(0), &three),
            Picture::At(_)
        ));
        assert_eq!(picture(pointers.observe(0, 1, &tap(1), &three)), 2);
    }

    /// A page-sized frame with one tagged control over its top-left corner.
    fn tagged() -> Layout {
        let mut ui = crate::shared::surface::headless();
        ui.node(iot_core::ui::Style::new().width(180).height(100).tag(7));
        crate::shared::surface::finish(&mut ui);
        let mut layout = ui.geometry();
        layout.set_page(1);
        layout
    }

    #[test]
    fn a_held_finger_supplies_the_pressed_tag() {
        let mut pointers = Pointers::default();
        pointers.observe(0, 1, &press(0), &tagged());
        assert_eq!(pointers.pressed(1), 7);
    }

    #[test]
    fn a_lift_clears_the_pressed_tag() {
        let mut pointers = Pointers::default();
        pointers.observe(0, 1, &press(0), &tagged());
        pointers.observe(0, 1, &tap(0), &tagged());
        assert_eq!(pointers.pressed(1), 0);
    }

    #[test]
    fn a_control_is_dragged_only_after_the_finger_travels() {
        let mut pointers = Pointers::default();
        let frame = tagged();
        pointers.observe(0, 1, &press(0), &frame);
        assert_eq!(pointers.pressed(1), 7);
        assert_eq!(pointers.dragged(1), 0);
        pointers.observe(
            0,
            1,
            &InputEvent::Gesture(GestureEvent::Drag {
                id: 0,
                x: 10,
                y: 60,
                at_ms: 1,
            }),
            &frame,
        );
        assert_eq!(pointers.dragged(1), 7);
    }

    #[test]
    fn the_pressed_tag_belongs_to_the_page_it_landed_on() {
        let mut pointers = Pointers::default();
        pointers.observe(0, 1, &press(0), &tagged());
        assert_eq!(pointers.pressed(1), 7);
        assert_eq!(pointers.pressed(2), 0);
    }
}
