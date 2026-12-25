//! The page skeleton: the one scroll region and the frame-aware gallery shell.

use iot_core::ui::{Children, Color, NodeId, ScrollId, Style, Ui, Widget};

use crate::shared::snapshot::{FrameSnapshot, ScrollAreaViewData};
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::scroll::{BAR, MIN_THUMB, thumb};
use crate::shared::ui::widgets::paint_state;

pub use crate::shared::ui::layout::page::*;
pub use crate::shared::ui::widgets::{OVERLAY, overlay};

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
        ui.stack(Style::new().width(BAR), |ui| bar(ui, view));
    })
}

/// Draws the thumb beside a scroll box at the view's opacity. The alpha is part of the paint
/// state, so a fade damages only the 2 px bar instead of the page.
pub fn bar(ui: &mut Ui<'_, '_>, view: ScrollAreaViewData) {
    let alpha = view.bar_alpha;
    if alpha == 0 {
        return;
    }
    let Some((top, height)) = thumb(view.rect.h, view.offset, view.max, MIN_THUMB) else {
        return;
    };
    paint_state(
        ui,
        Style::new().absolute().top(top).width(BAR).height(height),
        u32::from(alpha),
        move |canvas, rect, theme| {
            let ink = theme.foreground.rgb888();
            canvas.set_color(Some(Color::rgba(ink.0, ink.1, ink.2, alpha)));
            canvas.fill_rect(rect);
            canvas.set_color(None);
        },
    );
}

/// The frame's palette, looked up once per declaration.
pub fn theme(snapshot: &FrameSnapshot) -> Theme {
    *Theme::of(snapshot.theme)
}
