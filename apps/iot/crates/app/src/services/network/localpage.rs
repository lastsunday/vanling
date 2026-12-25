//! The Network page: the link's list and setup box, the edit session the user moves through
//! them, and the drawing that reads both.

use iot_core::light::Rgb;

use crate::shared::intent::{BusinessIntent, InputIntent, LinkIntent, NetworkIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::page;
use crate::shared::snapshot::PageSnapshot;
use crate::shared::snapshot::{FrameSnapshot, PageContext};
use iot_core::ui::{Children, Layout, NodeId, Stack, Style, Ui, Widget};

use super::super::{LocalPage, PageDescriptor, Repaint};
use super::{NetworkService, controller, shape, view};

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
        let snapshot = ctx.snapshot;
        let link = snapshot.link;
        let draft = snapshot.pages.network;
        let aps = snapshot.aps;
        let mac = snapshot.mac;
        let lang = snapshot.lang;
        let shown_ap = if draft.keyboard {
            draft.selected
        } else {
            link.ap.or(draft.selected)
        };
        let list_len = aps.filter(|list| !list.is_empty()).map(|list| list.len());
        NetworkRoot {
            lang,
            draft,
            link,
            aps,
            mac,
            shown_ap,
            list_len,
        }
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

struct NetworkRoot {
    lang: crate::shared::i18n::Lang,
    draft: crate::shared::model::NetworkView,
    link: iot_core::drivers::network::LinkStatus,
    aps: Option<iot_core::drivers::network::ApList>,
    mac: Option<[u8; 6]>,
    shown_ap: Option<iot_core::drivers::network::AccessPoint>,
    list_len: Option<usize>,
}

impl Widget for NetworkRoot {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let Self {
            lang,
            draft,
            link,
            aps,
            mac,
            shown_ap,
            list_len,
        } = self;
        let panel = shape::Shape::new(ui.viewport().width, ui.viewport().height);
        let bottom = if draft.keyboard {
            panel.height()
        } else {
            panel.toolbar_top()
        };
        let stack = Stack::new(
            Style::new().size(panel.width() as i16, panel.height() as i16),
            (
                page::band(0, shape::LIST_TOP as i16, move |canvas, _, _| {
                    view::header::draw(canvas, lang, draft, link, shown_ap, mac, list_len);
                }),
                shape::Band::Content.showing(draft, link).then(|| {
                    page::band(
                        shape::LIST_TOP as i16,
                        (bottom.saturating_sub(shape::LIST_TOP)) as i16,
                        move |canvas, _, _| view::content::draw(canvas, lang, draft, link, aps),
                    )
                }),
                shape::Band::Controls.showing(draft, link).then(|| {
                    page::band(
                        panel.toolbar_top() as i16,
                        shape::Shape::toolbar_h() as i16,
                        move |canvas, _, _| view::draw_strip(canvas, lang, draft, link),
                    )
                }),
                shape::Band::Overlay.showing(draft, link).then(|| {
                    page::band(0, panel.height() as i16, move |canvas, _, _| {
                        view::overlay::draw(canvas, lang, draft, link, shown_ap, mac);
                    })
                }),
            ),
        );
        Widget::build(stack, ui)
    }
}

fn network_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.lang != next.lang
        || prev.link != next.link
        || prev.aps != next.aps
        || prev.pages != next.pages
        || prev.mac != next.mac
}
