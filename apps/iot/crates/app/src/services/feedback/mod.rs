//! The feedback-widget page: a standing notice, a toast it raises, placeholder bars, and a busy
//! overlay the finger can take down.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Style, Ui};

use crate::services::gesture;
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W};
use crate::shared::snapshot::{FeedbackSnapshot, FrameSnapshot, PageSnapshot};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{Banner, Button, LoadingOverlay, Skeleton, Toast};

use super::PageBody;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct FeedbackState {
    banner: bool,
    toast: bool,
    skeleton: bool,
    overlay: bool,
}

/// The feedback page without its scroll host: the page's own values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedbackBody {
    values: FeedbackState,
}

impl Default for FeedbackBody {
    fn default() -> Self {
        Self {
            values: FeedbackState {
                skeleton: true,
                ..FeedbackState::default()
            },
        }
    }
}

pub type FeedbackPage = crate::services::ScrollPage<FeedbackBody, 1>;

impl FeedbackBody {
    fn snapshot(&self) -> FeedbackSnapshot {
        let state = self.values;
        FeedbackSnapshot {
            banner: state.banner,
            toast: state.toast,
            skeleton: state.skeleton,
            overlay: state.overlay,
        }
    }

    fn tap(&mut self, action: Action) {
        match action {
            Action::Banner => {
                self.values.banner = !self.values.banner;
                self.values.toast = true;
            }
            Action::Toast => self.values.toast = !self.values.toast,
            Action::Skeleton => self.values.skeleton = !self.values.skeleton,
            Action::Overlay => self.values.overlay = !self.values.overlay,
        }
    }

    fn handle(&mut self, intent: GestureIntent) {
        if let GestureIntent::Tap { tag, .. } = intent
            && let Some(action) = Action::from_tag(tag)
        {
            self.tap(action);
        }
    }
}

impl GestureSource for FeedbackBody {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { .. }) = op.event else {
            return None;
        };
        let tag = target.tag()?;
        Action::from_tag(tag)?;
        Some(GestureIntent::Tap { tag, value: 0 })
    }
}

impl PageBody for FeedbackBody {
    fn claim(&self, input: &InputIntent, target: &Target) -> Option<GestureIntent> {
        gesture::sample(self, input, target)
    }

    fn handle(&mut self, intent: GestureIntent, _state: &DeviceState) -> Option<BusinessIntent> {
        Self::handle(self, intent);
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.feedback = self.snapshot();
    }

    fn remeasure(&mut self, _layout: &Layout) {}

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.feedback;
    let theme = *Theme::of(snapshot.theme);
    page::body(ui, |ui| {
        let fg = ui.color(theme.foreground);
        let muted = ui.color(theme.muted);
        page::title(ui, Msg::FeedbackTitle.bytes(lang));
        page::scroller(ui, snapshot.pages.scroll.first(), |ui| {
            page::caption(ui, Msg::CapBanner.bytes(lang), &theme);
            ui.add(
                Banner::new(
                    word(lang, if w.banner { Msg::Saved } else { Msg::Failed }),
                    Msg::Ok.bytes(lang),
                )
                .tag(Action::Banner.tag()),
            );
            page::caption(ui, Msg::CapToast.bytes(lang), &theme);
            if w.toast {
                ui.add(
                    Toast::new(Msg::Saved.bytes(lang))
                        .width(CONTENT_W)
                        .height(page::TOUCH)
                        .tag(Action::Toast.tag()),
                );
            } else {
                ui.add(
                    Button::new(Msg::Toast.bytes(lang))
                        .width(CONTENT_W)
                        .tag(Action::Toast.tag()),
                );
            }
            page::caption(ui, Msg::CapSkeleton.bytes(lang), &theme);
            ui.column(Style::new().height(page::TOUCH * 2).gap(2), |ui| {
                if w.skeleton {
                    ui.add(Skeleton::new(CONTENT_W));
                } else {
                    ui.text(Msg::Saved.bytes(lang), Style::new().nowrap().color(fg));
                    ui.text(Msg::Detail.bytes(lang), Style::new().nowrap().color(muted));
                    ui.text(Msg::Ended.bytes(lang), Style::new().nowrap().color(muted));
                }
            });
            ui.add(
                Button::new(Msg::Loading.bytes(lang))
                    .width(CONTENT_W)
                    .tag(Action::Skeleton.tag()),
            );

            page::caption(ui, Msg::CapOverlay.bytes(lang), &theme);
            if w.overlay {
                ui.add(
                    LoadingOverlay::new(Msg::Busy.bytes(lang))
                        .on(true)
                        .size(CONTENT_W, page::TOUCH)
                        .tag(Action::Overlay.tag()),
                );
            } else {
                ui.add(
                    Button::new(Msg::Busy.bytes(lang))
                        .width(CONTENT_W)
                        .tag(Action::Overlay.tag()),
                );
            }
        });
    });
}

fn word(lang: Lang, msg: Msg) -> &'static [u8] {
    msg.bytes(lang)
}
