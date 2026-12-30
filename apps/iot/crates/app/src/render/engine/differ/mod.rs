//! The central judge: diffs successive state snapshots and reports only what moved.

use crate::shared::model::{DeviceState, DisplayState, LightState, MAX_LIGHTS, SurfaceRole};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot};
use alloc::rc::Rc;
use iot_core::demand::{DemandKey, EffectiveDemand};

use super::appearance::{Appearance, Topic};
use super::projection::{frame_snapshot_into, light_appearance, status_lights};

/// Central judge of the device surface: diffs successive [`DeviceState`] snapshots and
/// reports only the appearances that changed, via a callback the render layer fans out to
/// matching renderers.
pub struct Differ {
    last: Option<Baseline>,
    /// Spare frame allocation reused once no renderer holds it any more.
    frame_scratch: Option<Rc<FrameSnapshot>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Baseline {
    frame: Rc<FrameSnapshot>,
    lights: [LightState; MAX_LIGHTS],
    display: DisplayState,
}

impl Differ {
    pub const fn new() -> Self {
        Self {
            last: None,
            frame_scratch: None,
        }
    }

    /// Diff `state` against the last snapshot, invoking `notify` per changed topic; the first
    /// call reports every known topic. Only topics whose selection moved are notified, so a
    /// renderer never receives an appearance it would have to throw away. A frame notification
    /// also lends the shared snapshot so a renderer can retain it without copying several KB.
    pub fn diff(
        &mut self,
        state: &DeviceState,
        pages: &PageSnapshot,
        demand: &EffectiveDemand,
        mut notify: impl FnMut(Appearance<'_>, Option<&Rc<FrameSnapshot>>),
    ) -> bool {
        let next_frame = self.next_frame(state, pages, demand);
        let next_lights = status_lights(state);
        let next_display = state.display;
        let display = next_frame.demand.claim(DemandKey::DISPLAY).mode;
        let display_moved = self
            .last
            .as_ref()
            .is_none_or(|last| last.frame.demand.claim(DemandKey::DISPLAY).mode != display);
        let sinks_moved = self
            .last
            .as_ref()
            .is_none_or(|last| last.display != next_display);
        let surfaces: [bool; MAX_LIGHTS] = core::array::from_fn(|instance| {
            state.surface_roles[instance] != SurfaceRole::Absent
                && self
                    .last
                    .as_ref()
                    .is_none_or(|last| last.lights[instance] != next_lights[instance])
        });
        // The screen draws the lights as well as the page, so a surface moving is also a
        // frame move; the reverse is not true, and that is what this selection keeps.
        let moved = self.last.as_ref().is_none_or(|last| {
            last.frame.as_ref() != next_frame.as_ref()
                || last.lights != next_lights
                || last.display != next_display
        }) || surfaces.iter().any(|moved| *moved);
        if display_moved {
            notify(Appearance::Demand(display), None);
        }
        if sinks_moved {
            notify(Appearance::Display(next_display), None);
        }
        if moved {
            notify(Appearance::Frame(next_frame.as_ref()), Some(&next_frame));
        }
        for (instance, moved) in surfaces.iter().enumerate() {
            if *moved {
                notify(
                    Appearance::Surface {
                        instance: instance as u8,
                        light: light_appearance(next_lights[instance]),
                    },
                    None,
                );
            }
        }
        if moved || sinks_moved {
            let previous = self.last.replace(Baseline {
                frame: next_frame,
                lights: next_lights,
                display: next_display,
            });
            if let Some(previous) = previous {
                self.frame_scratch = Some(previous.frame);
            }
        } else {
            self.frame_scratch = Some(next_frame);
        }
        moved || sinks_moved
    }

    /// Fills a frame allocation in place: reuses the spare when nothing else holds it, and
    /// otherwise allocates uninitialised so no frame is ever copied after projection.
    fn next_frame(
        &mut self,
        state: &DeviceState,
        pages: &PageSnapshot,
        demand: &EffectiveDemand,
    ) -> Rc<FrameSnapshot> {
        if let Some(mut frame) = self.frame_scratch.take()
            && let Some(target) = Rc::get_mut(&mut frame)
        {
            let ptr = target as *mut FrameSnapshot;
            // SAFETY: the allocation is uniquely held; every field is overwritten below
            // and a `FrameSnapshot` has no drop glue.
            unsafe {
                frame_snapshot_into(ptr, state, pages, demand);
            }
            return frame;
        }
        // Another renderer still holds it; drop this spare and allocate a fresh one.
        let mut frame = Rc::<FrameSnapshot>::new_uninit();
        let ptr = Rc::get_mut(&mut frame)
            .expect("freshly allocated frame is unique")
            .as_mut_ptr();
        // SAFETY: `ptr` points to the uninitialised payload of the unique allocation, and
        // `frame_snapshot_into` writes every field before the `assume_init` below.
        unsafe {
            frame_snapshot_into(ptr, state, pages, demand);
            Rc::<core::mem::MaybeUninit<FrameSnapshot>>::assume_init(frame)
        }
    }

    /// Last diffed appearance for `topic` (or `None` before the first diff), so a freshly
    /// registered renderer can catch up before the next diff.
    pub fn latest(&self, topic: Topic) -> Option<Appearance<'_>> {
        let last = self.last.as_ref()?;
        Some(match topic {
            Topic::Surface(instance) => Appearance::Surface {
                instance,
                light: light_appearance(
                    last.lights[usize::from(DeviceState::light_index(instance))],
                ),
            },
            Topic::Frame => Appearance::Frame(last.frame.as_ref()),
            Topic::Demand => Appearance::Demand(last.frame.demand.claim(DemandKey::DISPLAY).mode),
            Topic::Display => Appearance::Display(last.display),
        })
    }
}

impl Default for Differ {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
