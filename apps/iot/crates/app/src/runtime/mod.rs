//! The tasks beside the model: the coordinator, the workers it drives, and the I/O each owns.
//! A worker reports upward as an intent and is asked downward by a command.

pub(crate) mod coordinator;
pub mod feature;
pub(crate) mod system;
pub mod workers;

use crate::runtime::feature::input::IntentBus;
use crate::runtime::feature::remote::RemoteHub;
use crate::runtime::workers::sensors::SensorClock;
use crate::runtime::workers::{CaptureWindow, FeedWake, Media, MediaWake, Network, Playback, Web};
use iot_core::boot::Readiness;

/// Built once by the entry and passed down: held in its own `static`, never reached through a
/// module path, so a signature says which handles a function uses and a test can build its own.
pub struct Runtime {
    /// Input and the workers report upward here; the coordinator drains it once per frame.
    pub bus: IntentBus,
    /// The newest microphone window: the audio driver's sink and the coordinator's pull.
    pub capture: CaptureWindow,
    /// The panel's commands, the page it shows, and the list coming back.
    pub network: Network,
    /// The speaker's commands and its feeder's wake.
    pub playback: Playback,
    /// Local file reading and playback commands for the media worker.
    pub media: Media,
    /// The state the browser reads, published by the coordinator.
    pub web: Web,
    pub feed_wake: FeedWake,
    /// A browser turned a media lane on or off; the frame loop draws the stream it asked for.
    pub media_wake: MediaWake,
    /// What this boot has proved; the watchdog feeder reads it.
    pub readiness: Readiness,
    /// The remote-screen views: transport, input and render share one handle per entry.
    pub remote: RemoteHub,
    /// Coordinator → sensor worker: write this civil time to the RTC.
    pub sensor_clock: SensorClock,
}

impl Runtime {
    pub const fn new() -> Self {
        Self {
            bus: IntentBus::new(),
            capture: CaptureWindow::new(),
            network: Network::new(),
            playback: Playback::new(),
            media: Media::new(),
            web: Web::new(),
            feed_wake: FeedWake::new(),
            media_wake: MediaWake::new(),
            readiness: Readiness::new(),
            remote: RemoteHub::new(),
            sensor_clock: SensorClock::new(),
        }
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}
