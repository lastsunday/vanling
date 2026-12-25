//! The Audio service: capture control, and the meter the page draws from its envelope.

#[cfg(feature = "localpage")]
mod localpage;
#[cfg(feature = "localpage")]
pub use self::localpage::{AudioBody, AudioPage};
#[cfg(feature = "localpage")]
mod sweep;

#[cfg(all(test, feature = "localpage"))]
mod tests;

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
