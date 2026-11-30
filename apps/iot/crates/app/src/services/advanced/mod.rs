//! The advanced-widgets page: the navigation furniture, the composed controls, and the card
//! pager whose index its dots share.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Style, Ui};

use crate::shared::gesture;
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W};
use crate::shared::snapshot::{AdvancedSnapshot, FrameSnapshot, PageSnapshot};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{
    Accordion, AppBar, Carousel, CarouselState, NavigationBar, Pager, PagerCard, PagerState,
    Segmented, Stepper, Switch, Tabs, carousel, dots, pager,
};

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

const PAGER_COUNT: u8 = 3;
/// A card tall enough for a title, a mark and a detail line, with air around it.
const PAGER_H: i16 = 2 * page::TOUCH;
/// The carousel's strip plus the dwell bar under it.
const CAROUSEL_H: i16 = PAGER_H + carousel::PROGRESS_H;
/// How long one card dwells before the carousel turns itself.
const DWELL_MS: u16 = 2_000;

/// One control on the page. The discriminant is the tag the declaration draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    App = 1,
    Nav0,
    Nav1,
    Nav2,
    Tab0,
    Tab1,
    Tab2,
    Accordion,
    Seg0,
    Seg1,
    Seg2,
    Step,
    Auto,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::App,
        Self::Nav0,
        Self::Nav1,
        Self::Nav2,
        Self::Tab0,
        Self::Tab1,
        Self::Tab2,
        Self::Accordion,
        Self::Seg0,
        Self::Seg1,
        Self::Seg2,
        Self::Step,
        Self::Auto,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct AdvancedState {
    nav: u8,
    tab: u8,
    segment: u8,
    step: u8,
    open: bool,
    action: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvancedPage {
    scroll: Scroller,
    pager: PagerState,
    carousel: CarouselState,
    values: AdvancedState,
}

impl Default for AdvancedPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            pager: PagerState::new(PAGER_COUNT, 1),
            carousel: CarouselState::new(PAGER_COUNT, 1, DWELL_MS),
            values: AdvancedState {
                tab: 1,
                open: true,
                ..AdvancedState::default()
            },
        }
    }
}

impl AdvancedPage {
    fn snapshot(&self) -> AdvancedSnapshot {
        let state = self.values;
        AdvancedSnapshot {
            area: self.scroll.view(),
            moving: self.scroll.moving(),
            nav: state.nav,
            tab: state.tab,
            segment: state.segment,
            step: state.step,
            open: state.open,
            action: state.action,
            pager: self.pager.index(),
            drag: self.pager.drag(),
            carousel: self.carousel.index(),
            carousel_drag: self.carousel.drag(),
            autoplay: self.carousel.autoplay(),
            progress: self.carousel.progress(),
        }
    }

    fn tap(&mut self, action: Action) {
        match action {
            Action::App => self.values.action = !self.values.action,
            Action::Nav0 => self.values.nav = 0,
            Action::Nav1 => self.values.nav = 1,
            Action::Nav2 => self.values.nav = 2,
            Action::Tab0 => self.values.tab = 0,
            Action::Tab1 => self.values.tab = 1,
            Action::Tab2 => self.values.tab = 2,
            Action::Accordion => self.values.open = !self.values.open,
            Action::Seg0 => self.values.segment = 0,
            Action::Seg1 => self.values.segment = 1,
            Action::Seg2 => self.values.segment = 2,
            Action::Step => self.values.step = (self.values.step + 1) % 3,
            Action::Auto => self.carousel.toggle_autoplay(),
        }
    }

    fn tap_tag(&mut self, tag: u16, value: u16) {
        let card = u8::try_from(value).unwrap_or(u8::MAX);
        match tag {
            pager::CARD => self.pager.tap(card),
            carousel::CARD => self.carousel.tap(card),
            _ => {
                if let Some(action) = Action::from_tag(tag) {
                    self.tap(action);
                }
            }
        }
    }
}

impl super::Service for AdvancedPage {}

impl AdvancedPage {
    fn handle(&mut self, intent: GestureIntent) {
        match intent {
            GestureIntent::Tap { tag, value } => self.tap_tag(tag, value),
            GestureIntent::Slide { tag, dx, .. } if tag == pager::TAG => self.pager.slide(dx),
            GestureIntent::SlideEnd { tag, dx, .. } if tag == pager::TAG => self.pager.release(dx),
            GestureIntent::Slide { tag, dx, .. } if tag == carousel::TAG => {
                self.carousel.slide(dx);
            }
            GestureIntent::SlideEnd { tag, dx, .. } if tag == carousel::TAG => {
                self.carousel.release(dx);
            }
            _ => {}
        }
        self.scroll.apply(intent);
    }
}

impl GestureSource for AdvancedPage {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
            return None;
        };
        let (x, y) = (i32::from(x), i32::from(y));
        let hit = target.hit()?;
        let (tag, value) = match hit.tag {
            dots::TAG => dots::dot_at(hit.rect, PAGER_COUNT, x, y)
                .map(|index| (pager::CARD, u16::from(index)))?,
            pager::TAG => self
                .pager
                .card_at(hit.rect, x, y)
                .map(|index| (pager::CARD, u16::from(index)))?,
            carousel::TAG => self
                .carousel
                .card_at(hit.rect, x, y)
                .map(|index| (carousel::CARD, u16::from(index)))?,
            _ => return gesture::action_tap::<Action>(target),
        };
        Some(GestureIntent::Tap { tag, value })
    }
}

impl super::LocalPage for AdvancedPage {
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

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        if let Some(rect) = layout.rect(pager::TAG) {
            self.pager.measure(rect);
        }
        if let Some(rect) = layout.rect(carousel::TAG) {
            self.carousel.measure(rect);
        }
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.advanced = self.snapshot();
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

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
        self.carousel.tick(step_ms);
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
        self.pager.reset();
        self.carousel.reset();
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.advanced;
    let theme = *Theme::of(snapshot.theme);
    let pager_cards = cards(lang);
    let carousel_cards = cards(lang);
    page::body(ui, |ui| {
        page::title(ui, Msg::AdvancedTitle.bytes(lang));
        page::scroller(ui, w.area, |ui| {
            page::caption(ui, Msg::CapAppBar.bytes(lang), &theme);
            ui.add(
                AppBar::new(
                    Msg::Brand.bytes(lang),
                    word(lang, if w.action { Msg::Off } else { Msg::On }),
                )
                .tag(Action::App.tag()),
            );
            page::caption(ui, Msg::CapNav.bytes(lang), &theme);
            ui.add(NavigationBar::new(
                [
                    Msg::EnvTitle.bytes(lang),
                    Msg::AudioTitle.bytes(lang),
                    Msg::CameraTitle.bytes(lang),
                ],
                [Action::Nav0.tag(), Action::Nav1.tag(), Action::Nav2.tag()],
                w.nav,
            ));
            page::caption(ui, Msg::CapTabs.bytes(lang), &theme);
            ui.add(Tabs::new(
                [
                    Msg::PageMenu.bytes(lang),
                    Msg::PageInput.bytes(lang),
                    Msg::PageText.bytes(lang),
                ],
                [Action::Tab0.tag(), Action::Tab1.tag(), Action::Tab2.tag()],
                w.tab,
            ));
            page::caption(ui, Msg::CapPager.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(PAGER_H)
                    .tag(pager::TAG)
                    .slide(),
                move |canvas, rect, screen| {
                    Pager {
                        cards: &pager_cards,
                        index: w.pager,
                        drag: w.drag,
                    }
                    .draw(canvas, rect, Theme::of(screen.theme));
                },
            );
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(page::TOUCH)
                    .tag(dots::TAG),
                move |canvas, rect, screen| {
                    dots::draw(canvas, rect, PAGER_COUNT, w.pager, Theme::of(screen.theme));
                },
            );

            page::caption(ui, Msg::CapCarousel.bytes(lang), &theme);
            ui.row(Style::new().gap(theme.gap).middle(), |ui| {
                page::caption(ui, Msg::Auto.bytes(lang), &theme);
                ui.add(Switch::new(w.autoplay).tag(Action::Auto.tag()));
            });
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(CAROUSEL_H)
                    .tag(carousel::TAG)
                    .slide(),
                move |canvas, rect, screen| {
                    Carousel {
                        cards: &carousel_cards,
                        index: w.carousel,
                        drag: w.carousel_drag,
                        progress: w.progress,
                        running: w.autoplay,
                    }
                    .draw(canvas, rect, Theme::of(screen.theme));
                },
            );

            page::caption(ui, Msg::CapAccordion.bytes(lang), &theme);
            ui.add(
                Accordion::new(Msg::Details.bytes(lang), Msg::BodyCopy.bytes(lang))
                    .open(w.open)
                    .tag(Action::Accordion.tag()),
            );
            page::caption(ui, Msg::CapSegmented.bytes(lang), &theme);
            ui.add(
                Segmented::new(
                    [
                        Msg::Filled.bytes(lang),
                        Msg::Outlined.bytes(lang),
                        Msg::Bare.bytes(lang),
                    ],
                    [Action::Seg0.tag(), Action::Seg1.tag(), Action::Seg2.tag()],
                    w.segment,
                )
                .theme(&theme),
            );
            page::caption(ui, Msg::CapStepper.bytes(lang), &theme);
            ui.add(
                Stepper::new(
                    [
                        Msg::Name.bytes(lang),
                        Msg::Mail.bytes(lang),
                        Msg::Save.bytes(lang),
                    ],
                    w.step,
                )
                .tag(Action::Step.tag()),
            );
        });
    });
}

fn word(lang: Lang, msg: Msg) -> &'static [u8] {
    msg.bytes(lang)
}

fn cards(lang: Lang) -> [PagerCard<'static>; PAGER_COUNT as usize] {
    [
        PagerCard {
            title: Msg::Filled.bytes(lang),
            detail: Msg::CardDetail.bytes(lang),
            mark: '1',
        },
        PagerCard {
            title: Msg::Outlined.bytes(lang),
            detail: Msg::CardDetail.bytes(lang),
            mark: '2',
        },
        PagerCard {
            title: Msg::Bare.bytes(lang),
            detail: Msg::CardDetail.bytes(lang),
            mark: '3',
        },
    ]
}
