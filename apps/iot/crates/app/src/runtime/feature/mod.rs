//! The workers themselves, one module per feature: each owns the I/O its feature drives and
//! reports upward as intents. The shared vocabulary lives in [`crate::runtime::workers`]; a
//! feature may reach for it, never the other way around.

pub mod files;
pub mod input;
pub mod media;
#[cfg(feature = "wifi")]
pub mod network;
pub(crate) mod playback;
pub mod recording;
pub mod remote;
#[cfg(any(test, feature = "wifi"))]
pub(crate) mod settings;
pub mod storage;
pub(crate) mod system_log;
pub(crate) mod voice;
