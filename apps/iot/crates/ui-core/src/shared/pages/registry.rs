//! Page-id to shared declaration dispatch: the device's renderer and the browser WASM build use
//! this one mapping, so both layout and paint from the same snapshot.

use crate::shared::route::PageId;
use crate::shared::snapshot::{FrameSnapshot, PageContext};
use crate::ui::{Children, Ui};

use super::layer::LocalPage;
use super::{
    advanced, attitude, audio, camera, chart, clock, data, env, extended, feedback, files, http,
    input, lighting, list, menu, network, planner, records, rgb, scroll, server, speaker, splash,
    system, text, video, widgets,
};

/// Lays out one page from the snapshot using the page's shared declaration.
pub fn view(page: PageId, snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    match page {
        PageId::Menu => <menu::MenuPage as LocalPage>::view(snapshot, ui),
        PageId::Input => <input::InputPage as LocalPage>::view(snapshot, ui),
        PageId::Attitude => <attitude::AttitudePage as LocalPage>::view(snapshot, ui),
        PageId::Audio => <audio::localpage::AudioPage as LocalPage>::view(snapshot, ui),
        PageId::Speaker => <speaker::localpage::SpeakerPage as LocalPage>::view(snapshot, ui),
        PageId::Camera => <camera::CameraPage as LocalPage>::view(snapshot, ui),
        PageId::Network => {
            let ctx = PageContext::capture(snapshot, ui, false);
            ui.focus(0);
            network::root::root(&ctx).build(ui);
        }
        PageId::Splash => <splash::SplashPage as LocalPage>::view(snapshot, ui),
        PageId::Env => <env::EnvPage as LocalPage>::view(snapshot, ui),
        PageId::Clock => <clock::ClockPage as LocalPage>::view(snapshot, ui),
        PageId::System => <system::localpage::SystemPage as LocalPage>::view(snapshot, ui),
        PageId::Text => <text::TextPage as LocalPage>::view(snapshot, ui),
        PageId::Widgets => <widgets::WidgetsPage as LocalPage>::view(snapshot, ui),
        PageId::Advanced => <advanced::AdvancedPage as LocalPage>::view(snapshot, ui),
        PageId::Feedback => <feedback::FeedbackPage as LocalPage>::view(snapshot, ui),
        PageId::Extended => <extended::ExtendedPage as LocalPage>::view(snapshot, ui),
        PageId::Chart => <chart::ChartPage as LocalPage>::view(snapshot, ui),
        PageId::Data => <data::DataPage as LocalPage>::view(snapshot, ui),
        PageId::Planner => <planner::PlannerPage as LocalPage>::view(snapshot, ui),
        PageId::Records => <records::RecordsPage as LocalPage>::view(snapshot, ui),
        PageId::List => <list::ListPage as LocalPage>::view(snapshot, ui),
        PageId::Scroll => <scroll::ScrollDemoPage as LocalPage>::view(snapshot, ui),
        PageId::Lighting => <lighting::page::LightingPage as LocalPage>::view(snapshot, ui),
        PageId::Rgb => <rgb::page::RgbPage as LocalPage>::view(snapshot, ui),
        PageId::Video => <video::VideoPage as LocalPage>::view(snapshot, ui),
        PageId::Files => <files::FilesPage as LocalPage>::view(snapshot, ui),
        PageId::Http => <http::page::HttpPage as LocalPage>::view(snapshot, ui),
        PageId::Server => <server::page::ServerPage as LocalPage>::view(snapshot, ui),
        PageId::Headless => {}
    }
}

/// The page's own ground colour, where its declaration overrides the theme paper.
pub fn ground(page: PageId) -> Option<crate::color::Rgb> {
    match page {
        PageId::Camera | PageId::Network | PageId::Video => Some(crate::color::Rgb(0, 0, 0)),
        _ => None,
    }
}

/// The page's shared declaration as a plain `View` function pointer for the device surface.
pub fn page_view(page: PageId) -> crate::shared::surface::View {
    view_fn(page)
}

fn view_fn(page: PageId) -> crate::shared::surface::View {
    macro_rules! page_view {
        ($ty:ty) => {{
            fn view_fn<'a, 's>(snapshot: &FrameSnapshot, ui: &mut Ui<'a, 's>) {
                <$ty as LocalPage>::view(snapshot, ui)
            }
            view_fn
        }};
    }
    match page {
        PageId::Menu => page_view!(menu::MenuPage),
        PageId::Input => page_view!(input::InputPage),
        PageId::Attitude => page_view!(attitude::AttitudePage),
        PageId::Audio => page_view!(audio::localpage::AudioPage),
        PageId::Speaker => page_view!(speaker::localpage::SpeakerPage),
        PageId::Camera => page_view!(camera::CameraPage),
        PageId::Network => |snapshot, ui| {
            let ctx = PageContext::capture(snapshot, ui, false);
            ui.focus(0);
            network::root::root(&ctx).build(ui);
        },
        PageId::Splash => page_view!(splash::SplashPage),
        PageId::Env => page_view!(env::EnvPage),
        PageId::Clock => page_view!(clock::ClockPage),
        PageId::System => page_view!(system::localpage::SystemPage),
        PageId::Text => page_view!(text::TextPage),
        PageId::Widgets => page_view!(widgets::WidgetsPage),
        PageId::Advanced => page_view!(advanced::AdvancedPage),
        PageId::Feedback => page_view!(feedback::FeedbackPage),
        PageId::Extended => page_view!(extended::ExtendedPage),
        PageId::Chart => page_view!(chart::ChartPage),
        PageId::Data => page_view!(data::DataPage),
        PageId::Planner => page_view!(planner::PlannerPage),
        PageId::Records => page_view!(records::RecordsPage),
        PageId::List => page_view!(list::ListPage),
        PageId::Scroll => page_view!(scroll::ScrollDemoPage),
        PageId::Lighting => page_view!(lighting::page::LightingPage),
        PageId::Rgb => page_view!(rgb::page::RgbPage),
        PageId::Video => page_view!(video::VideoPage),
        PageId::Files => page_view!(files::FilesPage),
        PageId::Http => page_view!(http::page::HttpPage),
        PageId::Server => page_view!(server::page::ServerPage),
        PageId::Headless => |_, _| {},
    }
}
