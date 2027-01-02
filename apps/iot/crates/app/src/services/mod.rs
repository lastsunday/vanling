//! The product's services: `Service` is the business every platform shares, and the page layer is
//! `services::localpage`, chosen at its module declaration.

#[cfg(feature = "page-model")]
mod localpage;
#[cfg(not(feature = "page-model"))]
#[path = "localpage_off.rs"]
mod localpage;

#[cfg(feature = "page-model")]
pub use self::localpage::*;

pub mod audio;
pub mod certificate;
pub mod display;
pub mod files;
pub mod headless;
pub mod http;
pub mod light;
pub mod lighting;
pub mod media;
pub mod nav;
pub mod network;
pub mod recording;
pub mod rgb;
pub mod server;
pub mod settings;
pub mod speaker;
pub mod system;

#[cfg(all(test, feature = "localpage"))]
pub(crate) mod testkit;
#[cfg(all(test, feature = "localpage"))]
mod tests;

use crate::shared::intent::{BusinessIntent, MenuIntent, NavigationIntent};
use crate::shared::model::{Command, DeviceState, Effects, FilePath};
#[cfg(feature = "page-model")]
pub use iot_ui_core::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage};
pub use iot_ui_core::shared::service::Service;

use self::audio::AudioService;
use self::certificate::CertificateService;
use self::display::DisplayService;
use self::files::{FilesFailure, FilesPageListing, FilesService};
use self::headless::HeadlessService;
use self::http::HttpService;
use self::light::LightService;
use self::lighting::LightingService;
use self::localpage::Pages;
use self::media::MediaService;
use self::nav::NavService;
use self::network::NetworkService;
use self::recording::RecordingService;
use self::server::ServerService;
use self::settings::SettingsService;
use self::speaker::SpeakerService;
use self::system::SystemService;

/// Every service this build has: the shared business plus the page layer, empty when
/// `page-model` is off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Services {
    nav: NavService,
    light: LightService,
    lighting: LightingService,
    media: MediaService,
    settings: SettingsService,
    audio: AudioService,
    certificate: CertificateService,
    display: DisplayService,
    files: FilesService,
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
    pub const PAGES: bool = cfg!(feature = "page-model");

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
            BusinessIntent::Display(_) => self.display.apply(intent, state),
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
            BusinessIntent::Files(_) => self.files.apply(intent, state),
            BusinessIntent::Media(_) => self.media.apply(intent, state),
        }
    }

    pub(crate) fn files_apply_listing(&mut self, listing: FilesPageListing) {
        self.files.apply_listing(listing);
    }

    pub(crate) fn files_apply_failure(&mut self, failure: FilesFailure) {
        self.files.apply_failure(failure);
    }

    pub(crate) fn files_listing_target(&self) -> Option<(FilePath, u16)> {
        self.files.listing_target()
    }

    pub(crate) fn files_take_reload(&mut self) -> Option<(FilePath, u16)> {
        self.files.take_reload()
    }

    pub(crate) fn files_sync_playing(&mut self, playing: Option<u8>) {
        self.files.sync_playing(playing);
    }

    pub(crate) fn files_sync_media(&mut self, path: Option<FilePath>) {
        self.files.sync_media(path);
    }

    pub(crate) fn files_request_reload(&mut self) {
        self.files.request_reload();
    }
}
