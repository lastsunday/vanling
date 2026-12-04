//! The page skeleton: the one scroll region and the frame-aware gallery shell.

use iot_core::ui::{ScrollId, Style, Ui};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::snapshot::{FrameSnapshot, ScrollAreaViewData};
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::scroll::{BAR, MIN_THUMB, thumb};
use crate::shared::ui::widgets::keyboard;

pub use crate::shared::ui::layout::page::*;
pub use crate::shared::ui::widgets::OVERLAY;

/// The one scroll region a page declares; the framework measures it by this name.
pub const AREA: ScrollId = ScrollId::new(1);

/// A scrolling body beside its thumb: the box grows into the rows the page left it.
pub fn scroller(ui: &mut Ui<'_, '_>, view: ScrollAreaViewData, body: impl FnOnce(&mut Ui<'_, '_>)) {
    ui.row(Style::new().grow(1).basis(0).stretch().gap(BAR), |ui| {
        ui.scroll(
            Style::new()
                .grow(1)
                .basis(0)
                .gap(2)
                .stretch()
                .scroll_area(AREA)
                .scroll_offset(view.offset),
            body,
        );
        ui.stack(Style::new().width(BAR), |ui| {
            if view.bar
                && let Some((top, height)) = thumb(view.rect.h, view.offset, view.max, MIN_THUMB)
            {
                ui.node(
                    Style::new()
                        .absolute()
                        .top(top)
                        .width(BAR)
                        .height(height)
                        .bordered(),
                );
            }
        });
    });
}

/// The field being typed into and the keyboard under it; `true` when the keyboard is up, so a
/// page can leave the rest of its body out.
pub fn typing<'s>(
    ui: &mut Ui<'_, 's>,
    focus: bool,
    field: impl FnOnce(&mut Ui<'_, '_>),
    text: keyboard::Text<{ keyboard::FIELD_BYTES }>,
) -> bool {
    if !focus {
        return false;
    }
    field(ui);
    ui.add(keyboard::Keyboard::new(text).width(CONTENT_W).z(10));
    true
}

/// The frame's palette, looked up once per declaration.
pub fn theme(snapshot: &FrameSnapshot) -> Theme {
    *Theme::of(snapshot.theme)
}

/// The gallery page's furniture: a title, then the one scroll region, inside the margin.
/// Returns the language so a page can draw its overlays after the body.
pub fn scaffold(
    snapshot: &FrameSnapshot,
    ui: &mut Ui<'_, '_>,
    name: Msg,
    run: impl FnOnce(&mut Ui<'_, '_>, Lang, Theme),
) -> Lang {
    let lang = snapshot.lang;
    let theme = theme(snapshot);
    body(ui, |ui| {
        title(ui, name.bytes(lang));
        scroller(ui, snapshot.pages.scroll.first(), |ui| {
            run(ui, lang, theme);
        });
    });
    lang
}
