//! The page-less Network service: the link report still lands, and no draft exists to edit.

use crate::shared::intent::{LinkIntent, NetworkIntent};
use crate::shared::model::{Command, DeviceState, Effects};

use super::NetworkService;

impl NetworkService {
    pub(super) fn page_link(&mut self, _intent: LinkIntent, _state: &DeviceState) {}

    pub(super) fn page_apply(
        &mut self,
        _intent: &NetworkIntent,
        _state: &DeviceState,
    ) -> (Option<Command>, Effects) {
        (None, Effects::NONE)
    }
}
