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
pub mod certificate;
pub mod headless;
pub mod http;
pub mod light;
pub mod lighting;
pub mod nav;
pub mod network;
pub mod recording;
pub mod server;
pub mod settings;
pub mod speaker;
pub mod system;

#[cfg(all(test, feature = "localpage"))]
mod testkit;
#[cfg(all(test, feature = "localpage"))]
mod tests;

use crate::shared::intent::{BusinessIntent, MenuIntent, NavigationIntent};
use crate::shared::model::{Command, DeviceState, Effects};

use self::audio::AudioService;
use self::certificate::CertificateService;
use self::headless::HeadlessService;
use self::http::HttpService;
use self::light::LightService;
use self::lighting::LightingService;
use self::localpage::Pages;
use self::nav::NavService;
use self::network::NetworkService;
use self::recording::RecordingService;
use self::server::ServerService;
use self::settings::SettingsService;
use self::speaker::SpeakerService;
use self::system::SystemService;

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
    lighting: LightingService,
    settings: SettingsService,
    audio: AudioService,
    certificate: CertificateService,
    speaker: SpeakerService,
    recording: RecordingService,
    network: NetworkService,
    http: HttpService,
    server: ServerService,
    headless: HeadlessService,
    system: SystemService,
    pages: Pages,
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
            BusinessIntent::Certificate(_) => self.certificate.apply(intent, state),
            BusinessIntent::Audio(_) => self.audio.apply(intent, state),
            BusinessIntent::Playback(_) => self.speaker.apply(intent, state),
            BusinessIntent::Recording(_) => self.recording.apply(intent, state),
            BusinessIntent::System(_) => self.system.apply(intent, state),
            BusinessIntent::Menu(MenuIntent::Choose { page }) => self.nav.apply(
                &BusinessIntent::Navigation(NavigationIntent::Go(*page)),
                state,
            ),
            BusinessIntent::Lighting(_) => self.lighting.apply(intent, state),
            BusinessIntent::Settings(_) | BusinessIntent::Clipboard(_) => {
                self.settings.apply(intent, state)
            }
        }
    }
}
