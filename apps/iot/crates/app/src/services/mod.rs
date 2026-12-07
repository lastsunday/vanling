//! The product's services, one vertical slice each: a page or device service and what it owns.
//! `Service` is what every platform shares; `LocalPage` is what the panel and buttons see.

pub mod advanced;
pub mod attitude;
pub mod audio;
pub mod camera;
pub mod chart;
pub mod data;
pub mod env;
pub mod extended;
pub mod feedback;
pub mod gesture;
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
pub mod scroll;
pub mod settings;
pub mod speaker;
pub mod splash;
pub mod text;
pub mod widgets;

#[cfg(test)]
mod testkit;

use crate::shared::intent::{
    BusinessIntent, GestureIntent, InputIntent, MenuIntent, NavigationIntent,
};
use crate::shared::model::{Command, DeviceState, Effects, ScrollBarMode};
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::snapshot::PageContext;
use crate::shared::snapshot::PageSnapshot;
use crate::shared::snapshot::ScrollFrame;
use crate::shared::snapshot::ScrollShift;
use crate::shared::surface::{Panel, View};
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::interaction::pointer::{Picture, Pointers};
use crate::shared::ui::interaction::scroll::Scroll;
use crate::shared::ui::interaction::target::Target;
use iot_core::drivers::input::{ButtonEvent, GestureEvent, InputEvent};
use iot_core::light::Rgb;
use iot_core::ui::{Children, Ui};

use self::advanced::AdvancedPage;
use self::attitude::AttitudePage;
use self::audio::AudioPage;
use self::camera::CameraPage;
use self::chart::ChartPage;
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
use self::scroll::ScrollDemoPage;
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
        _intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        (None, Effects::NONE)
    }
}

/// A page's scroll boxes, measured from its default declaration, so the first frame it is
/// shown on already has a laid-out region.
pub(crate) fn scroll_of<const N: usize>(view: crate::shared::surface::View) -> Scroll<N> {
    let mut ui = crate::shared::surface::headless();
    view(&FrameSnapshot::default(), &mut ui);
    crate::shared::surface::finish(&mut ui);
    let mut scroll = Scroll::default();
    scroll.measure_declared(&ui);
    scroll
}

/// The page's face: its picture and the actions it answers, plus the runtime hooks a page
/// overrides only when it owns the thing being asked (a self-hosted scroll, a lifecycle).
pub trait LocalPage: Service {
    /// The page's value tree: a widget, a tuple of them, `Either`, `Each`, `Option`, or `()`
    /// for a page that draws nothing. `where Self: Sized` keeps `&dyn LocalPage`
    /// dyn-compatible for the input table.
    fn root(ctx: &PageContext<'_>) -> impl Children
    where
        Self: Sized;

    /// The runtime's `View` pointer: capture the context, hand focus in, build the tree.
    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>)
    where
        Self: Sized,
    {
        let ctx = PageContext::capture(snapshot, ui, Self::descriptor().camera_frames());
        ui.focus(Self::focus(snapshot));
        Self::root(&ctx).build(ui);
    }

    /// The tag that owns the first word this frame; `0` is none.
    fn focus(_snapshot: &FrameSnapshot) -> u16
    where
        Self: Sized,
    {
        0
    }

    /// Hands the page's private UI state to the frame snapshot the local painter draws from.
    fn publish(&self, _pages: &mut PageSnapshot) {}

    /// The page's own controls, in the order they get the first word.
    #[allow(clippy::unused_unit)] // `()` is itself the controller a page with no controls returns.
    fn controllers(&mut self) -> impl Controller + '_
    where
        Self: Sized,
    {
        ()
    }

    /// A control action no controller took: its tag and wire value.
    fn on_action(
        &mut self,
        _tag: u16,
        _value: u16,
        _state: &DeviceState,
    ) -> Option<BusinessIntent> {
        None
    }

    /// A control action reaches the page only when no controller claimed it.
    fn handle_event(&mut self, intent: GestureIntent, state: &DeviceState) -> Option<BusinessIntent>
    where
        Self: Sized,
    {
        if self.controllers().handle_event(&intent).is_handled() {
            return None;
        }
        match intent {
            GestureIntent::Tap { tag, value, .. } => self.on_action(tag, value, state),
            _ => None,
        }
    }

    /// One frame of the page's own clock beyond its controls.
    fn on_tick(&mut self, _step_ms: u16) {}

    /// The page is now the current one. Also runs at boot, for the page the splash lands on.
    fn on_enter(&mut self) {}

    /// The page is no longer the current one.
    fn on_leave(&mut self) {}

    /// The input stage without the frame's hit answer, for a page whose controls read the
    /// declaration themselves.
    fn on_input(
        &mut self,
        _op: &InputIntent,
        _state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        None
    }

    /// The input stage with the frame's own answer: which control the finger is on, and which
    /// one it landed on when the runtime still holds the lease.
    fn on_target(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        self.on_input(op, state, target.layout())
    }

    /// The page's scroll regions for the frame the painter draws. A page with no host has none.
    fn frame(&self) -> ScrollFrame {
        ScrollFrame::default()
    }

    /// The page's own scroll-bar mode, when it overrides the host's config.
    fn scroll_bar(&self) -> Option<ScrollBarMode> {
        None
    }

    /// The frame the painter just laid out: the scroll host takes its regions here.
    fn remeasure(&mut self, _layout: &iot_core::ui::Layout) {}

    /// How this page occupies the panel.
    fn descriptor() -> PageDescriptor
    where
        Self: Sized,
    {
        PageDescriptor::new(Self::view)
    }

    /// One frame of the runtime's clock. A page that owns a scroll advances it here.
    fn tick(&mut self, _step_ms: u16) {}
}

/// A page and its scroll box. The page owns the picture and the answer; this owns the offsets,
/// the finger and the clock, so every scrolling page writes that half once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollPage<B, const N: usize = 1> {
    pub(crate) body: B,
    pub(crate) scroll: Scroll<N>,
}

impl<B: LocalPage + Default, const N: usize> Default for ScrollPage<B, N> {
    fn default() -> Self {
        Self {
            body: B::default(),
            scroll: scroll_of(B::view),
        }
    }
}

impl<B: LocalPage, const N: usize> Service for ScrollPage<B, N> {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        self.body.apply(intent, state)
    }
}

/// A scrolling page reads through to its body: the box is the only thing this wrapper adds, so
/// a page's own values and methods stay at `page.field`, not `page.body.field`.
impl<B, const N: usize> core::ops::Deref for ScrollPage<B, N> {
    type Target = B;

    fn deref(&self) -> &Self::Target {
        &self.body
    }
}

impl<B, const N: usize> core::ops::DerefMut for ScrollPage<B, N> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.body
    }
}

impl<B: LocalPage, const N: usize> LocalPage for ScrollPage<B, N> {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        B::root(ctx)
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        B::view(snapshot, ui);
    }

    fn focus(snapshot: &FrameSnapshot) -> u16 {
        B::focus(snapshot)
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        self.body.publish(pages);
    }

    fn controllers(&mut self) -> impl Controller + '_ {
        self.body.controllers()
    }

    fn on_action(&mut self, tag: u16, value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        self.body.on_action(tag, value, state)
    }

    fn on_tick(&mut self, step_ms: u16) {
        self.body.on_tick(step_ms);
    }

    fn on_enter(&mut self) {
        self.body.on_enter();
    }

    fn on_leave(&mut self) {
        self.scroll.reset();
        self.body.controllers().reset();
        self.body.on_leave();
    }

    fn on_input(
        &mut self,
        input: &InputIntent,
        state: &DeviceState,
        layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        let target = Target::new(layout);
        self.on_target(input, state, &target)
    }

    fn on_target(
        &mut self,
        input: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        let claimed = gesture::claim(input, target);
        // The box sees the finger first so a new press stops a glide. Its answer decides the
        // lift: a tap the page claimed and the end of a slide reach the body, a lift that only
        // ended a scroll does not, or a flick would pick the cell it started on.
        let scrolled = self.scroll.feed(input, target.layout(), claimed);
        let lift = matches!(input.event, InputEvent::Gesture(GestureEvent::Tap { .. }));
        let ask = !lift || scrolled.is_some();
        if ask && let Some(intent) = self.body.on_target(input, state, target) {
            return Some(intent);
        }
        self.handle_event(scrolled?, state)
    }

    fn frame(&self) -> ScrollFrame {
        ScrollFrame::of_with(&self.scroll, self.body.scroll_bar())
    }

    fn remeasure(&mut self, layout: &iot_core::ui::Layout) {
        self.scroll.remeasure(layout);
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(B::view)
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
        self.controllers().tick(step_ms);
        self.on_tick(step_ms);
    }
}

/// Every service this build has: one instance each, the pages plus the device's own two.
/// Closed on purpose: the dispatch table is the one place an intent meets its owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Services {
    /// Which frame each finger is read against; it is read before any page.
    pointers: Pointers,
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
    chart: ChartPage,
    data: DataPage,
    planner: PlannerPage,
    records: RecordsPage,
    list: ListPage,
    scroll_demo: ScrollDemoPage,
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
    snapshot.pages.scroll = page.frame();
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
            PageId::Chart => &self.chart,
            PageId::Data => &self.data,
            PageId::Planner => &self.planner,
            PageId::Records => &self.records,
            PageId::List => &self.list,
            PageId::Scroll => &self.scroll_demo,
            PageId::Lighting => &self.lighting,
            PageId::Headless => &self.headless,
        }
    }

    /// The input boundary. A transient owns the panel; otherwise the button is the device's: a
    /// click turns the page and a hold goes home, and no page may claim either. A board with no
    /// panel has no page to turn, so its click stays with the page.
    pub fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        let here = state.page();
        // A layout from another page is as good as none: the finger touched the old picture.
        let current = if layout.page() == here.code() {
            layout
        } else {
            &iot_core::ui::Layout::EMPTY
        };
        // The lift consumes the lease, so the control the finger landed on is read first.
        let held = op.id().map_or(0, |id| self.pointers.tag(here.code(), id));
        let picture = match self
            .pointers
            .observe(op.surface(), here.code(), &op.event, current)
        {
            Picture::At(picture) => picture,
            Picture::Gone => return None,
        };
        let target = Target::with_held(&picture, held);
        let page = self.get_mut(here);
        if here.is_transient() {
            return page.on_target(op, state, &target);
        }
        if matches!(
            op.event,
            InputEvent::Button(ButtonEvent::Click | ButtonEvent::LongPress)
        ) {
            return NavService::from_anywhere(op, state)
                .or_else(|| page.on_target(op, state, &target));
        }
        page.on_target(op, state, &target)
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
            BusinessIntent::Menu(MenuIntent::Choose { page }) => {
                self.service_mut(ServiceId::Navigation).apply(
                    &BusinessIntent::Navigation(NavigationIntent::Go(*page)),
                    state,
                )
            }
            BusinessIntent::Lighting(_) => self
                .service_mut(ServiceId::Page(PageId::Lighting))
                .apply(intent, state),
            BusinessIntent::Settings(_) | BusinessIntent::Clipboard(_) => {
                self.service_mut(ServiceId::Settings).apply(intent, state)
            }
        }
    }

    /// Every service has an answer here, including the two the panel never shows.
    fn service_mut(&mut self, id: ServiceId) -> &mut dyn Service {
        match id {
            ServiceId::Page(page) => self.get_mut(page),
            ServiceId::Navigation => &mut self.nav,
            ServiceId::Light => &mut self.light,
            ServiceId::Settings => &mut self.settings,
        }
    }

    /// The pages' published view, for the one snapshot every renderer draws from. `page` picks
    /// whose scroll regions the frame carries: only the shown page's host moves.
    pub fn snapshot(&self, page: PageId) -> PageSnapshot {
        let mut snapshot = PageSnapshot::default();
        for id in PageId::ALL {
            self.get(id).publish(&mut snapshot);
        }
        // The finger's state is the framework's: a page draws what the held lease says, not
        // what its own corner last wrote down.
        snapshot.widgets.pressed = self.pointers.pressed(PageId::Widgets.code());
        snapshot.scroll = self.get(page).frame();
        snapshot
    }

    pub fn enter(&mut self, page: PageId) {
        self.get_mut(page).on_enter();
    }

    pub fn leave(&mut self, page: PageId) {
        self.get_mut(page).on_leave();
    }

    /// One frame of the current page's own clock. Only the page on screen spends a frame.
    pub fn tick(&mut self, page: PageId, step_ms: u16) {
        self.get_mut(page).tick(step_ms);
    }

    /// Refreshes the current page's boxes from the frame the painter just laid out.
    pub fn remeasure(&mut self, page: PageId, layout: &iot_core::ui::Layout) {
        if layout.page() != page.code() {
            return;
        }
        self.get_mut(page).remeasure(layout);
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
            PageId::Chart => &mut self.chart,
            PageId::Data => &mut self.data,
            PageId::Planner => &mut self.planner,
            PageId::Records => &mut self.records,
            PageId::List => &mut self.list,
            PageId::Scroll => &mut self.scroll_demo,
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
pub struct PageDescriptor {
    view: View,
    ground: Option<Rgb>,
    camera_frames: bool,
    repaint_ms: u64,
    repaints: Repaint,
    scroll: bool,
}

impl PageDescriptor {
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

    /// A page whose scroll host is the only thing a frame can move.
    pub(super) fn scrolling(view: View) -> Self {
        Self::new(view)
            .with_repaint_ms(crate::shared::ui::interaction::scroll::REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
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
            crate::shared::snapshot::shift(prev, next)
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
pub fn descriptor(page: PageId) -> PageDescriptor {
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
        PageId::Chart => ChartPage::descriptor(),
        PageId::Data => DataPage::descriptor(),
        PageId::Planner => PlannerPage::descriptor(),
        PageId::Records => RecordsPage::descriptor(),
        PageId::List => ListPage::descriptor(),
        PageId::Scroll => ScrollDemoPage::descriptor(),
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
