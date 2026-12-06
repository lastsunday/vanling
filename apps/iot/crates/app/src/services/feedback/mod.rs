//! The feedback-widget page: a standing notice, a toast queue it raises, placeholder bars, and
//! a busy overlay the finger can take down.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Color, Column, Either, NodeId, Style, Ui, Widget};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::BusinessIntent;
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W, Caption, Scaffold};
use crate::shared::snapshot::{FeedbackSnapshot, PageContext, PageSnapshot, ToastSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::interaction::toast::{Notice, ToastHost};
use crate::shared::ui::widgets::{Banner, Button, LoadingOverlay, Skeleton, Toast, ToastTone};

use super::{LocalPage, Service};

/// One control on the page. The discriminant is the tag the declaration draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Banner = 1,
    Toast,
    Skeleton,
    Overlay,
    /// The notice's own button; the box's dismiss tag is [`TOAST_CLOSE`].
    ToastOk,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Banner,
        Self::Toast,
        Self::Skeleton,
        Self::Overlay,
        Self::ToastOk,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

/// A tap on the notice box takes it down; the host owns this tag, so no page action uses it.
const TOAST_CLOSE: u16 = 4000;
const TOAST_MS: u16 = 2400;

/// The feedback page without its scroll host: the values it draws and returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackBody {
    view: FeedbackSnapshot,
    toast: ToastHost,
}

impl Default for FeedbackBody {
    fn default() -> Self {
        Self {
            view: FeedbackSnapshot {
                skeleton: true,
                ..FeedbackSnapshot::default()
            },
            toast: ToastHost::new(TOAST_CLOSE),
        }
    }
}

pub type FeedbackPage = crate::services::ScrollPage<FeedbackBody, 1>;

impl FeedbackBody {
    fn tap(&mut self, action: Action, lang: Lang) {
        match action {
            Action::Banner => {
                self.view.banner = !self.view.banner;
                let (msg, tone) = if self.view.banner {
                    (Msg::Saved, ToastTone::Success)
                } else {
                    (Msg::Failed, ToastTone::Error)
                };
                self.raise(msg, tone, lang);
            }
            Action::Toast => self.raise(Msg::Saved, ToastTone::Info, lang),
            Action::Skeleton => self.view.skeleton = !self.view.skeleton,
            Action::Overlay => self.view.overlay = !self.view.overlay,
            Action::ToastOk => self.toast.dismiss(),
        }
    }

    fn raise(&mut self, msg: Msg, tone: ToastTone, lang: Lang) {
        self.toast.push(
            Notice::new(msg.bytes(lang), tone, TOAST_MS)
                .action(Msg::Ok.bytes(lang), Action::ToastOk.tag()),
        );
    }
}

impl Service for FeedbackBody {}

impl LocalPage for FeedbackBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        &mut self.toast
    }

    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = Action::from_tag(tag) {
            self.tap(action, state.lang);
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.feedback = self.view;
        pages.toast = match self.toast.current() {
            Some(notice) => ToastSnapshot {
                open: true,
                text: notice.text,
                action: notice.action,
                action_tag: notice.action_tag,
                tone: notice.tone,
                tag: TOAST_CLOSE,
            },
            None => ToastSnapshot::default(),
        };
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.feedback;
        let toast = snapshot.pages.toast;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let theme = page::theme(snapshot);
        let fg = theme.foreground;
        let muted = theme.muted;
        (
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
                    Button::new(t(Msg::Toast))
                        .width(CONTENT_W)
                        .tag(Action::Toast.tag()),
                    Caption::new(t(Msg::CapSkeleton)),
                    Column::new(
                        Style::new().height(page::TOUCH).gap(2),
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
            ),
            toast.open.then(|| {
                Toast::new(toast.text)
                    .tone(toast.tone)
                    .action(toast.action, toast.action_tag)
                    .tag(toast.tag)
            }),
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
