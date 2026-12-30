// The System service and its shared page declaration.
#[cfg(feature = "page-model")]
pub use iot_ui_core::shared::pages::system::localpage::SystemPage;
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The device's own board-level actions: turning an intent into the command the system
// boundary executes against the control surface.

use crate::shared::intent::{BusinessIntent, SystemIntent};
use crate::shared::model::{
    ClockWrite, Command, DeviceState, Effects, NetworkCommand, SystemCommand, TimeOfDay,
};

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
            BusinessIntent::System(SystemIntent::SetTime(time)) => {
                // A valid RTC is authoritative; SNTP is only the fallback without one.
                if _state.sensors.clock().is_some() || _state.clock_write == ClockWrite::Saving {
                    (None, Effects::NONE)
                } else {
                    (
                        None,
                        Effects {
                            wall_time: Some(*time),
                            ..Effects::NONE
                        },
                    )
                }
            }
            BusinessIntent::System(SystemIntent::Sensors(snapshot)) => {
                _state.sensors = *snapshot;
                let wall_time = snapshot.clock().map(|utc| TimeOfDay {
                    hour: utc.hour,
                    minute: utc.minute,
                    second: utc.second,
                });
                (
                    None,
                    Effects {
                        wall_time,
                        ..Effects::NONE
                    },
                )
            }
            BusinessIntent::System(SystemIntent::SetClock(time)) if time.valid() => {
                _state.clock_write = ClockWrite::Saving;
                (
                    Some(Command::System(SystemCommand::SetClock(*time))),
                    Effects::NONE,
                )
            }
            BusinessIntent::System(SystemIntent::ClockWrite(result)) => {
                _state.clock_write = *result;
                (None, Effects::NONE)
            }
            BusinessIntent::System(SystemIntent::SetTimezone(offset)) => {
                _state.timezone = *offset;
                (
                    Some(Command::Network(NetworkCommand::SetTimezone(*offset))),
                    Effects::NONE,
                )
            }
            _ => (None, Effects::NONE),
        }
    }
}

#[cfg(feature = "page-model")]
pub mod localpage {
    pub use iot_ui_core::shared::pages::system::localpage::*;
}
