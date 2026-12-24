//! The panel's page model, compiled only for `localpage`: what a page declares, how it is
//! measured, and the one table that names the page on screen.

use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent, NavigationIntent};
use crate::shared::model::{Command, DeviceState, Effects, ScrollBarMode};
use crate::shared::route::PageId;
use crate::shared::snapshot::{
    FrameSnapshot, PageContext, PageSnapshot, ScrollFrame, ScrollShift, shift,
};
use crate::shared::surface::{Panel, View, finish, headless};
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::interaction::pointer::{Picture, Pointers};
use crate::shared::ui::interaction::scroll::{REPAINT_MS, Scroll};
use crate::shared::ui::interaction::target::Target;
use iot_core::drivers::input::{ButtonEvent, GestureEvent, InputEvent};
use iot_core::light::Rgb;
use iot_core::ui::{Children, Layout, Ui};

#[path = "advanced/mod.rs"]
pub mod advanced;
#[path = "attitude/mod.rs"]
pub mod attitude;
#[path = "camera/mod.rs"]
pub mod camera;
#[path = "chart/mod.rs"]
pub mod chart;
#[path = "data/mod.rs"]
pub mod data;
#[path = "env.rs"]
pub mod env;
#[path = "extended/mod.rs"]
pub mod extended;
#[path = "feedback/mod.rs"]
pub mod feedback;
#[path = "gesture.rs"]
pub mod gesture;
#[path = "input.rs"]
pub mod input;
#[path = "lighting/mod.rs"]
pub mod lighting;
#[path = "list/mod.rs"]
pub mod list;
#[path = "menu/mod.rs"]
pub mod menu;
#[path = "planner/mod.rs"]
pub mod planner;
#[path = "records/mod.rs"]
pub mod records;
#[path = "scroll/mod.rs"]
pub mod scroll;
#[path = "splash.rs"]
pub mod splash;
#[path = "text/mod.rs"]
pub mod text;
#[path = "widgets/mod.rs"]
pub mod widgets;

use super::Service;
use super::Services;
use super::audio::AudioService;
use super::headless::HeadlessService;
use super::http::HttpPage;
use super::nav::NavService;
use super::network::NetworkService;
use super::server::ServerPage;
use super::speaker::SpeakerService;
use super::system::SystemPage;

use self::advanced::AdvancedPage;
use self::attitude::AttitudePage;
use self::camera::CameraPage;
use self::chart::ChartPage;
use self::data::DataPage;
use self::env::EnvPage;
use self::extended::ExtendedPage;
use self::feedback::FeedbackPage;
use self::input::InputPage;
use self::lighting::LightingPage;
use self::list::ListPage;
use self::menu::MenuPage;
use self::planner::PlannerPage;
use self::records::RecordsPage;
use self::scroll::ScrollDemoPage;
use self::splash::SplashPage;
use self::text::TextPage;
use self::widgets::WidgetsPage;

/// Measured from the default declaration, so the first frame already has regions.
pub(crate) fn scroll_of<const N: usize>(view: View) -> Scroll<N> {
    let mut ui = headless();
    view(&FrameSnapshot::default(), &mut ui);
    finish(&mut ui);
    let mut scroll = Scroll::default();
    scroll.measure_declared(&ui);
    scroll
}

/// The page's picture and actions, plus hooks a page overrides only when it owns what is
/// asked.
pub trait LocalPage: Service {
    /// `where Self: Sized` keeps `&dyn LocalPage` dyn-compatible for the input table.
    fn root(ctx: &PageContext<'_>) -> impl Children
    where
        Self: Sized;

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>)
    where
        Self: Sized,
    {
        let ctx = PageContext::capture(snapshot, ui, Self::descriptor().camera_frames());
        ui.focus(Self::focus(snapshot));
        Self::root(&ctx).build(ui);
    }

    /// `0` is none.
    fn focus(_snapshot: &FrameSnapshot) -> u16
    where
        Self: Sized,
    {
        0
    }

    fn publish(&self, _pages: &mut PageSnapshot) {}

    /// The page's own controls, in the order they get the first word.
    #[allow(clippy::unused_unit)] // `()` is itself the controller a page with no controls returns.
    fn controllers(&mut self) -> impl Controller + '_
    where
        Self: Sized,
    {
        ()
    }

    fn on_action(
        &mut self,
        _tag: u16,
        _value: u16,
        _state: &DeviceState,
    ) -> Option<BusinessIntent> {
        None
    }

    /// Only a control action no controller claimed reaches the page.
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

    fn on_tick(&mut self, _step_ms: u16) {}

    /// Also runs at boot, for the page the splash lands on.
    fn on_enter(&mut self) {}

    fn on_leave(&mut self) {}

    /// For a page whose controls read the declaration themselves.
    fn on_input(
        &mut self,
        _op: &InputIntent,
        _state: &DeviceState,
        _layout: &Layout,
    ) -> Option<BusinessIntent> {
        None
    }

    /// The frame's own hit answer, plus the held control while the runtime holds the lease.
    fn on_target(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        self.on_input(op, state, target.layout())
    }

    fn frame(&self) -> ScrollFrame {
        ScrollFrame::default()
    }

    fn scroll_bar(&self) -> Option<ScrollBarMode> {
        None
    }

    /// The frame the painter just laid out: the scroll host takes its regions here.
    fn remeasure(&mut self, _layout: &Layout) {}

    fn descriptor() -> PageDescriptor
    where
        Self: Sized,
    {
        PageDescriptor::new(Self::view)
    }

    /// The wrapper's descriptor; a scrolling body with outside inputs overrides the repaints.
    fn scroll_descriptor() -> PageDescriptor
    where
        Self: Sized,
    {
        PageDescriptor::scrolling(Self::view)
    }

    fn tick(&mut self, _step_ms: u16) {}
}

/// The page owns the picture and the answer; this owns the offsets, finger and clock.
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

/// So a page's own values stay at `page.field`, not `page.body.field`.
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
        layout: &Layout,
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
        // The box sees the finger first so a new press stops a glide, and its answer decides
        // the lift: a flick that only ended a scroll must not pick the cell it started on.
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

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
    }

    fn descriptor() -> PageDescriptor {
        B::scroll_descriptor()
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
        self.controllers().tick(step_ms);
        self.on_tick(step_ms);
    }
}

/// Test-only: what the painter would hand the next input.
#[cfg(test)]
pub(crate) fn layout_of(page: &dyn LocalPage, id: PageId) -> Layout {
    let mut snapshot = FrameSnapshot {
        page: id,
        ..FrameSnapshot::default()
    };
    page.publish(&mut snapshot.pages);
    snapshot.pages.scroll = page.frame();
    let mut ui = headless();
    descriptor(id).view()(&snapshot, &mut ui);
    finish(&mut ui);
    let mut layout = ui.geometry();
    layout.set_page(id.code());
    layout
}

/// A repaint ships the whole frame down one blocking transfer (~15 ms); live pages would
/// otherwise repaint every snapshot.
pub const REPAINT_FLOOR_MS: u64 = 40;

#[derive(Debug, Clone, Copy)]
pub(super) enum Repaint {
    /// The page's changes arrive outside the frame snapshot.
    Never,
    /// Every step, snapshot or not.
    Always,
    /// Only while the debug overlay is up, which is the page's only drawing.
    Overlay,
    Page,
    /// `Page`, or while the debug overlay is up.
    PageOrOverlay,
    /// Fields outside the page records that only this page draws.
    When(fn(&FrameSnapshot, &FrameSnapshot) -> bool),
}

/// Every page's record sits in `pages`, and only the shown one moves, so one comparison
/// serves all.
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
            .with_repaint_ms(REPAINT_MS)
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

    /// A frame that only moved offsets may then be drawn incrementally.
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

    pub fn scroll_shift(self, prev: &FrameSnapshot, next: &FrameSnapshot) -> Option<ScrollShift> {
        if self.scroll { shift(prev, next) } else { None }
    }

    pub fn view(self) -> View {
        self.view
    }
}

/// One exhaustive match: a page with no descriptor does not compile.
pub fn descriptor(page: PageId) -> PageDescriptor {
    match page {
        PageId::Menu => MenuPage::descriptor(),
        PageId::Input => InputPage::descriptor(),
        PageId::Attitude => AttitudePage::descriptor(),
        PageId::Audio => AudioService::descriptor(),
        PageId::Speaker => SpeakerService::descriptor(),
        PageId::Camera => CameraPage::descriptor(),
        PageId::Network => NetworkService::descriptor(),
        PageId::Splash => SplashPage::descriptor(),
        PageId::Env => EnvPage::descriptor(),
        PageId::System => SystemPage::descriptor(),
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
        PageId::Http => HttpPage::descriptor(),
        PageId::Server => ServerPage::descriptor(),
        PageId::Headless => HeadlessService::descriptor(),
    }
}

/// The footer is the panel's own; a camera frame arrives outside this dispatch.
pub fn paint(page: PageId, snapshot: &FrameSnapshot, panel: &mut Panel<'_>) {
    let descriptor = descriptor(page);
    panel.view(snapshot, descriptor.view);
}

/// Private to the page layer: services that outlive it stay on [`Services`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Pages {
    pointers: Pointers,
    menu: MenuPage,
    input: InputPage,
    attitude: AttitudePage,
    camera: CameraPage,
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
    http: HttpPage,
    server: ServerPage,
    system: SystemPage,
}

impl Pages {
    pub(super) fn apply_lighting(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        self.lighting.apply(intent, state)
    }
}

impl Services {
    pub fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let here = state.page();
        // A layout from another page is as good as none: the finger touched the old picture.
        let current = if layout.page() == here.code() {
            layout
        } else {
            &Layout::EMPTY
        };
        // The lift consumes the lease, so the control the finger landed on is read first.
        let held = op
            .id()
            .map_or(0, |id| self.pages.pointers.tag(here.code(), id));
        let picture =
            match self
                .pages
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

    pub fn get(&self, page: PageId) -> &dyn LocalPage {
        match page {
            PageId::Menu => &self.pages.menu,
            PageId::Input => &self.pages.input,
            PageId::Attitude => &self.pages.attitude,
            PageId::Audio => &self.audio,
            PageId::Speaker => &self.speaker,
            PageId::Camera => &self.pages.camera,
            PageId::Network => &self.network,
            PageId::Splash => &self.pages.splash,
            PageId::Env => &self.pages.env,
            PageId::System => &self.pages.system,
            PageId::Text => &self.pages.text,
            PageId::Widgets => &self.pages.widgets,
            PageId::Advanced => &self.pages.advanced,
            PageId::Feedback => &self.pages.feedback,
            PageId::Extended => &self.pages.extended,
            PageId::Chart => &self.pages.chart,
            PageId::Data => &self.pages.data,
            PageId::Planner => &self.pages.planner,
            PageId::Records => &self.pages.records,
            PageId::List => &self.pages.list,
            PageId::Scroll => &self.pages.scroll_demo,
            PageId::Lighting => &self.pages.lighting,
            PageId::Http => &self.pages.http,
            PageId::Server => &self.pages.server,
            PageId::Headless => &self.headless,
        }
    }

    fn get_mut(&mut self, page: PageId) -> &mut dyn LocalPage {
        match page {
            PageId::Menu => &mut self.pages.menu,
            PageId::Input => &mut self.pages.input,
            PageId::Attitude => &mut self.pages.attitude,
            PageId::Audio => &mut self.audio,
            PageId::Speaker => &mut self.speaker,
            PageId::Camera => &mut self.pages.camera,
            PageId::Network => &mut self.network,
            PageId::Splash => &mut self.pages.splash,
            PageId::Env => &mut self.pages.env,
            PageId::System => &mut self.pages.system,
            PageId::Text => &mut self.pages.text,
            PageId::Widgets => &mut self.pages.widgets,
            PageId::Advanced => &mut self.pages.advanced,
            PageId::Feedback => &mut self.pages.feedback,
            PageId::Extended => &mut self.pages.extended,
            PageId::Chart => &mut self.pages.chart,
            PageId::Data => &mut self.pages.data,
            PageId::Planner => &mut self.pages.planner,
            PageId::Records => &mut self.pages.records,
            PageId::List => &mut self.pages.list,
            PageId::Scroll => &mut self.pages.scroll_demo,
            PageId::Lighting => &mut self.pages.lighting,
            PageId::Http => &mut self.pages.http,
            PageId::Server => &mut self.pages.server,
            PageId::Headless => &mut self.headless,
        }
    }

    pub fn snapshot(&self, page: PageId) -> PageSnapshot {
        let mut snapshot = PageSnapshot::default();
        for id in PageId::ALL {
            self.get(id).publish(&mut snapshot);
        }
        // The finger's state is the framework's: a page draws what the held lease says.
        snapshot.widgets.pressed = self.pages.pointers.pressed(PageId::Widgets.code());
        snapshot.scroll = self.get(page).frame();
        snapshot
    }

    pub fn enter(&mut self, page: PageId) {
        self.get_mut(page).on_enter();
    }

    pub fn leave(&mut self, page: PageId) {
        self.get_mut(page).on_leave();
    }

    /// Only the page on screen spends a frame.
    pub fn tick(&mut self, page: PageId, step_ms: u16) {
        self.get_mut(page).tick(step_ms);
    }

    pub fn remeasure(&mut self, page: PageId, layout: &Layout) {
        if layout.page() == page.code() {
            self.get_mut(page).remeasure(layout);
        }
    }
}

#[cfg(test)]
impl Services {
    pub(crate) fn widgets(&mut self) -> &mut WidgetsPage {
        &mut self.pages.widgets
    }

    pub(crate) fn text(&mut self) -> &mut TextPage {
        &mut self.pages.text
    }
}

impl NavService {
    /// The button's page bindings; a panel-less board has no page to turn.
    pub(super) fn from_anywhere(op: &InputIntent, state: &DeviceState) -> Option<BusinessIntent> {
        if !state.has_screen() || state.page() == PageId::Headless {
            return None;
        }
        match op.event {
            InputEvent::Button(ButtonEvent::Click) => {
                Some(BusinessIntent::Navigation(NavigationIntent::NextPage))
            }
            InputEvent::Button(ButtonEvent::LongPress) => Some(BusinessIntent::Navigation(
                NavigationIntent::Go(PageId::Menu.code()),
            )),
            _ => None,
        }
    }
}

const _: () = {
    // The page table and its descriptor must stay one row each; this is the compile-time half.
    fn _descriptor_is_total() {
        let _: fn(PageId) -> PageDescriptor = descriptor;
    }
};
