//! The media lanes as a browser sees them: connect, ask, and judge what comes back. A frame is held to
//! what pixels alone can decide — geometry, that the picture is there, and that its colour moves where
//! its brightness does. Every check exits non-zero rather than asking someone to look at a screen.

use iot_core::drivers::media::ResourceTier;
use std::path::PathBuf;

mod audio;
mod checks;
mod session;
mod video;

#[cfg(test)]
mod tests;

pub use checks::run;

const LANE_AUDIO_OUT: u8 = 0x11;
const LANE_AUDIO_IN: u8 = 0x12;
const LANE_VIDEO_OUT: u8 = 0x13;
/// Browser → device: `[0x17, w_hi, w_lo, h_hi, h_lo, jpeg]`.
const LANE_VIDEO_IN: u8 = 0x17;
const LANE_AUDIO_FILE: u8 = 0x15;
const MIC_HZ: f64 = 16_000.0;

pub struct Options {
    pub host: String,
    pub port: u16,
    pub key: String,
    pub ca: Option<PathBuf>,
    pub secs: f64,
    pub out: Option<PathBuf>,
    /// Page to put the device on before asking, so a run can hold the Camera page or any other.
    pub page: Option<String>,
    /// Resource tier asked of the device stream (`video`/`page`) or browser uplink (`remote`).
    /// Left out, the device keeps the tier its own page last asked for.
    pub tier: Option<ResourceTier>,
}
