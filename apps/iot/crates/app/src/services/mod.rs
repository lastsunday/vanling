//! The product's services: `Service` is the business every platform shares, and the page layer is
//! `services::localpage`, chosen at its module declaration.

#[cfg(feature = "localpage")]
mod localpage;
#[cfg(not(feature = "localpage"))]
#[path = "localpage_off.rs"]
mod localpage;

#[cfg(feature = "localpage")]
pub use self::localpage::*;

pub mod audio;
pub mod headless;
pub mod http;
pub mod light;
pub mod nav;
pub mod network;
pub mod server;
pub mod settings;
pub mod speaker;

// The page layer; off, none of these modules exist.
#[cfg(feature = "localpage")]
pub mod advanced;
#[cfg(feature = "localpage")]
pub mod attitude;
#[cfg(feature = "localpage")]
pub mod camera;
#[cfg(feature = "localpage")]
pub mod chart;
#[cfg(feature = "localpage")]
pub mod data;
#[cfg(feature = "localpage")]
pub mod env;
#[cfg(feature = "localpage")]
pub mod extended;
#[cfg(feature = "localpage")]
pub mod feedback;
#[cfg(feature = "localpage")]
pub mod gesture;
#[cfg(feature = "localpage")]
pub mod input;
#[cfg(feature = "localpage")]
pub mod lighting;
#[cfg(feature = "localpage")]
pub mod list;
#[cfg(feature = "localpage")]
pub mod menu;
#[cfg(feature = "localpage")]
pub mod planner;
#[cfg(feature = "localpage")]
pub mod records;
#[cfg(feature = "localpage")]
pub mod scroll;
#[cfg(feature = "localpage")]
pub mod splash;
#[cfg(feature = "localpage")]
pub mod text;
#[cfg(feature = "localpage")]
pub mod widgets;

#[cfg(all(test, feature = "localpage"))]
mod testkit;
#[cfg(all(test, feature = "localpage"))]
mod tests;

use crate::shared::intent::{BusinessIntent, MenuIntent, NavigationIntent};
use crate::shared::model::{Command, DeviceState, Effects};

use self::audio::AudioService;
use self::headless::HeadlessService;
use self::http::HttpService;
use self::light::LightService;
use self::nav::NavService;
use self::network::NetworkService;
use self::server::ServerService;
use self::settings::SettingsService;
use self::speaker::SpeakerService;

/// One intent's owner: its own record settles first, then the answer says what the rest of the
/// device owes.
pub trait Service {
    /// Settles one business intent. No geometry: a value that came from the picture is already
    /// in the intent, and a box the page holds was measured in `LocalPage::remeasure`.
    fn apply(
        &mut self,
        _intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        (None, Effects::NONE)
    }
}

/// Every service this build has: the shared business plus the page layer, empty when
/// `localpage` is off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Services {
    nav: NavService,
    light: LightService,
    settings: SettingsService,
    audio: AudioService,
    speaker: SpeakerService,
    network: NetworkService,
    http: HttpService,
    server: ServerService,
    headless: HeadlessService,
    pages: localpage::Pages,
}

impl Services {
    /// Whether this build has page views and their input path.
    pub const PAGES: bool = cfg!(feature = "localpage");

    /// One arm per owner, exhaustive like `descriptor`; `Link` and `Network` are one domain.
    pub fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Navigation(_) => self.nav.apply(intent, state),
            BusinessIntent::Light { .. } => self.light.apply(intent, state),
            BusinessIntent::Link(_) | BusinessIntent::Network(_) => {
                self.network.apply(intent, state)
            }
            BusinessIntent::Http(_) => self.http.apply(intent, state),
            BusinessIntent::Web(_) => self.server.apply(intent, state),
            BusinessIntent::Audio(_) => self.audio.apply(intent, state),
            BusinessIntent::Playback(_) => self.speaker.apply(intent, state),
            BusinessIntent::Menu(MenuIntent::Choose { page }) => self.nav.apply(
                &BusinessIntent::Navigation(NavigationIntent::Go(*page)),
                state,
            ),
            BusinessIntent::Lighting(_) => self.pages.apply_lighting(intent, state),
            BusinessIntent::Settings(_) | BusinessIntent::Clipboard(_) => {
                self.settings.apply(intent, state)
            }
        }
    }
}
