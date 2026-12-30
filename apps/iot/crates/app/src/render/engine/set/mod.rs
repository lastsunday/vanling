//! The renderers a device carries, fed from one diff.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::appearance::Topic;
use super::differ::Differ;
use super::renderer::{Drive, Renderer};
use crate::shared::model::DeviceState;
use crate::shared::snapshot::PageSnapshot;
use iot_core::demand::EffectiveDemand;
use iot_core::ui::Layout;

struct Slot {
    drive: Drive,
    renderer: Box<dyn Renderer>,
}

/// The renderers a device carries, fed from one [`Differ`] diff.
pub struct RenderSet {
    differ: Differ,
    slots: Vec<Slot>,
}

impl RenderSet {
    pub const fn new() -> Self {
        Self {
            differ: Differ::new(),
            slots: Vec::new(),
        }
    }

    /// Adds a renderer and hands it the appearances the differ has already seen, so a
    /// renderer that arrives after the first diff is not left showing nothing.
    pub fn register(&mut self, renderer: Box<dyn Renderer>, now_ms: u32) {
        let mut slot = Slot {
            drive: Drive::Idle,
            renderer,
        };
        let topics: Vec<Topic> = slot.renderer.topics().to_vec();
        for topic in topics {
            if let Some(appearance) = self.differ.latest(topic) {
                slot.drive = slot
                    .drive
                    .or(slot.renderer.on_appearance(appearance, now_ms));
            }
        }
        self.slots.push(slot);
    }

    /// A lane changed outside the state diff (a browser asked for a stream): the next tick
    /// must step every renderer, because none of them saw an appearance.
    pub fn wake(&mut self) {
        for slot in &mut self.slots {
            slot.drive = Drive::TimeDriven;
        }
    }

    /// Diffs the state, fans the changed appearances out to the renderers that claim those
    /// topics, and steps the ones that asked for time. Answers whether any still wants frames.
    // Kept out of line so the diff's snapshots do not live in the coordinator loop's stack
    // frame during the voice/recording encode chain.
    #[inline(never)]
    pub fn tick(
        &mut self,
        state: &DeviceState,
        pages: &PageSnapshot,
        demand: &EffectiveDemand,
        now_ms: u32,
    ) -> bool {
        let differ = &mut self.differ;
        let slots = &mut self.slots;
        differ.diff(state, pages, demand, |appearance, shared| {
            let topic = appearance.topic();
            for slot in slots.iter_mut() {
                if slot.renderer.topics().contains(&topic) {
                    slot.drive = slot.drive.or(slot
                        .renderer
                        .on_appearance_shared(appearance, shared, now_ms));
                }
            }
        });
        let mut any = false;
        for slot in self.slots.iter_mut() {
            if slot.drive == Drive::TimeDriven {
                slot.drive = slot.renderer.step(now_ms);
            }
            if slot.drive == Drive::TimeDriven {
                any = true;
            }
        }
        any
    }

    /// The panel's last geometry, so input can name what it touched.
    pub fn layout(&self) -> Layout {
        self.slots
            .iter()
            .find_map(|slot| slot.renderer.layout())
            .unwrap_or_default()
    }

    /// Ships what the last [`RenderSet::tick`] buffered. Awaited rather than folded into the
    /// tick because the screen's transfer yields between DMA chunks, and the tick must stay a
    /// plain state diff for the callers that only want to know whether frames are still due.
    pub async fn flush(&mut self) {
        for slot in self.slots.iter_mut() {
            if let Some(flush) = slot.renderer.flush() {
                flush.await;
            }
        }
    }
}

impl Default for RenderSet {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
