//! The Network service: the link's list and setup box, plus the edit session the user moves
//! through them. The link report is always handled; the draft needs a page.

#[cfg(feature = "projection")]
pub use iot_ui_core::shared::pages::network::{controller, shape};
#[cfg(feature = "projection")]
mod localpage;
#[cfg(not(feature = "projection"))]
#[path = "localpage_off.rs"]
mod localpage;

use crate::shared::intent::{BusinessIntent, LinkIntent, NetworkIntent};
#[cfg(feature = "projection")]
use crate::shared::model::NetworkView;
use crate::shared::model::{Command, DeviceState, Effects, NetworkCommand};

use super::Service;
use iot_core::drivers::network::JoinRequest;

/// The page owns the one edit session the link never writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkService {
    #[cfg(feature = "projection")]
    draft: NetworkView,
}

impl Service for NetworkService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Link(intent) => {
                let moved =
                    matches!(intent, LinkIntent::Status(status) if *status != state.network.link);
                let effects = state.network.apply(*intent, &mut state.outage_announced);
                if moved {
                    state.release_lamp_control();
                }
                self.page_link(*intent, state);
                (None, effects)
            }
            BusinessIntent::Network(intent) => match intent {
                NetworkIntent::Join(credentials) => (
                    Some(Command::Network(NetworkCommand::Join(JoinRequest::Typed(
                        *credentials,
                    )))),
                    Effects::NONE,
                ),
                NetworkIntent::Forget(ssid) => (
                    Some(Command::Network(NetworkCommand::Forget(*ssid))),
                    Effects::NONE,
                ),
                NetworkIntent::Disconnect => {
                    (Some(Command::Network(NetworkCommand::Leave)), Effects::NONE)
                }
                NetworkIntent::Rescan => (
                    Some(Command::Network(NetworkCommand::ScanNow)),
                    Effects::NONE,
                ),
                _ => self.page_apply(intent, state),
            },
            _ => (None, Effects::NONE),
        }
    }
}

#[cfg(all(test, feature = "localpage"))]
mod tests;
