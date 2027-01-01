//! The microphone window the board folded, into state.

use crate::runtime::system::System;
use crate::runtime::workers::CaptureWindow;
use crate::shared::route::PageId;
use crate::state::DeviceManager;
use iot_core::demand::DemandKey;
use iot_core::drivers::media;

/// Stateless: the newest window lives in the handle, not here.
pub(crate) struct CaptureSystem {
    from: &'static CaptureWindow,
}

impl CaptureSystem {
    pub(crate) fn new(from: &'static CaptureWindow) -> Self {
        Self { from }
    }
}

/// Whether the sensor is actually producing frames: a remote video stream asks for it, or
/// the local Camera page preview is collecting; a remote-only browser picture does not.
fn camera_live(manager: &DeviceManager, wanted: u8) -> bool {
    wanted & media::WANT_VIDEO != 0
        || (manager.state_ref().page() == PageId::Camera
            && manager
                .demand()
                .claim(DemandKey::CAMERA)
                .mode
                .is_collecting())
}

impl System for CaptureSystem {
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        if let Some(sample) = self.from.take() {
            manager.apply_capture(sample, now_ms);
        }
        let active = camera_live(manager, media::wanted());
        manager.observe_camera(active);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::intent::{BusinessIntent, NavigationIntent};
    use crate::state::{Backed, Boot};

    fn camera_manager() -> DeviceManager {
        let backed = Backed {
            files: false,
            camera: true,
            ..Backed::NONE
        };
        DeviceManager::boot(Boot {
            backed,
            demand_keys: backed.demand_keys(),
            boot_page: PageId::Input,
            ..Default::default()
        })
    }

    #[test]
    fn camera_live_covers_local_preview_and_remote_video_only() {
        let mut manager = camera_manager();
        assert!(!camera_live(&manager, 0));
        assert!(!camera_live(&manager, media::WANT_REMOTE));
        assert!(camera_live(
            &manager,
            media::WANT_VIDEO | media::WANT_REMOTE
        ));

        manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
            PageId::Camera.code(),
        )));
        assert_eq!(manager.state_ref().page(), PageId::Camera);
        assert!(camera_live(&manager, 0));

        manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
            PageId::Input.code(),
        )));
        assert!(!camera_live(&manager, 0));
    }
}
