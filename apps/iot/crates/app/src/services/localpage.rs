//! The panel's page model, compiled only for `localpage`: what a page declares, how it is
//! measured, and the one table that names the page on screen.

use crate::shared::intent::{BusinessIntent, InputIntent, NavigationIntent};
use crate::shared::model::DeviceState;
use crate::shared::route::PageId;
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot};
use crate::shared::surface::Panel;
#[cfg(all(test, feature = "localpage"))]
use crate::shared::surface::{finish, headless};
use crate::shared::text::TextPageData;
use crate::shared::ui::interaction::pointer::{Picture, Pointers};
use crate::shared::ui::interaction::target::Target;
use iot_core::drivers::input::{ButtonEvent, InputEvent};
use iot_core::ui::Layout;

pub use iot_ui_core::shared::pages::layer::{
    LocalPage, PageDescriptor, REPAINT_FLOOR_MS, scroll_of,
};

#[path = "advanced/mod.rs"]
pub mod advanced;
#[path = "attitude/mod.rs"]
pub mod attitude;
#[path = "camera/mod.rs"]
pub mod camera;
#[path = "chart/mod.rs"]
pub mod chart;
#[path = "clock.rs"]
pub mod clock;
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
#[path = "video/mod.rs"]
pub mod video;
#[path = "widgets/mod.rs"]
pub mod widgets;

use super::Services;
use super::audio::AudioPage;
use super::files::FilesService;
use super::headless::HeadlessService;
use super::http::HttpPage;
use super::lighting::LightingPage;
use super::nav::NavService;
use super::network::NetworkService;
use super::rgb::RgbPage;
use super::server::ServerPage;
use super::speaker::SpeakerPage;
use super::system::SystemPage;

use self::advanced::AdvancedPage;
use self::attitude::AttitudePage;
use self::camera::CameraPage;
use self::chart::ChartPage;
use self::clock::ClockPage;
use self::data::DataPage;
use self::env::EnvPage;
use self::extended::ExtendedPage;
use self::feedback::FeedbackPage;
use self::input::InputPage;
use self::list::ListPage;
use self::menu::MenuPage;
use self::planner::PlannerPage;
use self::records::RecordsPage;
use self::scroll::ScrollDemoPage;
use self::splash::SplashPage;
use self::text::TextPage;
use self::video::VideoPage;
use self::widgets::WidgetsPage;

/// Test-only: what the painter would hand the next input.
#[cfg(all(test, feature = "localpage"))]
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

/// One exhaustive match: a page with no descriptor does not compile.
pub fn descriptor(page: PageId) -> PageDescriptor {
    match page {
        PageId::Menu => MenuPage::descriptor(),
        PageId::Input => InputPage::descriptor(),
        PageId::Attitude => AttitudePage::descriptor(),
        PageId::Audio => AudioPage::descriptor(),
        PageId::Speaker => SpeakerPage::descriptor(),
        PageId::Camera => CameraPage::descriptor(),
        PageId::Network => NetworkService::descriptor(),
        PageId::Splash => SplashPage::descriptor(),
        PageId::Env => EnvPage::descriptor(),
        PageId::Clock => ClockPage::descriptor(),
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
        PageId::Rgb => RgbPage::descriptor(),
        PageId::Video => VideoPage::descriptor(),
        PageId::Files => FilesService::descriptor(),
        PageId::Http => HttpPage::descriptor(),
        PageId::Server => ServerPage::descriptor(),
        PageId::Headless => HeadlessService::descriptor(),
    }
}

/// The footer is the panel's own; a camera frame arrives outside this dispatch.
pub fn paint(page: PageId, snapshot: &FrameSnapshot, panel: &mut Panel<'_>) {
    let descriptor = descriptor(page);
    panel.view(snapshot, descriptor.view());
}

/// Private to the page layer: services that outlive it stay on [`Services`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Pages {
    pointers: Pointers,
    menu: MenuPage,
    audio: AudioPage,
    speaker: SpeakerPage,
    input: InputPage,
    attitude: AttitudePage,
    camera: CameraPage,
    splash: SplashPage,
    env: EnvPage,
    clock: ClockPage,
    text: TextPage,
    video: VideoPage,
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
    rgb: RgbPage,
    http: HttpPage,
    server: ServerPage,
    system: SystemPage,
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
            PageId::Audio => &self.pages.audio,
            PageId::Speaker => &self.pages.speaker,
            PageId::Camera => &self.pages.camera,
            PageId::Network => &self.network,
            PageId::Splash => &self.pages.splash,
            PageId::Env => &self.pages.env,
            PageId::Clock => &self.pages.clock,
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
            PageId::Rgb => &self.pages.rgb,
            PageId::Video => &self.pages.video,
            PageId::Files => &self.files,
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
            PageId::Audio => &mut self.pages.audio,
            PageId::Speaker => &mut self.pages.speaker,
            PageId::Camera => &mut self.pages.camera,
            PageId::Network => &mut self.network,
            PageId::Splash => &mut self.pages.splash,
            PageId::Env => &mut self.pages.env,
            PageId::Clock => &mut self.pages.clock,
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
            PageId::Rgb => &mut self.pages.rgb,
            PageId::Video => &mut self.pages.video,
            PageId::Files => &mut self.files,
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

    pub(crate) fn text_load(&mut self, data: &TextPageData) {
        self.pages.text.load_document(data);
    }

    pub(crate) fn text_clear(&mut self) {
        self.pages.text.clear_document();
    }

    pub(crate) fn text_next_requested(&mut self) -> bool {
        self.pages.text.take_next_request()
    }
}

#[cfg(all(test, feature = "localpage"))]
impl Services {
    pub(crate) fn widgets(&mut self) -> &mut WidgetsPage {
        &mut self.pages.widgets
    }

    pub(crate) fn text(&mut self) -> &mut TextPage {
        &mut self.pages.text
    }
}

impl NavService {
    /// The button's page bindings; a build without page views has no page to turn.
    pub(super) fn from_anywhere(op: &InputIntent, state: &DeviceState) -> Option<BusinessIntent> {
        if state.page() == PageId::Headless {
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
