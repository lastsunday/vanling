//! The frame pacer: the loop's clocks, and the deadline it sleeps to.

use embassy_time::{Duration, Instant};

pub const STEP_MS: u32 = 20;

/// What the loop does after a frame: sleep to the next deadline, or wait for a wake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// The next frame is due then. Nothing else is awaited: a boundary is at most one step away.
    Until(Instant),
    /// Nothing wants a timed frame; wait for an intent or a worker's wake.
    Park,
}

/// The loop's timing: the frame clock renderers read, and the deadline it sleeps to.
///
/// A pass advances frame time by one [`STEP_MS`] however long its work took. With something
/// active the pacer is periodic at that step; with nothing to animate it parks, and the loop
/// waits for an intent or a worker's wake instead.
pub struct FramePacer {
    frame_ms: u32,
    deadline: Instant,
}

impl FramePacer {
    pub const fn new(now: Instant) -> Self {
        Self {
            frame_ms: 0,
            deadline: now,
        }
    }

    pub const fn frame_ms(&self) -> u32 {
        self.frame_ms
    }

    /// Ends the frame that just ran and answers when the next one is due.
    ///
    /// The deadline is always at least one step ahead of `now`. A deadline already behind it
    /// returns `Ready` on its first poll, so awaiting it would not hand the executor to any
    /// other task: a camera frame costs ~200 ms of work against a 20 ms step, and with the
    /// page repainting the sockets, the audio ring and HTTP all waited for it — measured as a
    /// 30 s HTTP stall on the page port (`@/records/iot/https-ws.md`). A late pass therefore
    /// drops the steps it missed, and frame time moves to the wall clock with them so
    /// animation does not run slow for the rest of the boot.
    pub fn end_frame(&mut self, active: bool, now: Instant) -> Wait {
        if !active {
            self.frame_ms = self.frame_ms.wrapping_add(STEP_MS);
            return Wait::Park;
        }
        let step = Duration::from_millis(STEP_MS.into());
        let next = self.deadline + step;
        if now < next {
            self.frame_ms = self.frame_ms.wrapping_add(STEP_MS);
            self.deadline = next;
        } else {
            let late_ms = now.saturating_duration_since(self.deadline).as_millis() as u32;
            let dropped_ms = (late_ms / STEP_MS) * STEP_MS;
            self.frame_ms = self.frame_ms.wrapping_add(STEP_MS + dropped_ms);
            self.deadline = now + step;
        }
        Wait::Until(self.deadline)
    }

    pub fn reanchor(&mut self, now: Instant) {
        self.deadline = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(ms: u64) -> Instant {
        Instant::from_millis(ms)
    }

    #[test]
    fn the_first_frame_is_drawn_at_zero_and_the_next_is_one_step_away() {
        let mut pacer = FramePacer::new(at(1_000));
        assert_eq!(pacer.frame_ms(), 0);
        assert_eq!(pacer.end_frame(true, at(1_000)), Wait::Until(at(1_020)));
        assert_eq!(pacer.frame_ms(), STEP_MS);
    }

    #[test]
    fn active_passes_stay_on_the_grid_however_late_the_work_is() {
        let mut pacer = FramePacer::new(at(1_000));
        assert_eq!(pacer.end_frame(true, at(1_000)), Wait::Until(at(1_020)));
        assert_eq!(pacer.end_frame(true, at(1_020)), Wait::Until(at(1_040)));
        assert_eq!(pacer.end_frame(true, at(1_040)), Wait::Until(at(1_060)));
        assert_eq!(pacer.frame_ms(), 3 * STEP_MS);
    }

    #[test]
    fn a_parked_pass_asks_to_park_and_re_anchoring_puts_the_next_frame_after_the_wake() {
        let mut pacer = FramePacer::new(at(1_000));
        assert_eq!(pacer.end_frame(false, at(1_000)), Wait::Park);
        assert_eq!(pacer.frame_ms(), STEP_MS);
        pacer.reanchor(at(5_000));
        assert_eq!(pacer.end_frame(true, at(5_000)), Wait::Until(at(5_020)));
    }

    #[test]
    fn a_late_frame_never_hands_the_loop_a_deadline_in_the_past() {
        let mut pacer = FramePacer::new(at(1_000));
        let _ = pacer.end_frame(true, at(1_000));
        let _ = pacer.end_frame(true, at(1_000));
        // The third pass starts at 1_040 and finishes 60 ms later, which is past its own step.
        assert_eq!(
            pacer.end_frame(true, at(1_100)),
            Wait::Until(at(1_120)),
            "a deadline at 1_060 would be ready on the first poll"
        );
        assert_eq!(
            pacer.frame_ms(),
            3 * STEP_MS + 60,
            "frame time moves to the wall clock instead of replaying the dropped steps"
        );
    }

    #[test]
    fn a_stall_past_the_bound_drops_the_extra_steps_and_keeps_frame_time_on_the_wall_clock() {
        let mut pacer = FramePacer::new(at(1_000));
        let _ = pacer.end_frame(true, at(1_000));
        let _ = pacer.end_frame(true, at(1_000));
        let stalled_at = at(9_000);

        assert_eq!(
            pacer.end_frame(true, stalled_at),
            Wait::Until(at(9_020)),
            "the next frame is one step from the moment the stall ended"
        );
        assert_eq!(pacer.frame_ms(), 8_020);

        for _ in 0..4 {
            let wait = pacer.end_frame(true, stalled_at);
            assert!(
                matches!(wait, Wait::Until(deadline) if deadline > stalled_at),
                "a wait behind `now` is what starved the executor"
            );
        }
        assert_eq!(pacer.frame_ms(), 8_100);
    }
}
