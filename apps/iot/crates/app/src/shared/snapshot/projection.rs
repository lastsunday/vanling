//! Versioned per-screen projection and field redaction hooks.
//!
//! Existing full-frame and full-state outputs stay byte-for-byte compatible; a remote screen
//! asks for a projection carrying the generations it was built against and an optional mask.

use iot_core::ui::Presentation;

use super::{FrameSnapshot, WebState};
use crate::shared::model::{CertificateState, Clipboard};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RedactionMask(u32);

impl RedactionMask {
    pub const NONE: Self = Self(0);
    pub const SSID: u32 = 1 << 0;
    pub const MAC: u32 = 1 << 1;
    pub const ADDRESS: u32 = 1 << 2;
    pub const CERT: u32 = 1 << 3;
    pub const CLIPBOARD: u32 = 1 << 4;
    pub const INPUT_POINTS: u32 = 1 << 5;
    /// Everything that identifies the device or its user on a shared view.
    pub const IDENTITY: Self = Self(Self::SSID | Self::MAC | Self::ADDRESS | Self::CERT);

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn contains(self, bit: u32) -> bool {
        self.0 & bit != 0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// A caller-provided redaction hook; the built-in mask is one implementation.
pub trait RedactionHook {
    fn frame(&self, snapshot: &mut FrameSnapshot);
    fn web(&self, state: &mut WebState);
}

impl RedactionHook for RedactionMask {
    fn frame(&self, snapshot: &mut FrameSnapshot) {
        if self.contains(Self::CLIPBOARD) {
            snapshot.clipboard = Clipboard::default();
        }
        if self.contains(Self::CERT) {
            snapshot.certificate = CertificateState::default();
        }
        if self.contains(Self::INPUT_POINTS) {
            snapshot.touch = crate::shared::snapshot::TouchSnapshot::default();
            snapshot.status.input = None;
        }
    }

    fn web(&self, state: &mut WebState) {
        if self.contains(Self::SSID) {
            state.ssid = [0; 32];
            state.ssid_len = 0;
        }
        if self.contains(Self::MAC) {
            state.mac = None;
        }
        if self.contains(Self::ADDRESS) {
            state.address = None;
        }
        if self.contains(Self::CERT) {
            state.cert = None;
        }
    }
}

/// The identity and generations of one screen's projection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenProjection {
    pub screen_id: u8,
    pub topology_gen: u32,
    pub viewport_gen: u32,
    pub layout_gen: u32,
    pub state_epoch: u32,
    pub redaction: RedactionMask,
}

impl ScreenProjection {
    pub fn of(presentation: Presentation, redaction: RedactionMask) -> Self {
        Self {
            screen_id: presentation.screen_id,
            topology_gen: presentation.topology_gen,
            viewport_gen: presentation.viewport_gen,
            layout_gen: presentation.layout_gen,
            state_epoch: presentation.state_epoch,
            redaction,
        }
    }

    pub fn accepts(&self, presentation: Presentation) -> bool {
        self.screen_id == presentation.screen_id
            && self.topology_gen == presentation.topology_gen
            && self.viewport_gen == presentation.viewport_gen
            && self.layout_gen == presentation.layout_gen
            && self.state_epoch == presentation.state_epoch
    }

    /// Projects a frame snapshot while keeping the existing `FrameSnapshot` type intact.
    pub fn project_frame(
        &self,
        snapshot: &FrameSnapshot,
        hook: &dyn RedactionHook,
    ) -> ProjectedFrame {
        let mut snapshot = *snapshot;
        hook.frame(&mut snapshot);
        ProjectedFrame {
            projection: *self,
            snapshot,
        }
    }

    /// Projects the browser state document; legacy `/ws` does not call this path.
    pub fn project_web(&self, state: &WebState, hook: &dyn RedactionHook) -> ProjectedWeb {
        let mut state = *state;
        hook.web(&mut state);
        ProjectedWeb {
            projection: *self,
            state,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectedFrame {
    pub projection: ScreenProjection,
    pub snapshot: FrameSnapshot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectedWeb {
    pub projection: ScreenProjection,
    pub state: WebState,
}

/// A no-op hook for callers that only need the versioned wrapper.
pub const NO_REDACTION: RedactionMask = RedactionMask::NONE;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::model::DeviceState;
    use iot_core::ui::Topology;

    #[test]
    fn projection_tracks_presentation_generations() {
        let topology = Topology::new();
        let presentation = topology.presentation(0).expect("physical");
        let projection = ScreenProjection::of(presentation, RedactionMask::NONE);
        assert!(projection.accepts(presentation));
        let mut changed = presentation;
        changed.layout_gen += 1;
        assert!(!projection.accepts(changed));
        assert_eq!(projection.screen_id, 0);
        assert_eq!(projection.state_epoch, 1);
    }

    #[test]
    fn redaction_hook_clears_sensitive_fields_on_the_projection_only() {
        let state = DeviceState::default();
        let web = WebState::snapshot(&state);
        let topology = Topology::new();
        let projection = ScreenProjection::of(
            topology.presentation(0).expect("physical"),
            RedactionMask::from_bits(RedactionMask::SSID | RedactionMask::MAC),
        );
        let projected = projection.project_web(&web, &projection.redaction);
        assert_eq!(projected.state.ssid_len, 0);
        assert!(projected.state.mac.is_none());
        let raw = projection.project_web(&web, &NO_REDACTION);
        assert_eq!(raw.state.mac, web.mac);
    }

    #[test]
    fn frame_redaction_clears_clipboard_without_touching_the_source() {
        let topology = Topology::new();
        let projection = ScreenProjection::of(
            topology.presentation(0).expect("physical"),
            RedactionMask::from_bits(RedactionMask::CLIPBOARD),
        );
        let mut snapshot = FrameSnapshot::default();
        snapshot.clipboard.set(b"sensitive");
        let projected = projection.project_frame(&snapshot, &projection.redaction);
        assert!(projected.snapshot.clipboard.is_empty());
        assert_eq!(snapshot.clipboard.as_bytes(), b"sensitive");
    }
}
