//! The Network service: the link's list and setup box, plus the edit session the user moves
//! through them. The link report is always handled; the draft needs a page.

#[cfg(feature = "localpage")]
pub mod controller;
#[cfg(feature = "localpage")]
mod localpage;
#[cfg(not(feature = "localpage"))]
#[path = "localpage_off.rs"]
mod localpage;
#[cfg(feature = "localpage")]
pub mod shape;
#[cfg(feature = "localpage")]
pub(crate) mod view;

use crate::shared::intent::{BusinessIntent, LinkIntent};
#[cfg(feature = "localpage")]
use crate::shared::model::NetworkView;
use crate::shared::model::{Command, DeviceState, Effects};

use super::Service;

/// The page owns the one edit session the link never writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkService {
    #[cfg(feature = "localpage")]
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
            BusinessIntent::Network(intent) => self.page_apply(intent, state),
            _ => (None, Effects::NONE),
        }
    }
}

#[cfg(all(test, feature = "localpage"))]
mod tests;
