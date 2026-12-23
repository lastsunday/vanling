//! The device's own board-level actions: turning an intent into the command the system
//! boundary executes against the control surface.

#[cfg(feature = "localpage")]
mod localpage;
#[cfg(not(feature = "localpage"))]
#[path = "localpage_off.rs"]
mod localpage;

#[cfg(test)]
mod tests;

#[cfg(feature = "localpage")]
pub use self::localpage::SystemPage;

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
