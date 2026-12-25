//! The Network page's bands, and the colours each one is drawn with.

pub(super) mod content;
pub(super) mod header;
pub(super) mod overlay;
pub(crate) mod text;

use crate::services::network::controller as page_controls;
use crate::services::network::shape;
use crate::services::network::view::text::control_label;
use crate::shared::i18n::Lang;
use crate::shared::model::NetworkView;
use crate::shared::ui::draw;
use iot_core::drivers::network::LinkStatus;
use iot_core::ui::Canvas;

pub(super) fn draw_strip(
    canvas: &mut Canvas<'_>,
    lang: Lang,
    draft: NetworkView,
    link: LinkStatus,
) {
    let panel = shape::Shape::from_canvas(canvas);
    let strip = page_controls::strip(draft, link);
    if strip.is_split() {
        draw::cell(
            canvas,
            panel.toolbar_cell(shape::ToolbarCell::Left),
            control_label(strip.kind(shape::ToolbarCell::Left), lang),
        );
        draw::cell(
            canvas,
            panel.toolbar_cell(shape::ToolbarCell::Right),
            control_label(strip.kind(shape::ToolbarCell::Right), lang),
        );
    } else {
        draw::cell(
            canvas,
            panel.toolbar_box(),
            control_label(strip.kind(shape::ToolbarCell::Right), lang),
        );
    }
}
