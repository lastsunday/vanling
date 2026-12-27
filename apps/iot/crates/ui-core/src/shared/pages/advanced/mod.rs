//! The advanced-widgets page: the navigation furniture, the composed controls, and the card
//! pager whose index its dots share.

pub use crate::ui::{Children, Row, Style};

pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::intent::BusinessIntent;
pub use crate::shared::model::DeviceState;
pub use crate::shared::page::{self, Caption, Scaffold};
pub use crate::shared::snapshot::{AdvancedSnapshot, PageContext, PageSnapshot};
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::interaction::controller::Controller;
pub use crate::shared::ui::widgets::{
    Accordion, AppBar, AvatarGroup, Breadcrumb, Carousel, CarouselState, NavigationBar,
    PageIndicator, Pager, PagerCard, PagerState, Pagination, Segmented, Stepper, Switch, Tabs,
    carousel,
};

pub use crate::shared::pages::layer::{LocalPage, ScrollPage, Service};

pub const PAGER_COUNT: u8 = 3;
/// A card tall enough for a title, a mark and a detail line, with air around it.
pub const PAGER_H: i16 = 2 * page::TOUCH;
/// The carousel's strip plus the dwell bar under it.
pub const CAROUSEL_H: i16 = PAGER_H + carousel::PROGRESS_H;
/// How long one card dwells before the carousel turns itself.
pub const DWELL_MS: u16 = 2_000;

pub const PAGE_LABELS: [&[u8]; 3] = [b"1", b"2", b"3"];
pub const PAGE_TAGS: [u16; 3] = [
    Action::Page0 as u16,
    Action::Page1 as u16,
    Action::Page2 as u16,
];

/// One control on the page. The discriminant is the tag the declaration draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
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
    PagePrev,
    Page0,
    Page1,
    Page2,
    PageNext,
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
        Self::PagePrev,
        Self::Page0,
        Self::Page1,
        Self::Page2,
        Self::PageNext,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvancedBody {
    pub pager: PagerState,
    pub carousel: CarouselState,
    pub view: AdvancedSnapshot,
}

pub type AdvancedPage = ScrollPage<AdvancedBody, 1>;

impl Default for AdvancedBody {
    fn default() -> Self {
        Self {
            pager: PagerState::new(PAGER_COUNT, 1),
            carousel: CarouselState::new(PAGER_COUNT, 1, DWELL_MS),
            view: AdvancedSnapshot {
                tab: 1,
                open: true,
                page: 1,
                ..AdvancedSnapshot::default()
            },
        }
    }
}

impl AdvancedBody {
    pub fn snapshot(&self) -> AdvancedSnapshot {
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

    pub fn tap(&mut self, action: Action) {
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
            Action::PagePrev => self.view.page = self.view.page.saturating_sub(1),
            Action::Page0 => self.view.page = 0,
            Action::Page1 => self.view.page = 1,
            Action::Page2 => self.view.page = 2,
            Action::PageNext => self.view.page = (self.view.page + 1).min(2),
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

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.advanced;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let theme = page::theme(snapshot);
        let pager_cards = cards(lang);
        let carousel_cards = cards(lang);
        Scaffold::new(
            t(Msg::AdvancedTitle),
            snapshot.pages.scroll.first(),
            (
                (
                    Caption::new(t(Msg::CapAppBar)),
                    AppBar::new(t(Msg::Brand), t(if w.action { Msg::Off } else { Msg::On }))
                        .tag(Action::App.tag()),
                ),
                Caption::new(t(Msg::CapNav)),
                NavigationBar::new(
                    [t(Msg::EnvTitle), t(Msg::AudioTitle), t(Msg::CameraTitle)],
                    [Action::Nav0.tag(), Action::Nav1.tag(), Action::Nav2.tag()],
                    w.nav,
                ),
                Caption::new(t(Msg::CapTabs)),
                Tabs::new(
                    [t(Msg::PageMenu), t(Msg::PageInput), t(Msg::PageText)],
                    [Action::Tab0.tag(), Action::Tab1.tag(), Action::Tab2.tag()],
                    w.tab,
                ),
                Caption::new(t(Msg::CapPager)),
                Pager::new(pager_cards, w.pager, w.drag)
                    .height(PAGER_H)
                    .fill(),
                PageIndicator::new(PAGER_COUNT, w.pager).fill(),
                Caption::new(t(Msg::CapCarousel)),
                Row::new(
                    Style::new().gap(theme.gap).middle(),
                    (
                        Caption::new(t(Msg::Auto)),
                        Switch::new(w.autoplay).tag(Action::Auto.tag()),
                    ),
                ),
                Carousel::new(carousel_cards, w.carousel, w.carousel_drag)
                    .progress(w.progress)
                    .running(w.autoplay)
                    .height(CAROUSEL_H)
                    .fill(),
                Caption::new(t(Msg::CapAccordion)),
                Accordion::new(t(Msg::Details), t(Msg::BodyCopy))
                    .open(w.open)
                    .tag(Action::Accordion.tag()),
                Caption::new(t(Msg::CapSegmented)),
                Segmented::new(
                    [t(Msg::Filled), t(Msg::Outlined), t(Msg::Bare)],
                    [Action::Seg0.tag(), Action::Seg1.tag(), Action::Seg2.tag()],
                    w.segment,
                ),
                Caption::new(t(Msg::CapBreadcrumb)),
                Breadcrumb::new([&b"Home"[..], b"UI", b"Kit"], 2),
                Caption::new(t(Msg::CapPagination)),
                Pagination::new(
                    w.page,
                    3,
                    Action::PagePrev.tag(),
                    Action::PageNext.tag(),
                    &PAGE_TAGS,
                    &PAGE_LABELS,
                ),
                Caption::new(t(Msg::CapAvatarGroup)),
                AvatarGroup::new([&b"A"[..], b"B", b"C", b"D"], 3),
                Caption::new(t(Msg::CapStepper)),
                Stepper::new([t(Msg::Name), t(Msg::Mail), t(Msg::Save)], w.step)
                    .tag(Action::Step.tag()),
            ),
        )
    }
}

pub fn cards(lang: Lang) -> [PagerCard<'static>; PAGER_COUNT as usize] {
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
