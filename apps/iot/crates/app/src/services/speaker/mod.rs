// The Speaker service and its shared page declaration.
#[cfg(feature = "projection")]
pub use iot_ui_core::shared::pages::speaker::localpage::{SpeakerBody, SpeakerPage};
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The Speaker service: what a tap plays, the mute latch, and the readout the page reports.

use crate::shared::intent::BusinessIntent;
use crate::shared::model::{Command, DeviceState, Effects};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpeakerService;

impl Service for SpeakerService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        if let BusinessIntent::Playback(action) = intent {
            state.playback.apply(*action, state.backed.playback);
        }
        (None, Effects::NONE)
    }
}

#[cfg(feature = "projection")]
pub mod localpage {
    pub use iot_ui_core::shared::pages::speaker::localpage::*;
}
