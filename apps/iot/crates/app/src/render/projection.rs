//! Projection-only renderer: publishes state snapshots to semantic and scene views without
//! rasterising pixels or driving a physical panel. Used when `projection` is compiled without
//! `raster`; zero work when no remote view holds demand.

use crate::render::RemoteSink;
use crate::render::{Appearance, Drive, Renderer, Topic};
use crate::shared::snapshot::{FrameOverrides, FrameSnapshot};
use iot_core::ui::Layout;

pub(crate) struct ProjectionRenderer {
    instance: u8,
    remote: &'static dyn RemoteSink,
    topics: [Topic; 1],
    last: Option<FrameSnapshot>,
}

pub(crate) fn build(
    instance: u8,
    remote: &'static dyn RemoteSink,
) -> Option<alloc::boxed::Box<dyn Renderer>> {
    Some(alloc::boxed::Box::new(ProjectionRenderer {
        instance,
        remote,
        topics: [Topic::Frame],
        last: None,
    }))
}

impl ProjectionRenderer {
    fn offer(&self, snapshot: &FrameSnapshot) {
        if self.remote.has_demand(self.instance) {
            self.remote.offer_snapshot_with_pixels(
                self.instance,
                snapshot,
                None,
                FrameOverrides::default(),
            );
        }
    }
}

impl Renderer for ProjectionRenderer {
    fn topics(&self) -> &[Topic] {
        &self.topics
    }

    fn layout(&self) -> Option<Layout> {
        None
    }

    fn flush<'a>(
        &'a mut self,
    ) -> Option<core::pin::Pin<alloc::boxed::Box<dyn core::future::Future<Output = ()> + 'a>>> {
        None
    }

    fn on_appearance(&mut self, appearance: Appearance<'_>, _now_ms: u32) -> Drive {
        match appearance {
            Appearance::Frame(frame) => {
                let changed = self.last != Some(*frame);
                self.last = Some(*frame);
                if changed {
                    self.offer(frame);
                }
            }
            Appearance::Display(_) | Appearance::Surface { .. } | Appearance::Demand(_) => {}
        }
        Drive::Idle
    }

    fn step(&mut self, _now_ms: u32) -> Drive {
        if self.remote.take_snapshot_request(self.instance)
            && let Some(snapshot) = self.last
        {
            self.offer(&snapshot);
        }
        Drive::Idle
    }
}
