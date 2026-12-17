//! The frame snapshot: everything one frame of pages draws from, extracted together so the
//! render layer never borrows the state it paints.

use crate::shared::i18n::Lang;
use crate::shared::model::DeviceState;
use crate::shared::model::{
    AudioPhase, Backed, Backlight, Clipboard, GlassBreath, Glow, Health, HttpState, PlaybackPhase,
    ServerState,
};
use crate::shared::route::PageId;
use iot_core::demand::EffectiveDemand;
use iot_core::drivers::audio::AudioEnvelope;
use iot_core::drivers::input::{FingerLast, MAX_TRACKED_POINTS};
use iot_core::drivers::motion::{MotionCapabilities, MotionCounts, MotionSample};
use iot_core::drivers::network::{ApList, LinkStatus};
use iot_core::drivers::playback::Sound;
use iot_core::drivers::surface::MAX_LIGHTS;
use iot_core::ui::ThemeId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AudioSnapshot {
    pub phase: AudioPhase,
    pub envelope: AudioEnvelope,
    pub elapsed_ms: u32,
    pub restarts: u16,
    /// A-weighted, in LSB, slow-tracked.
    pub dba_lsb: u16,
    pub health: Health,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlaybackSnapshot {
    pub phase: PlaybackPhase,
    pub sound: Sound,
    pub muted: bool,
    pub plays: u16,
    pub dropped: u16,
    pub health: Health,
}

impl DeviceState {
    pub(crate) fn audio_snapshot(&self) -> AudioSnapshot {
        let shown = match self.audio.phase {
            AudioPhase::Stopped => &self.audio.view.captured,
            AudioPhase::Recording | AudioPhase::Idle => &self.audio.view.live,
        };
        AudioSnapshot {
            phase: self.audio.phase,
            envelope: shown.envelope,
            elapsed_ms: shown.elapsed_ms,
            restarts: shown.restarts,
            dba_lsb: shown.dba_lsb,
            health: self.audio.health,
        }
    }

    pub(crate) fn playback_snapshot(&self) -> PlaybackSnapshot {
        PlaybackSnapshot {
            phase: self.playback.phase,
            sound: self.playback.sound,
            muted: self.playback.muted,
            plays: self.playback.view.plays,
            dropped: self.playback.view.dropped,
            health: self.playback.health,
        }
    }
}

/// Zero outside breathing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BreathSnapshot {
    pub period_ms: u16,
    pub hue_period_ms: u16,
    pub hue_span: u8,
    pub group_len: u8,
    pub min_brightness: u8,
    pub max_brightness: u8,
    pub saturation: u8,
}

/// Mode `0` off, `1` breathing, `2` solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightSnapshot {
    pub mode: u8,
    pub brightness: u8,
    pub hue: u8,
    pub breath: BreathSnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TouchSnapshot {
    pub taps: u8,
    pub presses: u8,
    pub long_presses: u8,
    pub ghost: u8,
    pub points: [Option<(u16, u16)>; MAX_TRACKED_POINTS],
    pub live_dir: [u8; MAX_TRACKED_POINTS],
    pub two_finger_runs: u8,
    pub frames: u16,
    pub finger: [FingerLast; MAX_TRACKED_POINTS],
    pub held_ms: u16,
    pub swipes: u8,
    pub last_swipe_dir: u8,
    pub last_swipe_dist: u16,
    pub last_gesture_origin: Option<(u16, u16)>,
    pub last_gesture_end: Option<(u16, u16)>,
    /// Last raw chip gesture id (`0x10` up / `0x14` left / `0x18` down / `0x1C` right on
    /// the FT5x06 family), `0` when none.
    pub chip_gesture_id: u8,
}

#[cfg(feature = "localpage")]
mod page;
#[cfg(not(feature = "localpage"))]
#[path = "none.rs"]
mod page;
mod web;

pub use self::page::*;
pub use self::web::{FIELD_ALL, STATE_BYTES, WebLight, WebState, field_mask, fields_mask};

/// Extracted so a renderer holds no reference into the state. `demand` stays because the
/// screen gates repaint and camera cadence on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameSnapshot {
    pub touch: TouchSnapshot,
    pub demand: EffectiveDemand,
    pub lights: [LightSnapshot; MAX_LIGHTS],
    /// The alarm's breath, else the page's own, else none.
    pub glass_breath: Option<GlassBreath>,
    pub backlight: Backlight,
    pub glow: Glow,
    pub page: PageId,
    pub backed: Backed,
    pub lang: Lang,
    pub theme: ThemeId,
    pub steady: bool,
    pub link: LinkStatus,
    pub mac: Option<[u8; 6]>,
    pub aps: Option<ApList>,
    pub http: HttpState,
    pub server: ServerState,
    pub pages: PageSnapshot,
    pub motion: Option<MotionSample>,
    pub motion_counts: MotionCounts,
    pub motion_caps: MotionCapabilities,
    pub audio: AudioSnapshot,
    pub playback: PlaybackSnapshot,
    pub clipboard: Clipboard,
}

impl FrameSnapshot {
    pub fn animating(&self) -> bool {
        self.pages.animating(self.page) || (self.page == PageId::Http && self.http.is_running())
    }
}
