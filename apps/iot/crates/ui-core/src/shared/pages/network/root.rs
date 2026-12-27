//! The Network page's shared picture built from the snapshot.

pub use crate::shared::i18n::Lang;
pub use crate::shared::model::NetworkView;
pub use crate::shared::page;
pub use crate::shared::pages::network::{shape, view};
pub use crate::shared::snapshot::{FrameSnapshot, PageContext};
pub use crate::ui::{Canvas, Children, NodeId, Stack, Style, Ui, Widget};

pub fn root(ctx: &PageContext<'_>) -> impl Children {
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

pub struct NetworkRoot {
    pub lang: crate::shared::i18n::Lang,
    pub draft: crate::shared::model::NetworkView,
    pub link: crate::drivers::network::LinkStatus,
    pub aps: Option<crate::drivers::network::ApList>,
    pub mac: Option<[u8; 6]>,
    pub shown_ap: Option<crate::drivers::network::AccessPoint>,
    pub list_len: Option<usize>,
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

pub fn network_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.lang != next.lang
        || prev.link != next.link
        || prev.aps != next.aps
        || prev.pages != next.pages
        || prev.mac != next.mac
}
