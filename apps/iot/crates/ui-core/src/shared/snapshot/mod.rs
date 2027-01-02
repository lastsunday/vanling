//! The frame snapshot: everything one frame of pages draws from, extracted together so the
//! render layer never borrows the state it paints.

use crate::color::Rgb;
use crate::demand::EffectiveDemand;
use crate::drivers::audio::AudioEnvelope;
use crate::drivers::camera::CameraSnapshot;
use crate::drivers::input::{FingerLast, MAX_TRACKED_POINTS};
use crate::drivers::motion::{MotionCapabilities, MotionCounts, MotionSample};
use crate::drivers::network::{ApList, LinkStatus};
use crate::drivers::playback::Sound;
use crate::drivers::surface::{FpsSource, MAX_LIGHTS};
use crate::shared::i18n::Lang;
use crate::shared::model::DeviceState;
use crate::shared::model::{
    AudioPhase, Backed, Backlight, CertificateState, Clipboard, ClockWrite, DeviceFacts,
    DiagnosticsState, GlassBreath, Glow, Health, HttpState, InputMark, LinkMark, LocalMediaState,
    LogConfig, MAX_RECORDINGS, PlaybackPhase, RecordingSummary, ServerState, SntpServer, SntpSync,
    SurfaceRole, TimeOfDay, UtcOffset,
};
use crate::shared::route::PageId;
use crate::ui::ThemeId;

/// Columns the footer waveform keeps from each ring.
pub const STATUS_WAVE_COLUMNS: usize = 32;

/// What the always-on footer band draws, copied once per frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusSnapshot {
    pub recording: bool,
    pub camera: bool,
    pub playing: bool,
    /// A microphone poll landed within the footer's live window.
    pub mic_live: bool,
    /// A speaker peak poll landed within the footer's live window.
    pub speaker_live: bool,
    pub muted: bool,
    /// The device web server answers.
    pub serving: bool,
    /// The answered listener speaks TLS.
    pub tls: bool,
    /// Seconds left on an automatic pause; zero outside a live pause.
    pub resume_secs: u16,
    pub upload: bool,
    pub download: bool,
    pub input: Option<InputMark>,
    pub input_alpha: u8,
    pub link_notice: Option<LinkMark>,
    pub link_alpha: u8,
    pub clock: Option<TimeOfDay>,
    pub link: Option<LinkMark>,
    /// Roll, pitch and yaw in tenths when the motion sample is valid.
    pub attitude: Option<[i16; 3]>,
    /// Oldest to newest output peaks, independent of the capture side.
    pub playback_wave: [u8; STATUS_WAVE_COLUMNS],
    /// Oldest to newest capture scope heights, independent of playback.
    pub recording_wave: [u8; STATUS_WAVE_COLUMNS],
}

/// The footer's levelling dot only moves in quarter-slot steps; raw sensor noise must not earn
/// a repaint while the drawn dot stays put.
pub(crate) fn attitude_offset(deg_x10: i16) -> isize {
    let value = i32::from(deg_x10).clamp(-450, 450);
    let magnitude = value.abs();
    let offset = if magnitude < 75 {
        0
    } else {
        ((magnitude + 75) / 150).min(3)
    };
    if value < 0 {
        -offset as isize
    } else {
        offset as isize
    }
}

impl StatusSnapshot {
    /// Whether the footer draws the same picture for both statuses. The clock prints only
    /// hours and minutes, so its seconds must not wake a repaint or a scene patch.
    pub fn footer_eq(&self, other: &Self) -> bool {
        let clock = |time: Option<TimeOfDay>| time.map(|t| (t.hour % 24, t.minute % 60));
        let attitude =
            |tilt: Option<[i16; 3]>| tilt.map(|t| (attitude_offset(t[0]), attitude_offset(t[1])));
        self.recording == other.recording
            && self.camera == other.camera
            && self.playing == other.playing
            && self.mic_live == other.mic_live
            && self.speaker_live == other.speaker_live
            && self.muted == other.muted
            && self.serving == other.serving
            && self.tls == other.tls
            && self.resume_secs == other.resume_secs
            && self.upload == other.upload
            && self.download == other.download
            && self.input == other.input
            && self.input_alpha == other.input_alpha
            && self.link_notice == other.link_notice
            && self.link_alpha == other.link_alpha
            && clock(self.clock) == clock(other.clock)
            && self.link == other.link
            && attitude(self.attitude) == attitude(other.attitude)
            && self.playback_wave == other.playback_wave
            && self.recording_wave == other.recording_wave
    }

    /// A live capture or sounding output, or a waveform endpoint that reported recently.
    pub fn animating(&self) -> bool {
        self.recording || self.playing || self.mic_live || self.speaker_live
    }

    pub fn is_empty(&self) -> bool {
        !self.animating()
            && !self.camera
            && !self.muted
            && !self.serving
            && !self.tls
            && self.resume_secs == 0
            && !self.upload
            && !self.download
            && self.input.is_none()
            && self.link_notice.is_none()
            && self.clock.is_none()
            && self.link.is_none()
            && self.attitude.is_none()
            && self.playback_wave == [0; STATUS_WAVE_COLUMNS]
            && self.recording_wave == [0; STATUS_WAVE_COLUMNS]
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
    pub volume: u8,
    pub plays: u16,
    pub dropped: u16,
    pub health: Health,
    /// Oldest to newest output peaks for the footer wave.
    pub peaks: [u8; crate::drivers::mixer::PLAYBACK_PEAK_COLUMNS],
}

/// The saved recordings as the Audio page lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RecordingSnapshot {
    pub items: [RecordingSummary; MAX_RECORDINGS],
    pub len: u8,
    pub active: bool,
    pub playing: Option<u8>,
}

impl RecordingSnapshot {
    pub fn items(&self) -> &[RecordingSummary] {
        &self.items[..usize::from(self.len)]
    }
}

impl DeviceState {
    pub fn recording_snapshot(&self) -> RecordingSnapshot {
        let mut items = [RecordingSummary::default(); MAX_RECORDINGS];
        let source = self.recording.items();
        items[..source.len()].copy_from_slice(source);
        RecordingSnapshot {
            items,
            len: source.len() as u8,
            active: self.recording.active,
            playing: self.recording.playing,
        }
    }

    pub fn audio_snapshot(&self) -> AudioSnapshot {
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

    pub fn playback_snapshot(&self) -> PlaybackSnapshot {
        PlaybackSnapshot {
            phase: self.playback.phase,
            sound: self.playback.sound,
            muted: self.playback.muted,
            volume: self.playback.volume,
            plays: self.playback.view.plays,
            dropped: self.playback.view.dropped,
            health: self.playback.health,
            peaks: self.playback.view.peaks,
        }
    }

    pub fn status_snapshot(&self) -> StatusSnapshot {
        let recording = self.audio.phase == AudioPhase::Recording;
        let playing =
            self.playback.phase == PlaybackPhase::Playing || self.recording.playing.is_some();
        let link = if self.backed.network {
            match LinkMark::of(self.network.link.phase) {
                LinkMark::Off => None,
                mark => Some(mark),
            }
        } else {
            None
        };
        let mic_live = self.status.mic_live();
        let speaker_live = self.status.speaker_live();
        let recording_wave = if mic_live {
            self.audio
                .view
                .live
                .envelope
                .recent_scope::<STATUS_WAVE_COLUMNS>()
        } else {
            [0; STATUS_WAVE_COLUMNS]
        };
        let playback_wave = if speaker_live {
            self.playback.view.peaks
        } else {
            [0; STATUS_WAVE_COLUMNS]
        };
        let (input, input_alpha) = match self.status.input() {
            Some((mark, alpha)) => (Some(mark), alpha),
            None => (None, 0),
        };
        let (link_notice, link_alpha) = match self.status.link() {
            Some((mark, alpha)) => (Some(mark), alpha),
            None => (None, 0),
        };
        let attitude = self
            .motion
            .sample
            .filter(|sample| sample.valid)
            .map(|sample| sample.tilt_deg_x10);
        let (upload, download) = if self.backed.network {
            (self.network.upload, self.network.download)
        } else {
            (false, false)
        };
        let serving = self.backed.network && self.server.serving;
        let resume_secs = if self.backed.network && !self.server.serving {
            self.server.resume_secs
        } else {
            0
        };
        StatusSnapshot {
            recording,
            camera: self.camera_active,
            playing,
            mic_live,
            speaker_live,
            muted: self.playback.muted,
            serving,
            tls: serving && self.server.web.https,
            resume_secs,
            upload,
            download,
            input,
            input_alpha,
            link_notice,
            link_alpha,
            clock: self.status.clock().map(|utc| {
                let seconds = (i64::from(utc.day_seconds())
                    + i64::from(self.timezone.minutes()) * 60)
                    .rem_euclid(86_400);
                TimeOfDay::from_day_seconds(seconds as u32)
            }),
            link,
            attitude,
            playback_wave,
            recording_wave,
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
}

/// Mode `0` off, `1` breathing, `2` solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LightSnapshot {
    pub mode: u8,
    pub brightness: u8,
    pub hue: u8,
    pub saturation: u8,
    /// The breathing effect's code; `0` outside breathing.
    pub effect: u8,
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

#[cfg(feature = "page-model")]
pub mod codec;
#[cfg(feature = "page-model")]
mod page;
#[cfg(not(feature = "page-model"))]
#[path = "none.rs"]
mod page;
mod projection;
mod web;

pub use self::page::*;
pub use self::projection::{
    NO_REDACTION, ProjectedFrame, ProjectedWeb, RedactionHook, RedactionMask, ScreenProjection,
};
pub use self::web::{
    FIELD_ALL, STATE_BYTES, WebLight, WebLocalMedia, WebRecording, WebState, diff_message,
    field_mask, fields_mask, full_message,
};

/// Extracted so a renderer holds no reference into the state. `demand` stays because the
/// screen gates repaint and camera cadence on it.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameSnapshot {
    pub device: DeviceFacts,
    pub touch: TouchSnapshot,
    pub demand: EffectiveDemand,
    pub lights: [LightSnapshot; MAX_LIGHTS],
    /// The alarm's breath, else the page's own, else none.
    pub glass_breath: Option<GlassBreath>,
    pub backlight: Backlight,
    pub glow: Glow,
    pub page: PageId,
    /// Exact colour the device filled under this frame; `None` falls back to the page/theme.
    pub ground: Option<Rgb>,
    /// Presentation size for renderers; zero keeps the renderer's own size.
    pub screen_width: u16,
    pub screen_height: u16,
    /// Debug footer state captured with the frame for remote renderers.
    pub fps: u8,
    pub fps_source: FpsSource,
    pub debug: bool,
    pub backed: Backed,
    /// Surface slots by role, matching [`Self::lights`] and the page-availability checks.
    pub surface_roles: [SurfaceRole; MAX_LIGHTS],
    pub lang: Lang,
    pub theme: ThemeId,
    pub steady: bool,
    pub link: LinkStatus,
    pub mac: Option<[u8; 6]>,
    pub aps: Option<ApList>,
    pub http: HttpState,
    pub server: ServerState,
    pub log_config: LogConfig,
    pub certificate: CertificateState,
    pub diagnostics: DiagnosticsState,
    pub sensors: crate::shared::model::SensorSnapshot,
    pub pcf_config: crate::shared::model::PcfConfig,
    pub timezone: UtcOffset,
    pub clock_write: ClockWrite,
    pub sntp_server: SntpServer,
    pub sntp_sync: SntpSync,
    pub clock_mhz: u16,
    pub uptime_secs: u32,
    pub actions: u32,
    pub dropped_intents: u32,
    pub recording: RecordingSnapshot,
    pub local_media: LocalMediaState,
    pub pages: PageSnapshot,
    pub camera: CameraSnapshot,
    pub motion: Option<MotionSample>,
    pub motion_counts: MotionCounts,
    pub motion_caps: MotionCapabilities,
    pub audio: AudioSnapshot,
    pub playback: PlaybackSnapshot,
    pub status: StatusSnapshot,
    pub clipboard: Clipboard,
}

// Volatile animation fields come first: a ticking frame returns at `pages` after a small
// comparison instead of walking the whole 5 KB snapshot through derived field order.
impl PartialEq for FrameSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.pages == other.pages
            && self.status == other.status
            && self.audio == other.audio
            && self.playback == other.playback
            && self.motion == other.motion
            && self.motion_counts == other.motion_counts
            && self.touch == other.touch
            && self.http == other.http
            && self.server == other.server
            && self.log_config == other.log_config
            && self.diagnostics == other.diagnostics
            && self.certificate == other.certificate
            && self.link == other.link
            && self.aps == other.aps
            && self.device == other.device
            && self.demand == other.demand
            && self.lights == other.lights
            && self.glass_breath == other.glass_breath
            && self.backlight == other.backlight
            && self.glow == other.glow
            && self.page == other.page
            && self.ground == other.ground
            && self.screen_width == other.screen_width
            && self.screen_height == other.screen_height
            && self.fps == other.fps
            && self.fps_source == other.fps_source
            && self.debug == other.debug
            && self.backed == other.backed
            && self.surface_roles == other.surface_roles
            && self.lang == other.lang
            && self.theme == other.theme
            && self.steady == other.steady
            && self.mac == other.mac
            && self.clock_mhz == other.clock_mhz
            && self.uptime_secs == other.uptime_secs
            && self.actions == other.actions
            && self.dropped_intents == other.dropped_intents
            && self.recording == other.recording
            && self.local_media == other.local_media
            && self.camera == other.camera
            && self.motion_caps == other.motion_caps
            && self.clipboard == other.clipboard
            && self.pcf_config == other.pcf_config
            && self.timezone == other.timezone
            && self.clock_write == other.clock_write
            && self.sntp_server == other.sntp_server
            && self.sntp_sync == other.sntp_sync
    }
}

impl Eq for FrameSnapshot {}

/// Per-paint fields the native renderer knows but the projected state does not carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameOverrides {
    /// `None` keeps the snapshot's ground; `Some(None)` clears it.
    pub ground: Option<Option<Rgb>>,
    pub screen_size: Option<(u16, u16)>,
    pub fps: Option<u8>,
    pub fps_source: Option<FpsSource>,
    pub debug: Option<bool>,
    pub camera: Option<CameraSnapshot>,
}

impl FrameSnapshot {
    pub fn animating(&self) -> bool {
        self.pages.animating(self.page)
            || self.status.animating()
            || (self.page == PageId::Http && self.http.is_running())
    }
}

#[cfg(test)]
mod tests {
    use super::StatusSnapshot;
    use crate::shared::model::TimeOfDay;

    fn at(hour: u8, minute: u8, second: u8) -> Option<TimeOfDay> {
        Some(TimeOfDay {
            hour,
            minute,
            second,
        })
    }

    #[test]
    fn footer_equality_ignores_attitude_noise_below_the_drawn_step() {
        let base = StatusSnapshot {
            attitude: Some([120, -80, 300]),
            ..StatusSnapshot::default()
        };
        let noise = StatusSnapshot {
            attitude: Some([125, -75, -900]),
            ..StatusSnapshot::default()
        };
        assert!(base.footer_eq(&noise), "same drawn dot, same footer");
        let moved = StatusSnapshot {
            attitude: Some([300, -80, 300]),
            ..StatusSnapshot::default()
        };
        assert!(!base.footer_eq(&moved), "a dot that moved repaints");
    }

    #[test]
    fn footer_equality_ignores_clock_seconds() {
        let prev = StatusSnapshot {
            clock: at(12, 34, 1),
            upload: true,
            ..Default::default()
        };
        let same_minute = StatusSnapshot {
            clock: at(12, 34, 59),
            ..prev
        };
        assert!(prev.footer_eq(&same_minute));

        let next_minute = StatusSnapshot {
            clock: at(12, 35, 0),
            ..prev
        };
        assert!(!prev.footer_eq(&next_minute));

        let arrow = StatusSnapshot {
            upload: false,
            ..prev
        };
        assert!(!prev.footer_eq(&arrow));
    }
}
