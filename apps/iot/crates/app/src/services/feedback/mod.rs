//! The feedback-widget page: a standing notice, a toast it raises, placeholder bars, and a busy
//! overlay the finger can take down.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Style, Ui};

use crate::shared::gesture;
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

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedbackPage {
    scroll: Scroller,
    values: FeedbackState,
}

impl Default for FeedbackPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            values: FeedbackState {
                skeleton: true,
                ..FeedbackState::default()
            },
        }
    }
}

impl FeedbackPage {
    fn snapshot(&self) -> FeedbackSnapshot {
        let state = self.values;
        FeedbackSnapshot {
            area: self.scroll.view(),
            moving: self.scroll.moving(),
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
}

impl super::Service for FeedbackPage {}

impl FeedbackPage {
    fn handle(&mut self, intent: GestureIntent) {
        if let GestureIntent::Tap { tag, .. } = intent
            && let Some(action) = Action::from_tag(tag)
        {
            self.tap(action);
        }
        self.scroll.apply(intent);
    }
}

impl GestureSource for FeedbackPage {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { .. }) = op.event else {
            return None;
        };
        let tag = target.tag()?;
        Action::from_tag(tag)?;
        Some(GestureIntent::Tap { tag, value: 0 })
    }
}

impl super::LocalPage for FeedbackPage {
    fn scrolling(&self) -> bool {
        self.scroll.moving()
    }

    fn stop_scrolling(&mut self, id: u8) {
        self.scroll.stop(id);
    }
    fn bind(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let target = Target::new(layout, &op.event);
        if let Some(intent) = gesture::sample(
            &[self as &dyn GestureSource],
            op,
            &target,
            Some(&self.scroll),
        ) {
            self.handle(intent);
        }
        None
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.feedback = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }

    fn descriptor() -> Descriptor {
        Descriptor::new(Self::view)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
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
        page::scroller(ui, w.area, |ui| {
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
