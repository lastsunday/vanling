//! The page-less product: the button and the lamp are the interface, so the page table is empty.

use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::route::PageId;
use crate::shared::snapshot::PageSnapshot;

use super::Services;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Pages;

impl Pages {
    pub(super) fn apply_lighting(
        &mut self,
        _intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        (None, Effects::NONE)
    }
}

impl Services {
    pub fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        self.headless.buttons(op, state)
    }

    pub fn snapshot(&self, _page: PageId) -> PageSnapshot {
        PageSnapshot
    }

    pub fn enter(&mut self, _page: PageId) {}

    pub fn leave(&mut self, _page: PageId) {}

    pub fn tick(&mut self, _page: PageId, _step_ms: u16) {}

    pub fn remeasure(&mut self, _page: PageId, _layout: &iot_core::ui::Layout) {}
}
