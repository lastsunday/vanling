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
    pub at_ms: u64,
    pub event: TouchEvent,
}

impl RemoteInput {
    pub const fn new(
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        at_ms: u64,
        event: TouchEvent,
    ) -> Self {
        Self {
            screen_id,
            topology_gen,
            viewport_gen,
            at_ms,
            event,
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
    max_age_ms: u64,
    held: [Option<u8>; MAX_TOUCH_POINTS],
    physical: [bool; MAX_TOUCH_POINTS],
    preempted: bool,
}

impl RemoteArbiter {
    pub const fn new(screen_id: u8, topology_gen: u32, viewport_gen: u32) -> Self {
        Self {
            screen_id,
            topology_gen,
            viewport_gen,
            max_age_ms: MAX_REMOTE_AGE_MS,
            held: [None; MAX_TOUCH_POINTS],
            physical: [false; MAX_TOUCH_POINTS],
            preempted: false,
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

    /// Updates the generations this arbiter accepts. A change cancels held remote contacts.
    pub fn set_versions(
        &mut self,
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
    ) -> Option<InputEvent> {
        if self.screen_id == screen_id
            && self.topology_gen == topology_gen
            && self.viewport_gen == viewport_gen
        {
            return None;
        }
        self.screen_id = screen_id;
        self.topology_gen = topology_gen;
        self.viewport_gen = viewport_gen;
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

    /// Feeds one remote report. Stale, off-screen, preempted or version-mismatched reports
    /// are dropped; accepted points are offset into the remote id range. Contact state is
    /// updated incrementally so separate per-contact reports keep all held contacts.
    pub fn accept(&mut self, remote: RemoteInput, now_ms: u64) -> Option<InputEvent> {
        if self.preempted
            || remote.screen_id != self.screen_id
            || remote.topology_gen != self.topology_gen
            || remote.viewport_gen != self.viewport_gen
            || now_ms.saturating_sub(remote.at_ms) > self.max_age_ms
        {
            return None;
        }
        let mapped = self.map_touch(remote.event);
        if mapped.len == 0 {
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

    /// A synthetic release for one remote contact id, used when a semantic view detaches.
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
        RemoteInput::new(7, 2, 4, at_ms, event)
    }

    #[test]
    fn remote_contacts_are_offset_above_physical_ids() {
        let mut arbiter = RemoteArbiter::new(7, 2, 4);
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
        let mut arbiter = RemoteArbiter::new(7, 2, 4);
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
        let mut arbiter = RemoteArbiter::new(7, 2, 4).with_max_age(100);
        assert!(arbiter.accept(remote(0, TouchStatus::Down), 200).is_none());
        let stale = remote(0, TouchStatus::Down);
        let RemoteInput { event, .. } = stale;
        assert!(
            arbiter
                .accept(RemoteInput::new(8, 2, 4, 200, event), 200)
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
        let mut arbiter = RemoteArbiter::new(7, 2, 4);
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
                .accept(RemoteInput::new(7, 2, 4, 100, two), 100)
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
        let mut arbiter = RemoteArbiter::new(7, 2, 4);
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
        let mut arbiter = RemoteArbiter::new(7, 2, 4);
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
        let mut arbiter = RemoteArbiter::new(7, 2, 4);
        assert!(
            arbiter
                .accept(remote(100, TouchStatus::Down), 100)
                .is_some()
        );
        let Some(InputEvent::Touch(cancel)) = arbiter.set_versions(7, 3, 4) else {
            panic!("topology change must cancel held remote input");
        };
        assert_eq!(cancel.points()[0].status, TouchStatus::Release);
        assert!(
            arbiter
                .accept(remote(110, TouchStatus::Contact), 110)
                .is_none()
        );
    }
}
