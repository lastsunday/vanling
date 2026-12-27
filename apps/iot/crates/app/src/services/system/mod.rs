// The System service and its shared page declaration.
#[cfg(feature = "projection")]
pub use iot_ui_core::shared::pages::system::localpage::SystemPage;
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The device's own board-level actions: turning an intent into the command the system
// boundary executes against the control surface.

use crate::shared::intent::{BusinessIntent, SystemIntent};
use crate::shared::model::{Command, DeviceState, Effects, SystemCommand};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemService;

impl Service for SystemService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::System(SystemIntent::Reboot) => {
                (Some(Command::System(SystemCommand::Reboot)), Effects::NONE)
            }
            BusinessIntent::System(SystemIntent::SetTime(time)) => (
                None,
                Effects {
                    wall_time: Some(*time),
                    ..Effects::NONE
                },
            ),
            _ => (None, Effects::NONE),
        }
    }
}

#[cfg(feature = "projection")]
pub mod localpage {
    pub use iot_ui_core::shared::pages::system::localpage::*;
}
