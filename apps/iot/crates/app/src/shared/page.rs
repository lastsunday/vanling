//! The page skeleton: the one scroll region and the frame-aware gallery shell.

use iot_core::ui::{Children, NodeId, ScrollId, Style, Ui, Widget};

use crate::shared::snapshot::{FrameSnapshot, ScrollAreaViewData};
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::scroll::{BAR, MIN_THUMB, thumb};
use crate::shared::ui::widgets::keyboard;

pub use crate::shared::ui::layout::page::*;
pub use crate::shared::ui::widgets::OVERLAY;

/// The one scroll region a page declares; the framework measures it by this name.
pub const AREA: ScrollId = ScrollId::new(1);

pub struct Scroller<C> {
    view: ScrollAreaViewData,
    children: C,
}

impl<C> Scroller<C> {
    pub const fn new(view: ScrollAreaViewData, children: C) -> Self {
        Self { view, children }
    }
}

impl<C: Children> Widget for Scroller<C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        scroller(ui, self.view, |ui| self.children.build(ui))
    }
}

pub struct Scaffold<'a, C> {
    name: &'a [u8],
    view: ScrollAreaViewData,
    children: C,
}

impl<'a, C> Scaffold<'a, C> {
    pub const fn new(name: &'a [u8], view: ScrollAreaViewData, children: C) -> Self {
        Self {
            name,
            view,
            children,
        }
    }
}

impl<C: Children> Widget for Scaffold<'_, C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.add(Body((
            Title(self.name),
            Scroller::new(self.view, self.children),
        )))
    }
}

/// A scrolling body beside its thumb: the box grows into the rows the page left it.
pub fn scroller(
    ui: &mut Ui<'_, '_>,
    view: ScrollAreaViewData,
    body: impl FnOnce(&mut Ui<'_, '_>),
) -> NodeId {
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
    })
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
