//! The page suites' shared harness: one layout, one tap, and the declaration budget.

use crate::shared::i18n::Lang;
use crate::shared::intent::GestureIntent;
use crate::shared::model::DeviceState;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::surface::{finish, headless};
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Layout, PX};

use super::{LocalPage, layout_of};

pub fn layout<P: LocalPage>(page: &P, id: PageId) -> Layout {
    layout_of(page, id)
}

pub fn tap<P: LocalPage>(page: &mut P, id: PageId, tag: u16) {
    tap_value(page, id, tag, 0);
}

pub fn tap_value<P: LocalPage>(page: &mut P, id: PageId, tag: u16, value: u16) {
    tap_in(page, id, tag, value, &DeviceState::default());
}

pub fn tap_in<P: LocalPage>(page: &mut P, id: PageId, tag: u16, value: u16, state: &DeviceState) {
    let rect = layout(page, id).rect(tag).unwrap_or_default();
    page.handle_event(
        GestureIntent::Tap {
            id: 0,
            tag,
            value,
            rect,
        },
        state,
    );
}

/// Every language must fit the panel: node count, text bytes, and every box inside it.
pub fn assert_single_declaration<P: LocalPage>(id: PageId) {
    for lang in Lang::ALL {
        let mut ui = headless();
        P::view(
            &FrameSnapshot {
                page: id,
                lang: *lang,
                ..FrameSnapshot::default()
            },
            &mut ui,
        );
        assert!(
            ui.node_count() <= iot_core::ui::MAX_NODES,
            "{lang:?}: {} nodes",
            ui.node_count()
        );
        assert!(
            ui.text_bytes() <= 2048,
            "{lang:?}: {} bytes",
            ui.text_bytes()
        );
        finish(&mut ui);
        for rect in ui.rects() {
            assert!(
                rect.x >= 0
                    && rect.y >= 0
                    && rect.x + rect.w <= PANEL_COLUMNS as i32 * PX
                    && rect.y + rect.h <= CONTENT_BOTTOM as i32 * PX,
                "{lang:?}: {rect:?} leaves the panel"
            );
        }
    }
}
