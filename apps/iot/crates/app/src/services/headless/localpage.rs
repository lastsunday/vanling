//! The headless service's page face: the same button bindings, declared as the one page a
//! panel-less board can show.

use iot_core::ui::Children;

use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::snapshot::PageContext;

use super::super::{LocalPage, PageDescriptor};
use super::HeadlessService;

impl LocalPage for HeadlessService {
    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        self.buttons(op, state)
    }

    fn root(_: &PageContext<'_>) -> impl Children {}

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view)
    }
}
