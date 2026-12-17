//! The central judge: diffs successive state snapshots and reports only what moved.

use crate::shared::model::{DeviceState, LightState, MAX_LIGHTS, SurfaceRole};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot};
use alloc::boxed::Box;
use iot_core::demand::{DemandKey, EffectiveDemand};

use super::appearance::{Appearance, Topic};
use super::projection::{frame_snapshot, light_appearance, status_lights};

/// Central judge of the device surface: diffs successive [`DeviceState`] snapshots and
/// reports only the appearances that changed, via a callback the render layer fans out to
/// matching renderers.
pub struct Differ {
    last: Option<Box<Baseline>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Baseline {
    frame: FrameSnapshot,
    lights: [LightState; MAX_LIGHTS],
}

impl Differ {
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// Diff `state` against the last snapshot, invoking `notify` per changed topic; the first
    /// call reports every known topic. Only topics whose selection moved are notified, so a
    /// renderer never receives an appearance it would have to throw away.
    pub fn diff(
        &mut self,
        state: &DeviceState,
        pages: PageSnapshot,
        demand: &EffectiveDemand,
        mut notify: impl FnMut(Appearance<'_>),
    ) -> bool {
        let next = Baseline {
            frame: frame_snapshot(state, pages, demand),
            lights: status_lights(state),
        };
        let display = next.frame.demand.claim(DemandKey::DISPLAY).mode;
        let display_moved = self
            .last
            .as_deref()
            .is_none_or(|last| last.frame.demand.claim(DemandKey::DISPLAY).mode != display);
        let surfaces: [bool; MAX_LIGHTS] = core::array::from_fn(|instance| {
            state.surface_roles[instance] != SurfaceRole::Absent
                && self
                    .last
                    .as_deref()
                    .is_none_or(|last| last.lights[instance] != next.lights[instance])
        });
        // The screen draws the lights as well as the page, so a surface moving is also a
        // frame move; the reverse is not true, and that is what this selection keeps.
        let moved = self.last.as_deref() != Some(&next) || surfaces.iter().any(|moved| *moved);
        if display_moved {
            notify(Appearance::Demand(display));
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
        if moved {
            match &mut self.last {
                Some(last) => **last = next,
                None => self.last = Some(Box::new(next)),
            }
        }
        moved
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
