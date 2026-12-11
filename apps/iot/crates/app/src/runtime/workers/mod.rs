//! The vocabulary the coordinator and its workers share: one file per worker, plus the loop a
//! feature runs. Adding one adds a file, a `register`, and a `Runtime` field; reports go back as
//! intents, and `wifi` only decides whether they are answered.

mod http;
#[cfg(any(feature = "wifi", test))]
pub(crate) mod http_lane;
mod inbox;
mod input;
mod network;
mod playback;
mod web;

pub use self::http::{Http, HttpLane};
pub use self::inbox::{Inbox, Retained};
pub use self::input::{CaptureWindow, Input, SharedDemand};
pub(crate) use self::network::COMMAND_SLOTS;
pub use self::network::{Network, NetworkInbox, PageWatch, Scan};
pub use self::playback::{FeedWake, Playback, PlaybackQueue};
pub use self::web::Web;
