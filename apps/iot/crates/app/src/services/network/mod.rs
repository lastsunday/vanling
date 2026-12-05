//! The Network page: the link's list and setup box, the edit session the user moves through
//! them, and the drawing that reads both.

pub mod controller;
pub mod shape;
mod view;

#[cfg(test)]
mod tests;

use iot_core::light::Rgb;
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Children, Stack, Style};

use crate::shared::intent::{BusinessIntent, InputIntent, LinkIntent};
use crate::shared::model::{Command, DeviceState, Effects, NetworkView};
use crate::shared::page;
use crate::shared::snapshot::PageSnapshot;
use crate::shared::snapshot::{FrameSnapshot, PageContext};

/// The page owns the one edit session the link never writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkPage {
    draft: NetworkView,
}

impl super::Service for NetworkPage {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Link(intent) => {
                let effects = state.network.apply(*intent, &mut state.outage_announced);
                match intent {
                    LinkIntent::Status(status) => self.draft.on_link(*status),
                    LinkIntent::Mac(_) => {}
                    LinkIntent::Scan => self.draft.clamp_top(state.network.len()),
                }
                (None, effects)
            }
            BusinessIntent::Network(intent) => (
                self.draft
                    .apply(*intent, &state.network, state.has_screen()),
                Effects::NONE,
            ),
            _ => (None, Effects::NONE),
        }
    }
}

impl super::LocalPage for NetworkPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        controller::bind(op, state, self.draft)
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.network = self.draft;
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let link = snapshot.link;
        let draft = snapshot.pages.network;
        let aps = snapshot.aps;
        let mac = snapshot.mac;
        let lang = snapshot.lang;
        let bottom = if draft.keyboard {
            CONTENT_BOTTOM
        } else {
            shape::TOOLBAR_TOP
        };
        let shown_ap = if draft.keyboard {
            draft.selected
        } else {
            link.ap.or(draft.selected)
        };
        let list_len = aps.filter(|list| !list.is_empty()).map(|list| list.len());

        Stack::new(
            Style::new().size(PANEL_COLUMNS as i16, CONTENT_BOTTOM as i16),
            (
                page::band(0, shape::LIST_TOP as i16, move |canvas, _, _| {
                    view::header::draw(canvas, lang, draft, link, shown_ap, mac, list_len);
                }),
                shape::Band::Content.showing(draft, link).then(|| {
                    page::band(
                        shape::LIST_TOP as i16,
                        (bottom - shape::LIST_TOP) as i16,
                        move |canvas, _, _| view::content::draw(canvas, lang, draft, link, aps),
                    )
                }),
                shape::Band::Controls.showing(draft, link).then(|| {
                    page::band(
                        shape::TOOLBAR_TOP as i16,
                        shape::TOOLBAR_H as i16,
                        move |canvas, _, _| view::draw_strip(canvas, lang, draft, link),
                    )
                }),
                shape::Band::Overlay.showing(draft, link).then(|| {
                    page::band(0, CONTENT_BOTTOM as i16, move |canvas, _, _| {
                        view::overlay::draw(canvas, lang, draft, link, shown_ap, mac);
                    })
                }),
            ),
        )
    }

    fn on_leave(&mut self) {
        self.draft.collapse();
    }

    fn descriptor() -> super::PageDescriptor {
        super::PageDescriptor::new(Self::view)
            .with_ground(Some(Rgb(0, 0, 0)))
            .with_repaints(super::Repaint::When(network_moved))
    }
}

fn network_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.lang != next.lang
        || prev.link != next.link
        || prev.aps != next.aps
        || prev.pages != next.pages
        || prev.mac != next.mac
}
