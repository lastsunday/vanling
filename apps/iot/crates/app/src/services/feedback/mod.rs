//! The feedback-widget page: a standing notice, a toast it raises, placeholder bars, and a busy
//! overlay the finger can take down.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Color, Column, Either, NodeId, Style, Ui, Widget};

use crate::shared::i18n::Msg;
use crate::shared::intent::BusinessIntent;
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W, Caption, Scaffold};
use crate::shared::snapshot::{FeedbackSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::widgets::{Banner, Button, LoadingOverlay, Skeleton, Toast};

use super::{LocalPage, Service};

/// One control on the page. The discriminant is the tag the declaration draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Banner = 1,
    Toast,
    Skeleton,
    Overlay,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Banner, Self::Toast, Self::Skeleton, Self::Overlay];

    fn tag(self) -> u16 {
        self as u16
    }
}

/// The feedback page without its scroll host: the values it draws and returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackBody {
    view: FeedbackSnapshot,
}

impl Default for FeedbackBody {
    fn default() -> Self {
        Self {
            view: FeedbackSnapshot {
                skeleton: true,
                ..FeedbackSnapshot::default()
            },
        }
    }
}

pub type FeedbackPage = crate::services::ScrollPage<FeedbackBody, 1>;

impl FeedbackBody {
    fn tap(&mut self, action: Action) {
        match action {
            Action::Banner => {
                self.view.banner = !self.view.banner;
                self.view.toast = true;
            }
            Action::Toast => self.view.toast = !self.view.toast,
            Action::Skeleton => self.view.skeleton = !self.view.skeleton,
            Action::Overlay => self.view.overlay = !self.view.overlay,
        }
    }
}

impl Service for FeedbackBody {}

impl LocalPage for FeedbackBody {
    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = Action::from_tag(tag) {
            self.tap(action);
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.feedback = self.view;
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.feedback;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let theme = page::theme(snapshot);
        let fg = theme.foreground;
        let muted = theme.muted;
        Scaffold::new(
            t(Msg::FeedbackTitle),
            snapshot.pages.scroll.first(),
            (
                Caption::new(t(Msg::CapBanner)),
                Banner::new(
                    t(if w.banner { Msg::Saved } else { Msg::Failed }),
                    t(Msg::Ok),
                )
                .tag(Action::Banner.tag()),
                Caption::new(t(Msg::CapToast)),
                Either::new(
                    w.toast,
                    Toast::new(t(Msg::Saved))
                        .width(CONTENT_W)
                        .height(page::TOUCH)
                        .tag(Action::Toast.tag()),
                    Button::new(t(Msg::Toast))
                        .width(CONTENT_W)
                        .tag(Action::Toast.tag()),
                ),
                Caption::new(t(Msg::CapSkeleton)),
                Column::new(
                    Style::new().height(page::TOUCH * 2).gap(2),
                    Either::new(
                        w.skeleton,
                        Skeleton::new(CONTENT_W),
                        (
                            Tinted::new(t(Msg::Saved), Style::new().nowrap(), fg),
                            Tinted::new(t(Msg::Detail), Style::new().nowrap(), muted),
                            Tinted::new(t(Msg::Ended), Style::new().nowrap(), muted),
                        ),
                    ),
                ),
                Button::new(t(Msg::Loading))
                    .width(CONTENT_W)
                    .tag(Action::Skeleton.tag()),
                Caption::new(t(Msg::CapOverlay)),
                Either::new(
                    w.overlay,
                    LoadingOverlay::new(t(Msg::Busy))
                        .on(true)
                        .size(CONTENT_W, page::TOUCH)
                        .tag(Action::Overlay.tag()),
                    Button::new(t(Msg::Busy))
                        .width(CONTENT_W)
                        .tag(Action::Overlay.tag()),
                ),
            ),
        )
    }
}

/// Text whose colour is interned where it is built, so the tree itself stays `Ui`-free.
struct Tinted<'a> {
    run: &'a [u8],
    style: Style,
    color: Color,
}

impl<'a> Tinted<'a> {
    const fn new(run: &'a [u8], style: Style, color: Color) -> Self {
        Self { run, style, color }
    }
}

impl Widget for Tinted<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let color = ui.color(self.color);
        ui.text(self.run, self.style.color(color))
    }
}
