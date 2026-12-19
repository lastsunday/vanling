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

/// Columns the footer waveform keeps from the capture or playback ring.
pub const STATUS_WAVE_COLUMNS: usize = 32;

/// What the always-on footer band draws, copied once per frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusSnapshot {
    pub recording: bool,
    pub camera: bool,
    pub playing: bool,
    pub muted: bool,
    /// Oldest to newest scope heights; capture wins while both run, otherwise playback.
    pub waveform: [u8; STATUS_WAVE_COLUMNS],
}

impl StatusSnapshot {
    /// Only a live capture or a sounding output animates the band.
    pub fn animating(&self) -> bool {
        self.recording || self.playing
    }

    pub fn is_empty(&self) -> bool {
        !self.recording && !self.camera && !self.playing && !self.muted
    }
}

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
    /// Oldest to newest output peaks for the footer wave.
    pub peaks: [u8; iot_core::drivers::mixer::PLAYBACK_PEAK_COLUMNS],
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
            peaks: self.playback.view.peaks,
        }
    }

    pub(crate) fn status_snapshot(&self) -> StatusSnapshot {
        let recording = self.audio.phase == AudioPhase::Recording;
        let playing = self.playback.phase == PlaybackPhase::Playing;
        let waveform = if recording {
            self.audio
                .view
                .live
                .envelope
                .recent_scope::<STATUS_WAVE_COLUMNS>()
        } else if playing {
            let mut wave = [0u8; STATUS_WAVE_COLUMNS];
            let len = self.playback.view.peaks.len().min(STATUS_WAVE_COLUMNS);
            wave[..len].copy_from_slice(&self.playback.view.peaks[..len]);
            wave
        } else {
            [0; STATUS_WAVE_COLUMNS]
        };
        StatusSnapshot {
            recording,
            camera: self.camera_active,
            playing,
            muted: self.playback.muted,
            waveform,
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
pub use self::web::{
    FIELD_ALL, STATE_BYTES, WebLight, WebRecording, WebState, diff_message, field_mask,
    fields_mask, full_message,
};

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
    pub status: StatusSnapshot,
    pub clipboard: Clipboard,
}

impl FrameSnapshot {
    pub fn animating(&self) -> bool {
        self.pages.animating(self.page)
            || self.status.animating()
            || (self.page == PageId::Http && self.http.is_running())
    }
}
