//! The Recording service: saved-recording actions and the command each valid transition owes.

use crate::shared::intent::BusinessIntent;
use crate::shared::model::{Command, DeviceState, Effects};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordingService;

impl Service for RecordingService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        if let BusinessIntent::Recording(intent) = intent {
            let command = state.recording.apply(*intent, state.backed.recording);
            return (command.map(Command::Recording), Effects::NONE);
        }
        (None, Effects::NONE)
    }
}
