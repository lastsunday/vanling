//! The vocabulary the coordinator and its workers share: one file per worker, plus the loop a
//! feature runs. Adding one adds a file, a `register`, and a `Runtime` field; reports go back as
//! intents, and `wifi` only decides whether they are answered.

mod cell;
mod http;
#[cfg(any(feature = "wifi", test))]
pub(crate) mod http_lane;
mod inbox;
mod input;
mod media;
mod network;
mod playback;
pub mod sensors;
mod web;

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;

/// A media request turned a lane on or off from outside the state diff: the frame loop would
/// otherwise stay parked and never draw the stream the browser just asked for.
pub type MediaWake = Signal<CriticalSectionRawMutex, ()>;

pub use self::cell::SpinCell;
pub use self::http::{Http, HttpLane};
pub use self::inbox::{Inbox, Retained};
pub use self::input::{CaptureWindow, Input, SharedDemand};
pub use self::media::{Media, MediaQueue};
pub(crate) use self::network::COMMAND_SLOTS;
pub use self::network::{Network, NetworkInbox, PageWatch, Scan, SntpControl};
pub use self::playback::{FeedWake, Playback, PlaybackQueue};
pub use self::web::Web;
