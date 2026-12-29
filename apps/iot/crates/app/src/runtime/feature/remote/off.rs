//! No-remote product build: the shared handle keeps the same API and does nothing.

use alloc::vec::Vec;

use iot_core::drivers::capture::CapturedFrame;
use iot_core::drivers::input::ButtonInfo;
use iot_core::remote::ScenePixels;
use iot_core::ui::Topology;

use crate::shared::snapshot::{FrameOverrides, FrameSnapshot};

/// Stub handle for builds without the remote-screen feature.
pub struct RemoteHub;

impl RemoteHub {
    pub const fn new() -> Self {
        Self
    }

    pub fn sync_topology(&self, _topology: Topology) {}

    pub fn set_buttons(&self, _buttons: Vec<ButtonInfo>) {}

    pub fn offer_frame(&self, _frame: CapturedFrame<'_>) {}

    pub fn has_demand(&self, _screen_id: u8) -> bool {
        false
    }

    pub fn has_scene_demand(&self) -> bool {
        false
    }

    pub fn take_snapshot_request(&self, _screen_id: u8) -> bool {
        false
    }

    pub fn take_remote_idle(&self) -> bool {
        false
    }

    pub fn offer_snapshot_with_pixels(
        &self,
        _screen_id: u8,
        _snapshot: &FrameSnapshot,
        _pixels: Option<ScenePixels<'_>>,
        _overrides: FrameOverrides,
    ) {
    }
}

impl Default for RemoteHub {
    fn default() -> Self {
        Self::new()
    }
}
