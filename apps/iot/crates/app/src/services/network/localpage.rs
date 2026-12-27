//! The Network page: the link's list and setup box, the edit session the user moves through
//! them, and the drawing that reads both.

use iot_core::light::Rgb;

use crate::shared::intent::{BusinessIntent, InputIntent, LinkIntent, NetworkIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::snapshot::PageSnapshot;
use crate::shared::snapshot::{FrameSnapshot, PageContext};
use iot_core::ui::{Children, Layout};

use super::super::{LocalPage, PageDescriptor, Repaint};
use super::NetworkService;
use iot_ui_core::shared::pages::network::{controller, root, shape};

impl NetworkService {
    pub(super) fn page_link(&mut self, intent: LinkIntent, state: &DeviceState) {
        match intent {
            LinkIntent::Status(status) => self.draft.on_link(status),
            LinkIntent::Mac(_) => {}
            LinkIntent::Scan => self
                .draft
                .note_scan(state.network.link.phase, state.network.len()),
            LinkIntent::Traffic { .. } => {}
        }
    }

    pub(super) fn page_apply(
        &mut self,
        intent: &NetworkIntent,
        state: &DeviceState,
    ) -> (Option<Command>, Effects) {
        (
            self.draft
                .apply(*intent, &state.network, state.has_screen()),
            Effects::NONE,
        )
    }
}

impl LocalPage for NetworkService {
    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        controller::bind(op, state, self.draft, shape::Shape::from_layout(layout))
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.network = self.draft;
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        root::root(ctx)
    }

    fn on_leave(&mut self) {
        self.draft.collapse();
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view)
            .with_ground(Some(Rgb(0, 0, 0)))
            .with_repaints(Repaint::When(network_moved))
    }
}

fn network_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.lang != next.lang
        || prev.link != next.link
        || prev.aps != next.aps
        || prev.pages != next.pages
        || prev.mac != next.mac
}
