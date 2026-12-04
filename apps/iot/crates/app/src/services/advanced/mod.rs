//! The advanced-widgets page: the navigation furniture, the composed controls, and the card
//! pager whose index its dots share.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Row, Style};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::BusinessIntent;
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W, Caption, Scaffold};
use crate::shared::snapshot::{AdvancedSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::{
    Accordion, AppBar, Carousel, CarouselState, NavigationBar, PageIndicator, Pager, PagerCard,
    PagerState, Segmented, Stepper, Switch, Tabs, carousel,
};

use super::{LocalPage, Service};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvancedBody {
    pager: PagerState,
    carousel: CarouselState,
    view: AdvancedSnapshot,
}

pub type AdvancedPage = crate::services::ScrollPage<AdvancedBody, 1>;

impl Default for AdvancedBody {
    fn default() -> Self {
        Self {
            pager: PagerState::new(PAGER_COUNT, 1),
            carousel: CarouselState::new(PAGER_COUNT, 1, DWELL_MS),
            view: AdvancedSnapshot {
                tab: 1,
                open: true,
                ..AdvancedSnapshot::default()
            },
        }
    }
}

impl AdvancedBody {
    fn snapshot(&self) -> AdvancedSnapshot {
        AdvancedSnapshot {
            pager: self.pager.index(),
            drag: self.pager.drag(),
            carousel: self.carousel.index(),
            carousel_drag: self.carousel.drag(),
            autoplay: self.carousel.autoplay(),
            progress: self.carousel.progress(),
            ..self.view
        }
    }

    fn tap(&mut self, action: Action) {
        match action {
            Action::App => self.view.action = !self.view.action,
            Action::Nav0 => self.view.nav = 0,
            Action::Nav1 => self.view.nav = 1,
            Action::Nav2 => self.view.nav = 2,
            Action::Tab0 => self.view.tab = 0,
            Action::Tab1 => self.view.tab = 1,
            Action::Tab2 => self.view.tab = 2,
            Action::Accordion => self.view.open = !self.view.open,
            Action::Seg0 => self.view.segment = 0,
            Action::Seg1 => self.view.segment = 1,
            Action::Seg2 => self.view.segment = 2,
            Action::Step => self.view.step = (self.view.step + 1) % 3,
            Action::Auto => self.carousel.toggle_autoplay(),
        }
    }
}

impl Service for AdvancedBody {}

impl LocalPage for AdvancedBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (&mut self.pager, &mut self.carousel)
    }

    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = Action::from_tag(tag) {
            self.tap(action);
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.advanced = self.snapshot();
    }

    fn root<'a>(ctx: &'a PageContext<'a>) -> impl Children + 'a {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.advanced;
        let lang = snapshot.lang;
        let theme = page::theme(snapshot);
        let pager_cards = cards(lang);
        let carousel_cards = cards(lang);
        Scaffold::new(
            Msg::AdvancedTitle.bytes(lang),
            snapshot.pages.scroll.first(),
            (
                Caption::new(Msg::CapAppBar.bytes(lang), theme),
                AppBar::new(
                    Msg::Brand.bytes(lang),
                    word(lang, if w.action { Msg::Off } else { Msg::On }),
                )
                .tag(Action::App.tag()),
                Caption::new(Msg::CapNav.bytes(lang), theme),
                NavigationBar::new(
                    [
                        Msg::EnvTitle.bytes(lang),
                        Msg::AudioTitle.bytes(lang),
                        Msg::CameraTitle.bytes(lang),
                    ],
                    [Action::Nav0.tag(), Action::Nav1.tag(), Action::Nav2.tag()],
                    w.nav,
                ),
                Caption::new(Msg::CapTabs.bytes(lang), theme),
                Tabs::new(
                    [
                        Msg::PageMenu.bytes(lang),
                        Msg::PageInput.bytes(lang),
                        Msg::PageText.bytes(lang),
                    ],
                    [Action::Tab0.tag(), Action::Tab1.tag(), Action::Tab2.tag()],
                    w.tab,
                ),
                Caption::new(Msg::CapPager.bytes(lang), theme),
                Pager::new(pager_cards, w.pager, w.drag)
                    .width(CONTENT_W)
                    .height(PAGER_H),
                PageIndicator::new(PAGER_COUNT, w.pager).width(CONTENT_W),
                Caption::new(Msg::CapCarousel.bytes(lang), theme),
                Row::new(
                    Style::new().gap(theme.gap).middle(),
                    (
                        Caption::new(Msg::Auto.bytes(lang), theme),
                        Switch::new(w.autoplay).tag(Action::Auto.tag()),
                    ),
                ),
                Carousel::new(carousel_cards, w.carousel, w.carousel_drag)
                    .progress(w.progress)
                    .running(w.autoplay)
                    .width(CONTENT_W)
                    .height(CAROUSEL_H),
                Caption::new(Msg::CapAccordion.bytes(lang), theme),
                Accordion::new(Msg::Details.bytes(lang), Msg::BodyCopy.bytes(lang))
                    .open(w.open)
                    .tag(Action::Accordion.tag()),
                Caption::new(Msg::CapSegmented.bytes(lang), theme),
                Segmented::new(
                    [
                        Msg::Filled.bytes(lang),
                        Msg::Outlined.bytes(lang),
                        Msg::Bare.bytes(lang),
                    ],
                    [Action::Seg0.tag(), Action::Seg1.tag(), Action::Seg2.tag()],
                    w.segment,
                )
                .theme(Theme::of(snapshot.theme)),
                Caption::new(Msg::CapStepper.bytes(lang), theme),
                Stepper::new(
                    [
                        Msg::Name.bytes(lang),
                        Msg::Mail.bytes(lang),
                        Msg::Save.bytes(lang),
                    ],
                    w.step,
                )
                .tag(Action::Step.tag()),
            ),
        )
    }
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
