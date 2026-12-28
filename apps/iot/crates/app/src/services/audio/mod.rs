// The Audio service and its shared page declaration.
#[cfg(feature = "page-model")]
pub use iot_ui_core::shared::pages::audio::localpage::{AudioBody, AudioPage};
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The Audio service: capture control, and the meter the page draws from its envelope.

use crate::shared::intent::BusinessIntent;
use crate::shared::model::{Command, DeviceState, Effects};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioService;

impl Service for AudioService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        if let BusinessIntent::Audio(intent) = intent {
            state.audio.apply(*intent, state.backed.audio);
        }
        (None, Effects::NONE)
    }
}

#[cfg(feature = "page-model")]
pub mod localpage {
    pub use iot_ui_core::shared::pages::audio::localpage::*;
}
