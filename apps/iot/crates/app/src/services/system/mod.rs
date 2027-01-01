// The System service and its shared page declaration.
#[cfg(feature = "page-model")]
pub use iot_ui_core::shared::pages::system::localpage::SystemPage;
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The device's own board-level actions: turning an intent into the command the system
// boundary executes against the control surface.

use crate::shared::intent::{BusinessIntent, SystemIntent};
use crate::shared::model::{
    ClockWrite, Command, DeviceState, Effects, NetworkCommand, SntpSync, SystemCommand, TimeOfDay,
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
            BusinessIntent::System(SystemIntent::SetSntpServer(server)) => {
                _state.sntp_server = *server;
                (
                    Some(Command::Network(NetworkCommand::SetSntpServer(*server))),
                    Effects::NONE,
                )
            }
            BusinessIntent::System(SystemIntent::SetPcfConfig(config)) => {
                _state.pcf_config = *config;
                (
                    Some(Command::Network(NetworkCommand::SetPcfConfig(*config))),
                    Effects::NONE,
                )
            }
            BusinessIntent::System(SystemIntent::SetLogConfig(config)) => {
                let config = config.clamped();
                _state.log_config = config;
                (
                    Some(Command::Network(NetworkCommand::SetLogConfig(config))),
                    Effects::NONE,
                )
            }
            BusinessIntent::System(SystemIntent::SyncSntp) => {
                _state.sntp_sync = SntpSync::Syncing;
                (
                    Some(Command::Network(NetworkCommand::SyncSntp)),
                    Effects::NONE,
                )
            }
            BusinessIntent::System(SystemIntent::SntpSynced(time)) => {
                if !time.valid() {
                    _state.sntp_sync = SntpSync::Failed;
                    return (None, Effects::NONE);
                }
                _state.sntp_sync = SntpSync::Succeeded;
                if _state.sensors.clock_present() {
                    _state.clock_write = ClockWrite::Saving;
                    (
                        Some(Command::System(SystemCommand::SetClock(*time))),
                        Effects::NONE,
                    )
                } else {
                    (
                        None,
                        Effects {
                            wall_time: Some(TimeOfDay {
                                hour: time.hour,
                                minute: time.minute,
                                second: time.second,
                            }),
                            ..Effects::NONE
                        },
                    )
                }
            }
            BusinessIntent::System(SystemIntent::SntpFailed) => {
                _state.sntp_sync = SntpSync::Failed;
                (None, Effects::NONE)
            }
            _ => (None, Effects::NONE),
        }
    }
}

#[cfg(feature = "page-model")]
pub mod localpage {
    pub use iot_ui_core::shared::pages::system::localpage::*;
}
