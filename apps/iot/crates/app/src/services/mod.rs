//! The product's services, one vertical slice each: a page or device service and what it owns.
//! `Service` is what every platform shares; `LocalPage` is what the panel and buttons see.

pub mod advanced;
pub mod attitude;
pub mod audio;
pub mod camera;
pub mod data;
pub mod env;
pub mod extended;
pub mod feedback;
pub mod headless;
pub mod input;
pub mod light;
pub mod lighting;
pub mod list;
pub mod menu;
pub mod nav;
pub mod network;
pub mod planner;
pub mod records;
pub mod settings;
pub mod speaker;
pub mod splash;
pub mod text;
pub mod widgets;

use crate::shared::intent::{
    BusinessIntent, GalleryIntent, InputIntent, MenuIntent, NavigationIntent,
};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::route::PageId;
use crate::shared::scroll::Scroller;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::snapshot::PageSnapshot;
use crate::shared::snapshot::ScrollShift;
use crate::shared::surface::{Panel, View};
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use iot_core::drivers::input::{ButtonEvent, InputEvent};
use iot_core::light::Rgb;
use iot_core::ui::Ui;

use self::advanced::AdvancedPage;
use self::attitude::AttitudePage;
use self::audio::AudioPage;
use self::camera::CameraPage;
use self::data::DataPage;
use self::env::EnvPage;
use self::extended::ExtendedPage;
use self::feedback::FeedbackPage;
use self::headless::HeadlessPage;
use self::input::InputPage;
use self::light::LightService;
use self::lighting::LightingPage;
use self::list::ListPage;
use self::menu::MenuPage;
use self::nav::NavService;
use self::network::NetworkPage;
use self::planner::PlannerPage;
use self::records::RecordsPage;
use self::settings::SettingsService;
use self::speaker::SpeakerPage;
use self::splash::SplashPage;
use self::text::TextPage;
use self::widgets::WidgetsPage;

/// One intent's owner: its own record settles first, then the answer says what the rest of the
/// device owes.
pub trait Service {
    /// Settles one business intent. No geometry: a value that came from the picture is already
    /// in the intent, and a box the page holds was measured in [`LocalPage::remeasure`].
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            // The gallery group is one page's own vocabulary; the page answers it in `gallery`.
            BusinessIntent::Gallery { intent, .. } => self.gallery(*intent, state),
            _ => (None, Effects::default()),
        }
    }

    /// One local gesture, already selected for this page by the message's wire code, so no page
    /// compares a code with its own.
    fn gallery(
        &mut self,
        _intent: GalleryIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        (None, Effects::default())
    }
}

/// The page as the local panel and buttons see it.
pub trait LocalPage: Service {
    /// What one gesture means on this page. `None` when it means nothing. `layout` is the
    /// geometry of the frame the finger touched, in panel pixels.
    fn bind(
        &self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent>;

    /// Hands the page's private UI state to the frame snapshot the local painter draws from.
    fn publish(&self, _out: &mut PageSnapshot) {}

    /// The frame the painter just laid out, before any finger reaches it: the one place a page
    /// takes a box it will need inside `apply`, where no geometry is allowed.
    fn remeasure(&mut self, _layout: &iot_core::ui::Layout) {}

    /// The page's picture, declared from the frame snapshot. `where Self: Sized` keeps
    /// `&dyn LocalPage` dyn-compatible for the input table.
    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>)
    where
        Self: Sized;

    /// How this page occupies the panel. `where Self: Sized` for the same reason as
    /// [`Self::view`].
    fn descriptor() -> Descriptor
    where
        Self: Sized;

    /// The page is now the current one. Also runs at boot, for the page the splash lands on.
    fn on_show(&mut self) {}

    /// The page is no longer the current one.
    fn on_hide(&mut self) {}

    /// One frame of the page's own clock, for motion the snapshot cannot carry by itself.
    fn tick(&mut self, _step_ms: u16) {}

    /// The page's scroll host, when it has one. The framework measures it after each layout,
    /// advances it, and resets it when the page leaves.
    fn scroller_mut(&mut self) -> Option<&mut Scroller> {
        None
    }

    /// The same host, for the gesture that has to read it while the page is only borrowed.
    fn scroller(&self) -> Option<&Scroller> {
        None
    }

    /// A modal layer owns the whole panel.
    fn modal(&self) -> bool {
        false
    }

    /// A control already has this finger.
    fn held(&self, _id: u8) -> bool {
        false
    }

    fn modal_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GalleryIntent> {
        None
    }

    fn held_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GalleryIntent> {
        None
    }

    /// A fresh finger: the page's own controls, and nothing else. The scroll box below it
    /// answers only what this returns `None` for.
    fn fresh_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GalleryIntent> {
        None
    }

    /// The page's own action tag under a tap: the message `apply` answers by tag alone.
    fn action_tap<A: Tag>(target: &Target) -> Option<GalleryIntent>
    where
        Self: Sized,
    {
        let tag = target.tag()?;
        A::from_tag(tag)?;
        Some(GalleryIntent::Tap { tag, value: 0 })
    }

    /// The order every gallery page reads a gesture in: a modal layer, the control holding the
    /// finger, a fresh hit, then the scroll box. Written once, so a page cannot reorder it.
    fn route(
        &self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        let wire = state.page().code();
        let claimed = match (self.modal(), op.id()) {
            (true, _) => self.modal_bind(op, target),
            (false, Some(id)) if self.held(id) => self.held_bind(op, target),
            _ => match self.fresh_bind(op, target) {
                Some(intent) => Some(intent),
                None => return self.scroll_bind(op, state, target),
            },
        };
        claimed.map(|intent| BusinessIntent::Gallery { wire, intent })
    }

    /// The scroll host's share of a gesture nobody claimed.
    fn scroll_bind(
        &self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        self.scroller()?
            .bind(op, state.page().code(), target.layout())
    }
}

/// Every service this build has: one instance each, the pages plus the device's own two.
/// Closed on purpose: the dispatch table is the one place an intent meets its owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Services {
    nav: NavService,
    light: LightService,
    settings: SettingsService,
    menu: MenuPage,
    input: InputPage,
    attitude: AttitudePage,
    audio: AudioPage,
    speaker: SpeakerPage,
    camera: CameraPage,
    network: NetworkPage,
    splash: SplashPage,
    env: EnvPage,
    text: TextPage,
    widgets: WidgetsPage,
    advanced: AdvancedPage,
    feedback: FeedbackPage,
    extended: ExtendedPage,
    data: DataPage,
    planner: PlannerPage,
    records: RecordsPage,
    list: ListPage,
    lighting: LightingPage,
    headless: HeadlessPage,
}

/// The geometry a page's declaration produces for its own published state, as the painter
/// would hand it to the next input. Test-only: production reads it from the renderer.
#[cfg(test)]
pub(crate) fn layout_of(page: &dyn LocalPage, id: PageId) -> iot_core::ui::Layout {
    let mut snapshot = FrameSnapshot {
        page: id,
        ..FrameSnapshot::default()
    };
    page.publish(&mut snapshot.pages);
    let mut ui = crate::shared::surface::headless();
    descriptor(id).view()(&snapshot, &mut ui);
    crate::shared::surface::finish(&mut ui);
    let mut layout = ui.geometry();
    layout.set_page(id.code());
    layout
}

/// The dispatch key: a page the panel can stop on, or one of the device's own services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ServiceId {
    Page(PageId),
    Navigation,
    Light,
    Settings,
}

impl Services {
    /// The page a route names, for the local gesture table.
    pub fn get(&self, page: PageId) -> &dyn LocalPage {
        match page {
            PageId::Menu => &self.menu,
            PageId::Input => &self.input,
            PageId::Attitude => &self.attitude,
            PageId::Audio => &self.audio,
            PageId::Speaker => &self.speaker,
            PageId::Camera => &self.camera,
            PageId::Network => &self.network,
            PageId::Splash => &self.splash,
            PageId::Env => &self.env,
            PageId::Text => &self.text,
            PageId::Widgets => &self.widgets,
            PageId::Advanced => &self.advanced,
            PageId::Feedback => &self.feedback,
            PageId::Extended => &self.extended,
            PageId::Data => &self.data,
            PageId::Planner => &self.planner,
            PageId::Records => &self.records,
            PageId::List => &self.list,
            PageId::Lighting => &self.lighting,
            PageId::Headless => &self.headless,
        }
    }

    /// The input boundary. A transient owns the panel; otherwise the button is the device's: a
    /// click turns the page and a hold goes home, and no page may claim either. A board with no
    /// panel has no page to turn, so its click stays with the page.
    pub fn bind(
        &self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        let here = state.page();
        let page = self.get(here);
        // A layout from another page is as good as none: the finger touched the old picture.
        let layout = if layout.page() == here.code() {
            layout
        } else {
            &iot_core::ui::Layout::EMPTY
        };
        if here.is_transient() {
            return page.bind(op, state, layout);
        }
        if matches!(
            op.event,
            InputEvent::Button(ButtonEvent::Click | ButtonEvent::LongPress)
        ) {
            return NavService::from_anywhere(op, state).or_else(|| page.bind(op, state, layout));
        }
        page.bind(op, state, layout)
    }

    /// Who answers which group. One arm per owner, exhaustive like [`descriptor`]: a new group
    /// does not compile until it has one. `Link` and `Network` are two directions of one
    /// domain — the radio's reports and the finger's requests, two records — so one page owns
    /// both; the shared arm is that ownership, not a missing distinction.
    pub fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Navigation(_) => {
                self.service_mut(ServiceId::Navigation).apply(intent, state)
            }
            BusinessIntent::Light { .. } => self.service_mut(ServiceId::Light).apply(intent, state),
            BusinessIntent::Link(_) | BusinessIntent::Network(_) => self
                .service_mut(ServiceId::Page(PageId::Network))
                .apply(intent, state),
            BusinessIntent::Audio(_) => self
                .service_mut(ServiceId::Page(PageId::Audio))
                .apply(intent, state),
            BusinessIntent::Playback(_) => self
                .service_mut(ServiceId::Page(PageId::Speaker))
                .apply(intent, state),
            BusinessIntent::Text(_) => self
                .service_mut(ServiceId::Page(PageId::Text))
                .apply(intent, state),
            BusinessIntent::Menu(MenuIntent::Choose { page }) => {
                self.service_mut(ServiceId::Navigation).apply(
                    &BusinessIntent::Navigation(NavigationIntent::Go(*page)),
                    state,
                )
            }
            BusinessIntent::Menu(_) => self
                .service_mut(ServiceId::Page(PageId::Menu))
                .apply(intent, state),
            BusinessIntent::Widgets(_) => self
                .service_mut(ServiceId::Page(PageId::Widgets))
                .apply(intent, state),
            // The gallery group is one page's own vocabulary: the table selects the page, and
            // the page answers it without ever comparing a wire code with its own.
            BusinessIntent::Gallery { wire, intent } => match PageId::from_code(*wire) {
                Some(page) => self
                    .service_mut(ServiceId::Page(page))
                    .gallery(*intent, state),
                None => (None, Effects::default()),
            },
            BusinessIntent::List(_) => self
                .service_mut(ServiceId::Page(PageId::List))
                .apply(intent, state),
            BusinessIntent::Lighting(_) => self
                .service_mut(ServiceId::Page(PageId::Lighting))
                .apply(intent, state),
            BusinessIntent::Settings(_) => {
                self.service_mut(ServiceId::Settings).apply(intent, state)
            }
        }
    }

    /// Every service has an answer here, including the two the panel never shows.
    fn service_mut(&mut self, id: ServiceId) -> &mut dyn Service {
        match id {
            ServiceId::Page(PageId::Menu) => &mut self.menu,
            ServiceId::Page(PageId::Input) => &mut self.input,
            ServiceId::Page(PageId::Attitude) => &mut self.attitude,
            ServiceId::Page(PageId::Audio) => &mut self.audio,
            ServiceId::Page(PageId::Speaker) => &mut self.speaker,
            ServiceId::Page(PageId::Camera) => &mut self.camera,
            ServiceId::Page(PageId::Network) => &mut self.network,
            ServiceId::Page(PageId::Splash) => &mut self.splash,
            ServiceId::Page(PageId::Env) => &mut self.env,
            ServiceId::Page(PageId::Text) => &mut self.text,
            ServiceId::Page(PageId::Widgets) => &mut self.widgets,
            ServiceId::Page(PageId::Advanced) => &mut self.advanced,
            ServiceId::Page(PageId::Feedback) => &mut self.feedback,
            ServiceId::Page(PageId::Extended) => &mut self.extended,
            ServiceId::Page(PageId::Data) => &mut self.data,
            ServiceId::Page(PageId::Planner) => &mut self.planner,
            ServiceId::Page(PageId::Records) => &mut self.records,
            ServiceId::Page(PageId::List) => &mut self.list,
            ServiceId::Page(PageId::Lighting) => &mut self.lighting,
            ServiceId::Page(PageId::Headless) => &mut self.headless,
            ServiceId::Navigation => &mut self.nav,
            ServiceId::Light => &mut self.light,
            ServiceId::Settings => &mut self.settings,
        }
    }

    /// The pages' published view, for the one snapshot every renderer draws from.
    pub fn snapshot(&self) -> PageSnapshot {
        let mut snapshot = PageSnapshot::default();
        for page in PageId::ALL {
            self.get(page).publish(&mut snapshot);
        }
        snapshot
    }

    pub fn enter(&mut self, page: PageId) {
        self.get_mut(page).on_show();
    }

    pub fn leave(&mut self, page: PageId) {
        let page = self.get_mut(page);
        page.on_hide();
        if let Some(scroller) = page.scroller_mut() {
            scroller.reset();
        }
    }

    /// One frame of the current page's own clock. Only the page on screen spends a frame.
    pub fn tick(&mut self, page: PageId, step_ms: u16) {
        let page = self.get_mut(page);
        page.tick(step_ms);
        if let Some(scroller) = page.scroller_mut() {
            scroller.tick(step_ms);
        }
    }

    /// Refreshes the current page's boxes from the frame the painter just laid out: the scroll
    /// host, and whatever the page itself holds for `apply`.
    pub fn remeasure(&mut self, page: PageId, layout: &iot_core::ui::Layout) {
        if layout.page() != page.code() {
            return;
        }
        let page = self.get_mut(page);
        page.remeasure(layout);
        if let Some(scroller) = page.scroller_mut() {
            scroller.remeasure(layout);
        }
    }

    fn get_mut(&mut self, page: PageId) -> &mut dyn LocalPage {
        match page {
            PageId::Menu => &mut self.menu,
            PageId::Input => &mut self.input,
            PageId::Attitude => &mut self.attitude,
            PageId::Audio => &mut self.audio,
            PageId::Speaker => &mut self.speaker,
            PageId::Camera => &mut self.camera,
            PageId::Network => &mut self.network,
            PageId::Splash => &mut self.splash,
            PageId::Env => &mut self.env,
            PageId::Text => &mut self.text,
            PageId::Widgets => &mut self.widgets,
            PageId::Advanced => &mut self.advanced,
            PageId::Feedback => &mut self.feedback,
            PageId::Extended => &mut self.extended,
            PageId::Data => &mut self.data,
            PageId::Planner => &mut self.planner,
            PageId::Records => &mut self.records,
            PageId::List => &mut self.list,
            PageId::Lighting => &mut self.lighting,
            PageId::Headless => &mut self.headless,
        }
    }
}

/// The least wall time between snapshot-driven repaints, before a page raises it: a repaint
/// ships the whole frame down one blocking transfer (~15 ms), and the live pages would
/// otherwise repaint every snapshot.
pub const REPAINT_FLOOR_MS: u64 = 40;

/// When a frame drift earns a repaint, as each page declares it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Repaint {
    /// The page's changes arrive outside the frame snapshot.
    Never,
    /// Every step, snapshot or not.
    Always,
    /// Only while the debug overlay is up, which is the page's only drawing.
    Overlay,
    /// When anything the page draws moved: a page switch, a shared field, or a page record.
    Page,
    /// That, or while the debug overlay is up.
    PageOrOverlay,
    /// Fields outside the page records that only this page draws.
    When(fn(&FrameSnapshot, &FrameSnapshot) -> bool),
}

/// Whether anything a page draws changed. Every page's record sits in `pages`, and only the
/// shown page's record moves, so the same comparison serves all of them.
fn page_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.backed != next.backed
        || prev.glow != next.glow
        || prev.backlight != next.backlight
        || prev.pages != next.pages
}

impl Repaint {
    fn due(self, prev: &FrameSnapshot, next: &FrameSnapshot, overlay: bool) -> bool {
        match self {
            Self::Never => false,
            Self::Always => true,
            Self::Overlay => overlay,
            Self::Page => page_moved(prev, next),
            Self::PageOrOverlay => overlay || page_moved(prev, next),
            Self::When(moved) => moved(prev, next),
        }
    }
}

/// How one page occupies the panel: its draw call, the fill under it, where its frames come
/// from, how often a snapshot drift earns a repaint, and whether a pure scroll of it may be
/// drawn incrementally.
#[derive(Debug, Clone, Copy)]
pub struct Descriptor {
    view: View,
    ground: Option<Rgb>,
    camera_frames: bool,
    repaint_ms: u64,
    repaints: Repaint,
    scroll: bool,
}

impl Descriptor {
    pub(super) fn new(view: View) -> Self {
        Self {
            view,
            ground: None,
            camera_frames: false,
            repaint_ms: REPAINT_FLOOR_MS,
            repaints: Repaint::Never,
            scroll: false,
        }
    }

    pub(super) fn with_ground(mut self, ground: Option<Rgb>) -> Self {
        self.ground = ground;
        self
    }

    pub(super) fn with_camera_frames(mut self) -> Self {
        self.camera_frames = true;
        self
    }

    pub(super) fn with_repaint_ms(mut self, repaint_ms: u64) -> Self {
        self.repaint_ms = repaint_ms;
        self
    }

    pub(super) fn with_repaints(mut self, repaints: Repaint) -> Self {
        self.repaints = repaints;
        self
    }

    /// The page scrolls: a frame that only moved its offsets may be drawn incrementally.
    pub(super) fn with_scroll(mut self) -> Self {
        self.scroll = true;
        self
    }

    pub fn ground(self) -> Option<Rgb> {
        self.ground
    }

    pub fn camera_frames(self) -> bool {
        self.camera_frames
    }

    pub fn repaint_step_ms(self) -> u64 {
        self.repaint_ms
    }

    pub fn repaints_on(self, prev: &FrameSnapshot, next: &FrameSnapshot, overlay: bool) -> bool {
        self.repaints.due(prev, next, overlay)
    }

    /// The shift when `next` is `prev` moved inside its scroll boxes and nothing else.
    pub fn scroll_shift(self, prev: &FrameSnapshot, next: &FrameSnapshot) -> Option<ScrollShift> {
        if self.scroll {
            crate::shared::scroll::shift(prev, next)
        } else {
            None
        }
    }

    /// The page's declaration.
    pub fn view(self) -> View {
        self.view
    }
}

/// The page's descriptor. One exhaustive match: a variant with no descriptor does not compile.
pub fn descriptor(page: PageId) -> Descriptor {
    match page {
        PageId::Menu => MenuPage::descriptor(),
        PageId::Input => InputPage::descriptor(),
        PageId::Attitude => AttitudePage::descriptor(),
        PageId::Audio => AudioPage::descriptor(),
        PageId::Speaker => SpeakerPage::descriptor(),
        PageId::Camera => CameraPage::descriptor(),
        PageId::Network => NetworkPage::descriptor(),
        PageId::Splash => SplashPage::descriptor(),
        PageId::Env => EnvPage::descriptor(),
        PageId::Text => TextPage::descriptor(),
        PageId::Widgets => WidgetsPage::descriptor(),
        PageId::Advanced => AdvancedPage::descriptor(),
        PageId::Feedback => FeedbackPage::descriptor(),
        PageId::Extended => ExtendedPage::descriptor(),
        PageId::Data => DataPage::descriptor(),
        PageId::Planner => PlannerPage::descriptor(),
        PageId::Records => RecordsPage::descriptor(),
        PageId::List => ListPage::descriptor(),
        PageId::Lighting => LightingPage::descriptor(),
        PageId::Headless => HeadlessPage::descriptor(),
    }
}

/// Draws the page. The footer is the panel's own and is drawn for every page that comes
/// through here; a camera frame arrives outside this dispatch and draws its own.
pub fn paint(page: PageId, snapshot: &FrameSnapshot, panel: &mut Panel<'_>) {
    let descriptor = descriptor(page);
    panel.view(snapshot, descriptor.view);
}

#[cfg(test)]
mod tests;
