//! Remote input registration and physical-first arbitration.
//!
//! Remote contacts arrive with the device's `now_ms` and the generations they were made
//! against. Physical touch preempts them: held remote ids are released into the existing
//! `TouchGestures` pipeline and further remote events are refused until the panel is clear.

use super::{InputEvent, MAX_TOUCH_POINTS, TouchEvent, TouchPoint, TouchStatus};

/// Remote point ids live above the controller's own slots so the two never alias.
pub const REMOTE_ID_BASE: u8 = 0x80;

/// One remote contact report, already in device coordinates and stamped by the device clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteInput {
    pub screen_id: u8,
    pub topology_gen: u32,
    pub viewport_gen: u32,
    pub layout_gen: u32,
    pub state_epoch: u32,
    pub at_ms: u64,
    pub event: TouchEvent,
}

impl RemoteInput {
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        layout_gen: u32,
        state_epoch: u32,
        at_ms: u64,
        event: TouchEvent,
    ) -> Self {
        Self {
            screen_id,
            topology_gen,
            viewport_gen,
            layout_gen,
            state_epoch,
            at_ms,
            event,
        }
    }
}

/// One remote button edge, stamped by the device clock and carrying the generations it
/// was made against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteButtonInput {
    pub screen_id: u8,
    pub topology_gen: u32,
    pub viewport_gen: u32,
    pub layout_gen: u32,
    pub state_epoch: u32,
    pub at_ms: u64,
    pub id: u8,
    pub pressed: bool,
}

impl RemoteButtonInput {
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        layout_gen: u32,
        state_epoch: u32,
        at_ms: u64,
        id: u8,
        pressed: bool,
    ) -> Self {
        Self {
            screen_id,
            topology_gen,
            viewport_gen,
            layout_gen,
            state_epoch,
            at_ms,
            id,
            pressed,
        }
    }
}

/// Default age past which a queued remote contact is stale and dropped.
pub const MAX_REMOTE_AGE_MS: u64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteArbiter {
    screen_id: u8,
    topology_gen: u32,
    viewport_gen: u32,
    layout_gen: u32,
    state_epoch: u32,
    max_age_ms: u64,
    held: [Option<u8>; MAX_TOUCH_POINTS],
    physical: [bool; MAX_TOUCH_POINTS],
    preempted: bool,
    buttons: u64,
    buttons_blocked: bool,
}

impl RemoteArbiter {
    pub const fn new(
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        layout_gen: u32,
        state_epoch: u32,
    ) -> Self {
        Self {
            screen_id,
            topology_gen,
            viewport_gen,
            layout_gen,
            state_epoch,
            max_age_ms: MAX_REMOTE_AGE_MS,
            held: [None; MAX_TOUCH_POINTS],
            physical: [false; MAX_TOUCH_POINTS],
            preempted: false,
            buttons: 0,
            buttons_blocked: false,
        }
    }

    pub const fn with_max_age(mut self, max_age_ms: u64) -> Self {
        self.max_age_ms = max_age_ms;
        self
    }

    pub const fn screen_id(self) -> u8 {
        self.screen_id
    }

    pub const fn topology_gen(self) -> u32 {
        self.topology_gen
    }

    pub const fn viewport_gen(self) -> u32 {
        self.viewport_gen
    }

    pub fn held_count(&self) -> usize {
        self.held.iter().filter(|id| id.is_some()).count()
    }

    pub fn held_buttons(&self) -> u64 {
        self.buttons
    }

    /// Whether this arbiter already accepts exactly these generations.
    pub fn versions_match(
        &self,
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        layout_gen: u32,
        state_epoch: u32,
    ) -> bool {
        self.structure_matches(screen_id, topology_gen, viewport_gen, layout_gen)
            && self.state_epoch == state_epoch
    }

    /// Whether the geometry a held contact was made against is unchanged.
    pub fn structure_matches(
        &self,
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        layout_gen: u32,
    ) -> bool {
        self.screen_id == screen_id
            && self.topology_gen == topology_gen
            && self.viewport_gen == viewport_gen
            && self.layout_gen == layout_gen
    }

    /// Updates the generations this arbiter accepts. A structural change cancels held remote
    /// contacts; a state-only epoch change keeps them held.
    pub fn set_versions(
        &mut self,
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        layout_gen: u32,
        state_epoch: u32,
    ) -> Option<InputEvent> {
        let same_structure = self.screen_id == screen_id
            && self.topology_gen == topology_gen
            && self.viewport_gen == viewport_gen
            && self.layout_gen == layout_gen;
        self.screen_id = screen_id;
        self.topology_gen = topology_gen;
        self.viewport_gen = viewport_gen;
        self.layout_gen = layout_gen;
        self.state_epoch = state_epoch;
        if same_structure {
            return None;
        }
        self.buttons = 0;
        self.release_all()
    }

    /// Physical input wins. A live physical touch releases every held remote contact and
    /// suspends remote input until every physical contact is up again.
    pub fn note_physical(&mut self, event: &InputEvent) -> Option<InputEvent> {
        let InputEvent::Touch(touch) = event else {
            return None;
        };
        for point in touch.points() {
            let slot = usize::from(point.id) % MAX_TOUCH_POINTS;
            self.physical[slot] = !matches!(point.status, TouchStatus::Release);
        }
        let live = self.physical.iter().any(|held| *held);
        if live {
            if self.preempted {
                return None;
            }
            self.preempted = true;
            self.release_all()
        } else {
            self.preempted = false;
            None
        }
    }

    /// Physical buttons preempt remote buttons the same way physical touches preempt remote
    /// contacts: held remote buttons are returned as a release mask and remote edges are
    /// refused until every physical button is up.
    pub fn note_physical_buttons(&mut self, held: u64) -> u64 {
        if held != 0 {
            if self.buttons_blocked {
                return 0;
            }
            self.buttons_blocked = true;
            core::mem::take(&mut self.buttons)
        } else {
            self.buttons_blocked = false;
            0
        }
    }

    /// Feeds one raw remote button edge. Stale, blocked, duplicate or version-mismatched
    /// edges are dropped; accepted transitions return the current level for that button.
    pub fn accept_button(&mut self, remote: RemoteButtonInput, now_ms: u64) -> Option<(u8, bool)> {
        if self.buttons_blocked
            || remote.screen_id != self.screen_id
            || remote.topology_gen != self.topology_gen
            || remote.viewport_gen != self.viewport_gen
            || remote.layout_gen != self.layout_gen
            || now_ms.saturating_sub(remote.at_ms) > self.max_age_ms
            || remote.id >= 64
        {
            return None;
        }
        let bit = 1u64 << remote.id;
        let held = self.buttons & bit != 0;
        if remote.state_epoch != self.state_epoch && !held {
            return None;
        }
        if remote.pressed {
            if held {
                return None;
            }
            self.buttons |= bit;
        } else {
            if !held {
                return None;
            }
            self.buttons &= !bit;
        }
        Some((remote.id, remote.pressed))
    }

    /// Clears every held remote button and returns their id mask for runtime cancellation.
    pub fn release_buttons(&mut self) -> u64 {
        core::mem::take(&mut self.buttons)
    }

    /// Feeds one remote report. Stale, off-screen, preempted or version-mismatched reports
    /// are dropped; accepted points are offset into the remote id range. Contact state is
    /// updated incrementally so separate per-contact reports keep all held contacts.
    pub fn accept(&mut self, remote: RemoteInput, now_ms: u64) -> Option<InputEvent> {
        if self.preempted
            || remote.screen_id != self.screen_id
            || remote.topology_gen != self.topology_gen
            || remote.viewport_gen != self.viewport_gen
            || remote.layout_gen != self.layout_gen
            || now_ms.saturating_sub(remote.at_ms) > self.max_age_ms
        {
            return None;
        }
        let mapped = self.map_touch(remote.event);
        if mapped.len == 0 {
            return None;
        }
        if remote.state_epoch != self.state_epoch
            && mapped.points().iter().any(|point| {
                point.status == TouchStatus::Down || !self.held.contains(&Some(point.id))
            })
        {
            return None;
        }
        for point in mapped.points() {
            let contains = self.held.contains(&Some(point.id));
            match point.status {
                TouchStatus::Down | TouchStatus::Contact => {
                    if !contains
                        && let Some(slot) = self.held.iter_mut().find(|slot| slot.is_none())
                    {
                        *slot = Some(point.id);
                    }
                }
                TouchStatus::Release => {
                    if let Some(slot) = self.held.iter_mut().find(|slot| **slot == Some(point.id)) {
                        *slot = None;
                    }
                }
            }
        }
        Some(InputEvent::Touch(mapped))
    }

    /// A synthetic release for one remote contact id, used when a remote view detaches.
    pub fn release(&mut self, id: u8) -> Option<InputEvent> {
        let mapped = REMOTE_ID_BASE | (id & 0x7f);
        let slot = self.held.iter_mut().find(|held| **held == Some(mapped))?;
        *slot = None;
        let mut points = [TouchPoint {
            id: mapped,
            x: 0,
            y: 0,
            status: TouchStatus::Release,
        }; MAX_TOUCH_POINTS];
        points[0].id = mapped;
        Some(InputEvent::Touch(TouchEvent { points, len: 1 }))
    }

    /// A synthetic release for every remote contact currently held.
    pub fn release_all(&mut self) -> Option<InputEvent> {
        let mut points = [TouchPoint {
            id: 0,
            x: 0,
            y: 0,
            status: TouchStatus::Release,
        }; MAX_TOUCH_POINTS];
        let mut len = 0u8;
        for id in self.held.iter_mut().filter_map(Option::take) {
            points[usize::from(len)] = TouchPoint {
                id,
                x: 0,
                y: 0,
                status: TouchStatus::Release,
            };
            len += 1;
        }
        (len > 0).then_some(InputEvent::Touch(TouchEvent { points, len }))
    }

    fn map_touch(&self, event: TouchEvent) -> TouchEvent {
        let mut points = [TouchPoint {
            id: 0,
            x: 0,
            y: 0,
            status: TouchStatus::Release,
        }; MAX_TOUCH_POINTS];
        let count = usize::from(event.len).min(MAX_TOUCH_POINTS);
        for (slot, point) in points.iter_mut().zip(event.points.iter()).take(count) {
            *slot = TouchPoint {
                id: REMOTE_ID_BASE | (point.id & 0x7f),
                ..*point
            };
        }
        TouchEvent {
            points,
            len: count as u8,
        }
    }
}

impl TouchEvent {
    pub fn points(&self) -> &[TouchPoint] {
        &self.points[..usize::from(self.len).min(MAX_TOUCH_POINTS)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(id: u8, status: TouchStatus) -> InputEvent {
        let mut points = [TouchPoint {
            id: 0,
            x: 0,
            y: 0,
            status: TouchStatus::Release,
        }; MAX_TOUCH_POINTS];
        points[0] = TouchPoint {
            id,
            x: 40,
            y: 50,
            status,
        };
        InputEvent::Touch(TouchEvent { points, len: 1 })
    }

    fn remote(at_ms: u64, status: TouchStatus) -> RemoteInput {
        let InputEvent::Touch(event) = touch(3, status) else {
            unreachable!()
        };
        RemoteInput::new(7, 2, 4, 0, 0, at_ms, event)
    }

    #[test]
    fn remote_contacts_are_offset_above_physical_ids() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        let Some(InputEvent::Touch(event)) = arbiter.accept(remote(100, TouchStatus::Down), 110)
        else {
            panic!("accepted");
        };
        assert_eq!(event.points()[0].id, REMOTE_ID_BASE | 3);
        assert_eq!(arbiter.held_count(), 1);
        let Some(InputEvent::Touch(up)) = arbiter.accept(remote(120, TouchStatus::Release), 125)
        else {
            panic!("released");
        };
        assert_eq!(up.points()[0].status, TouchStatus::Release);
        assert_eq!(arbiter.held_count(), 0);
    }

    #[test]
    fn physical_touch_preempts_and_releases_remote_contacts() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        assert!(
            arbiter
                .accept(remote(100, TouchStatus::Down), 100)
                .is_some()
        );
        let Some(InputEvent::Touch(cancel)) = arbiter.note_physical(&touch(0, TouchStatus::Down))
        else {
            panic!("remote contact must be cancelled");
        };
        assert_eq!(cancel.points()[0].status, TouchStatus::Release);
        assert_eq!(cancel.points()[0].id, REMOTE_ID_BASE | 3);
        assert!(
            arbiter
                .accept(remote(110, TouchStatus::Contact), 110)
                .is_none()
        );
        assert!(
            arbiter
                .note_physical(&touch(0, TouchStatus::Release))
                .is_none()
        );
        assert!(
            arbiter
                .accept(remote(120, TouchStatus::Down), 120)
                .is_some()
        );
    }

    #[test]
    fn stale_or_mismatched_remote_reports_are_dropped() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0).with_max_age(100);
        assert!(arbiter.accept(remote(0, TouchStatus::Down), 200).is_none());
        let stale = remote(0, TouchStatus::Down);
        let RemoteInput { event, .. } = stale;
        assert!(
            arbiter
                .accept(RemoteInput::new(8, 2, 4, 0, 0, 200, event), 200)
                .is_none()
        );
        assert!(
            arbiter
                .accept(remote(200, TouchStatus::Down), 200)
                .is_some()
        );
    }

    #[test]
    fn separate_contact_reports_keep_other_held_contacts() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        let mut two = TouchEvent {
            points: [TouchPoint {
                id: 0,
                x: 0,
                y: 0,
                status: TouchStatus::Release,
            }; MAX_TOUCH_POINTS],
            len: 2,
        };
        two.points[0] = TouchPoint {
            id: 3,
            x: 40,
            y: 50,
            status: TouchStatus::Down,
        };
        two.points[1] = TouchPoint {
            id: 5,
            x: 60,
            y: 70,
            status: TouchStatus::Down,
        };
        assert!(
            arbiter
                .accept(RemoteInput::new(7, 2, 4, 0, 0, 100, two), 100)
                .is_some()
        );
        assert_eq!(arbiter.held_count(), 2);
        assert!(
            arbiter
                .accept(remote(110, TouchStatus::Release), 110)
                .is_some()
        );
        assert_eq!(arbiter.held_count(), 1);
        let Some(InputEvent::Touch(cancel)) = arbiter.release_all() else {
            panic!("remaining contact is released");
        };
        assert_eq!(cancel.points()[0].id, REMOTE_ID_BASE | 5);
    }

    #[test]
    fn detaching_one_view_releases_only_its_held_contact() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        assert!(
            arbiter
                .accept(remote(100, TouchStatus::Down), 100)
                .is_some()
        );
        let Some(InputEvent::Touch(cancel)) = arbiter.release(3) else {
            panic!("held contact releases");
        };
        assert_eq!(cancel.points()[0].status, TouchStatus::Release);
        assert_eq!(cancel.points()[0].id, REMOTE_ID_BASE | 3);
        assert_eq!(arbiter.held_count(), 0);
        assert!(arbiter.release(3).is_none());
    }

    #[test]
    fn physical_preemption_stays_until_every_contact_lifts() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        assert!(
            arbiter
                .accept(remote(100, TouchStatus::Down), 100)
                .is_some()
        );
        let mut both = TouchEvent {
            points: [TouchPoint {
                id: 0,
                x: 0,
                y: 0,
                status: TouchStatus::Release,
            }; MAX_TOUCH_POINTS],
            len: 2,
        };
        both.points[0] = TouchPoint {
            id: 0,
            x: 1,
            y: 2,
            status: TouchStatus::Down,
        };
        both.points[1] = TouchPoint {
            id: 1,
            x: 3,
            y: 4,
            status: TouchStatus::Down,
        };
        assert!(arbiter.note_physical(&InputEvent::Touch(both)).is_some());
        let mut lift_one = both;
        lift_one.points[1].status = TouchStatus::Release;
        assert!(
            arbiter
                .note_physical(&InputEvent::Touch(lift_one))
                .is_none()
        );
        assert!(
            arbiter
                .accept(remote(110, TouchStatus::Down), 110)
                .is_none()
        );
        let mut lift_rest = lift_one;
        lift_rest.points[0].status = TouchStatus::Release;
        lift_rest.points[1].status = TouchStatus::Release;
        assert!(
            arbiter
                .note_physical(&InputEvent::Touch(lift_rest))
                .is_none()
        );
        assert!(
            arbiter
                .accept(remote(120, TouchStatus::Down), 120)
                .is_some()
        );
    }

    #[test]
    fn version_change_cancels_held_contacts() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        assert!(
            arbiter
                .accept(remote(100, TouchStatus::Down), 100)
                .is_some()
        );
        let Some(InputEvent::Touch(cancel)) = arbiter.set_versions(7, 3, 4, 0, 0) else {
            panic!("topology change must cancel held remote input");
        };
        assert_eq!(cancel.points()[0].status, TouchStatus::Release);
        assert!(
            arbiter
                .accept(remote(110, TouchStatus::Contact), 110)
                .is_none()
        );
    }

    #[test]
    fn page_change_releases_held_contacts_and_rejects_old_layouts() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        assert!(
            arbiter
                .accept(remote(100, TouchStatus::Down), 100)
                .is_some()
        );
        let Some(InputEvent::Touch(cancel)) = arbiter.set_versions(7, 2, 4, 1, 1) else {
            panic!("page change must cancel held remote input");
        };
        assert_eq!(cancel.points()[0].status, TouchStatus::Release);
        let RemoteInput { event, .. } = remote(110, TouchStatus::Contact);
        let stale = RemoteInput::new(7, 2, 4, 0, 0, 110, event);
        assert!(arbiter.accept(stale, 110).is_none());
        let current = RemoteInput::new(7, 2, 4, 1, 1, 120, event);
        assert!(arbiter.accept(current, 120).is_some());
    }

    fn remote_button(at_ms: u64, id: u8, pressed: bool) -> RemoteButtonInput {
        RemoteButtonInput::new(7, 2, 4, 3, 1, at_ms, id, pressed)
    }

    #[test]
    fn remote_button_edges_track_hold_and_reject_duplicates_stale_and_mismatch() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 3, 1).with_max_age(100);
        assert_eq!(
            arbiter.accept_button(remote_button(100, 0, true), 110),
            Some((0, true))
        );
        assert_eq!(arbiter.held_buttons(), 1);
        assert_eq!(
            arbiter.accept_button(remote_button(110, 0, true), 120),
            None
        );
        assert_eq!(arbiter.accept_button(remote_button(0, 1, true), 200), None);
        assert_eq!(
            arbiter.accept_button(RemoteButtonInput::new(7, 3, 4, 3, 1, 120, 0, false), 120),
            None
        );
        assert_eq!(
            arbiter.accept_button(remote_button(120, 0, false), 130),
            Some((0, false))
        );
        assert_eq!(arbiter.held_buttons(), 0);
        assert_eq!(
            arbiter.accept_button(remote_button(130, 0, false), 130),
            None
        );
        assert_eq!(
            arbiter.accept_button(remote_button(130, 64, true), 130),
            None
        );
    }

    #[test]
    fn physical_button_preempts_and_releases_remote_buttons() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 3, 1);
        assert_eq!(
            arbiter.accept_button(remote_button(100, 0, true), 100),
            Some((0, true))
        );
        assert_eq!(
            arbiter.accept_button(remote_button(100, 3, true), 100),
            Some((3, true))
        );
        assert_eq!(arbiter.note_physical_buttons(1), 0b1001);
        assert_eq!(arbiter.held_buttons(), 0);
        assert_eq!(arbiter.note_physical_buttons(1), 0, "already released once");
        assert_eq!(
            arbiter.accept_button(remote_button(110, 0, true), 110),
            None
        );
        assert_eq!(arbiter.note_physical_buttons(0), 0);
        assert_eq!(
            arbiter.accept_button(remote_button(120, 0, true), 120),
            Some((0, true))
        );
    }

    #[test]
    fn release_buttons_and_version_changes_drop_held_remote_buttons() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 3, 1);
        assert_eq!(
            arbiter.accept_button(remote_button(100, 2, true), 100),
            Some((2, true))
        );
        assert_eq!(arbiter.release_buttons(), 0b100);
        assert_eq!(arbiter.held_buttons(), 0);

        assert_eq!(
            arbiter.accept_button(remote_button(110, 1, true), 110),
            Some((1, true))
        );
        assert!(arbiter.set_versions(7, 2, 4, 3, 2).is_none());
        assert_eq!(
            arbiter.held_buttons(),
            0b10,
            "a state-only epoch update keeps the button held"
        );
        assert_eq!(
            arbiter.accept_button(remote_button(120, 1, false), 120),
            Some((1, false)),
            "the held button can still lift with its older epoch"
        );
        assert_eq!(
            arbiter.accept_button(remote_button(130, 1, true), 130),
            None
        );
        let current = RemoteButtonInput::new(7, 2, 4, 3, 2, 140, 1, true);
        assert_eq!(arbiter.accept_button(current, 140), Some((1, true)));
        assert!(arbiter.set_versions(7, 2, 4, 4, 2).is_none());
        assert_eq!(
            arbiter.held_buttons(),
            0,
            "a structure change drops the held button"
        );
    }

    #[test]
    fn state_epoch_keeps_held_contacts_but_not_new_ones() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4, 0, 0);
        assert!(
            arbiter
                .accept(remote(100, TouchStatus::Down), 100)
                .is_some()
        );
        assert!(arbiter.set_versions(7, 2, 4, 0, 1).is_none());
        assert_eq!(arbiter.held_count(), 1);
        assert!(
            arbiter
                .accept(remote(110, TouchStatus::Contact), 110)
                .is_some(),
            "a held contact continues across a state epoch"
        );
        assert!(
            arbiter
                .accept(remote(120, TouchStatus::Release), 120)
                .is_some()
        );
        assert!(
            arbiter
                .accept(remote(130, TouchStatus::Down), 130)
                .is_none(),
            "a new contact still needs the current epoch"
        );
        let current = RemoteInput::new(7, 2, 4, 0, 1, 140, {
            let RemoteInput { event, .. } = remote(0, TouchStatus::Down);
            event
        });
        assert!(arbiter.accept(current, 140).is_some());
    }
}
