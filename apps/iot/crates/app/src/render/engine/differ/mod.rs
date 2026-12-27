//! The central judge: diffs successive state snapshots and reports only what moved.

use crate::shared::model::{DeviceState, DisplayState, LightState, MAX_LIGHTS, SurfaceRole};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot};
use alloc::boxed::Box;
use core::ptr::addr_of_mut;
use iot_core::demand::{DemandKey, EffectiveDemand};

use super::appearance::{Appearance, Topic};
use super::projection::{frame_snapshot_into, light_appearance, status_lights};

/// Central judge of the device surface: diffs successive [`DeviceState`] snapshots and
/// reports only the appearances that changed, via a callback the render layer fans out to
/// matching renderers.
pub struct Differ {
    last: Option<Box<Baseline>>,
    /// Reused allocation the next baseline is written into, so a tick does not allocate.
    scratch: Option<Box<core::mem::MaybeUninit<Baseline>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Baseline {
    frame: FrameSnapshot,
    lights: [LightState; MAX_LIGHTS],
    display: DisplayState,
}

impl Differ {
    pub const fn new() -> Self {
        Self {
            last: None,
            scratch: None,
        }
    }

    /// Diff `state` against the last snapshot, invoking `notify` per changed topic; the first
    /// call reports every known topic. Only topics whose selection moved are notified, so a
    /// renderer never receives an appearance it would have to throw away.
    pub fn diff(
        &mut self,
        state: &DeviceState,
        pages: &PageSnapshot,
        demand: &EffectiveDemand,
        mut notify: impl FnMut(Appearance<'_>),
    ) -> bool {
        let mut scratch: Box<core::mem::MaybeUninit<Baseline>> =
            self.scratch.take().unwrap_or_else(Box::new_uninit);
        let next_ptr = scratch.as_mut_ptr();
        // SAFETY: `next_ptr` is a fresh or reused allocation of `Baseline`'s layout. Every field
        // is overwritten below before the reference is formed, and the baseline has no drop glue.
        unsafe {
            frame_snapshot_into(addr_of_mut!((*next_ptr).frame), state, pages, demand);
            addr_of_mut!((*next_ptr).lights).write(status_lights(state));
            addr_of_mut!((*next_ptr).display).write(state.display);
        }
        // SAFETY: all fields were initialised above.
        let next: &Baseline = unsafe { &*next_ptr };
        let display = next.frame.demand.claim(DemandKey::DISPLAY).mode;
        let display_moved = self
            .last
            .as_deref()
            .is_none_or(|last| last.frame.demand.claim(DemandKey::DISPLAY).mode != display);
        let sinks_moved = self
            .last
            .as_deref()
            .is_none_or(|last| last.display != next.display);
        let surfaces: [bool; MAX_LIGHTS] = core::array::from_fn(|instance| {
            state.surface_roles[instance] != SurfaceRole::Absent
                && self
                    .last
                    .as_deref()
                    .is_none_or(|last| last.lights[instance] != next.lights[instance])
        });
        // The screen draws the lights as well as the page, so a surface moving is also a
        // frame move; the reverse is not true, and that is what this selection keeps.
        let moved = self.last.as_deref() != Some(next) || surfaces.iter().any(|moved| *moved);
        if display_moved {
            notify(Appearance::Demand(display));
        }
        if sinks_moved {
            notify(Appearance::Display(next.display));
        }
        if moved {
            notify(Appearance::Frame(&next.frame));
        }
        for (instance, moved) in surfaces.iter().enumerate() {
            if *moved {
                notify(Appearance::Surface {
                    instance: instance as u8,
                    light: light_appearance(next.lights[instance]),
                });
            }
        }
        if moved || sinks_moved {
            // SAFETY: the scratch was fully initialised above.
            let filled = unsafe { scratch.assume_init() };
            match self.last.take() {
                Some(old) => {
                    self.last = Some(filled);
                    // The previous baseline's allocation becomes the next scratch slot.
                    let raw = Box::into_raw(old);
                    // SAFETY: `MaybeUninit<T>` has the same layout as `T`; the value is valid as
                    // maybe-uninitialised and will be overwritten before being read again.
                    scratch =
                        unsafe { Box::from_raw(raw.cast::<core::mem::MaybeUninit<Baseline>>()) };
                }
                None => {
                    self.last = Some(filled);
                    scratch = Box::new_uninit();
                }
            }
        }
        self.scratch = Some(scratch);
        moved || sinks_moved
    }

    /// Last diffed appearance for `topic` (or `None` before the first diff), so a freshly
    /// registered renderer can catch up before the next diff.
    pub fn latest(&self, topic: Topic) -> Option<Appearance<'_>> {
        let last = self.last.as_deref()?;
        Some(match topic {
            Topic::Surface(instance) => Appearance::Surface {
                instance,
                light: light_appearance(
                    last.lights[usize::from(DeviceState::light_index(instance))],
                ),
            },
            Topic::Frame => Appearance::Frame(&last.frame),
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
