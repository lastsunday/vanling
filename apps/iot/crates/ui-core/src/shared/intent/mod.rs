//! One chain, five words: `Event` → `Intent` → `Action` → `State` (RAM) → `Hardware`. An action
//! only writes state; hardware only reads it. The Network key grid lives in `keyboard`.

pub mod ime;
mod keyboard;

pub use self::keyboard::{CHARS, Cycling, Key, Layer, MAX_CANDIDATES, MULTITAP_WINDOW_MS};

/// One line of the Text page, sized to keep the intent ring inside the audio capture window.
pub const CLIP_BYTES: usize = 192;

use crate::drivers::credentials::CertNames;
use crate::drivers::http::Url;
use crate::drivers::input::{ClickPattern, GestureEvent, InputEvent, SwipeDirection};
use crate::drivers::network::{AccessPoint, Credentials, LinkStatus, Ssid};
use crate::drivers::playback::Sound;
use crate::light::Effect;
use crate::shared::i18n::Lang;
use crate::shared::model::{
    ClockWrite, DisplayPolicy, FilePath, GlowScope, LocalMediaError, LocalMediaKind, LogConfig,
    PcfConfig, RemoteMark, SntpServer, TimeOfDay, UtcOffset,
};
use crate::shared::ui::foundation::tag::Tag;
use crate::ui::{Rect, ThemeId};
use crate::web::WebConfig;
use crate::web::key::DeviceKey;

/// Kept here because its answer is an intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Leave,
    Forget(AccessPoint),
}

impl Confirm {
    pub fn network(&self, link: LinkStatus) -> Option<AccessPoint> {
        match self {
            Confirm::Leave => link.ap,
            Confirm::Forget(ap) => Some(*ap),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputIntent {
    /// The wiring slot that raised it.
    pub source: u8,
    pub event: InputEvent,
}

impl InputIntent {
    /// A button carries its wiring order; a touch is the panel's own surface.
    pub const fn surface(&self) -> u8 {
        match self.event {
            InputEvent::Button(_) => self.source,
            _ => 0,
        }
    }

    pub const fn id(&self) -> Option<u8> {
        match self.event {
            InputEvent::Gesture(
                GestureEvent::Press { id, .. }
                | GestureEvent::Drag { id, .. }
                | GestureEvent::Tap { id, .. }
                | GestureEvent::Swipe { id, .. }
                | GestureEvent::LongPress { id, .. },
            ) => Some(id),
            _ => None,
        }
    }
}

/// What the device must act on, grouped by the record it writes; each owner matches its group
/// exhaustively, so a new variant cannot be left unanswered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusinessIntent {
    Navigation(NavigationIntent),
    /// Written by the worker, never by a finger.
    Link(LinkIntent),
    Network(NetworkIntent),
    Http(HttpIntent),
    Web(WebIntent),
    Certificate(CertificateIntent),
    Audio(AudioIntent),
    Playback(PlaybackAction),
    Recording(RecordingIntent),
    Files(FileIntent),
    Media(MediaIntent),
    System(SystemIntent),
    Menu(MenuIntent),
    Settings(SettingsIntent),
    Clipboard(ClipboardIntent),
    Display(DisplayIntent),
    Lighting(LightingIntent),
    /// `instance` is routing, not part of the verb.
    Light {
        instance: u8,
        action: LightAction,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationIntent {
    NextPage,
    /// A route table wire code: this layer names what is asked, not which page answers.
    Go(u8),
    SplashOver,
    RequestSetup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemIntent {
    Reboot,
    /// A network time source or an RTC reported UTC time of day.
    SetTime(TimeOfDay),
    /// Latest optional-sensor inventory published by the sensor worker.
    Sensors(crate::shared::model::SensorSnapshot),
    /// Write the full calendar clock (UTC); the sensor worker owns the RTC bus.
    SetClock(crate::shared::model::CivilTime),
    /// Change the fixed local display offset; the network worker persists it.
    SetTimezone(UtcOffset),
    /// Select the SNTP server; the network worker persists it and applies it immediately.
    SetSntpServer(SntpServer),
    /// Replace the PCF8591 channel meanings; the network worker persists them.
    SetPcfConfig(PcfConfig),
    /// Change system log flush interval, segment/total caps or retention; the network worker
    /// persists them.
    SetLogConfig(LogConfig),
    /// Manual one-shot SNTP sync request from the Clock page or Web console.
    SyncSntp,
    /// Worker report: manual SNTP sync returned this UTC calendar time.
    SntpSynced(crate::shared::model::CivilTime),
    /// Worker report: manual SNTP sync failed without changing the stored time.
    SntpFailed,
    /// Worker report of an RTC write result.
    ClockWrite(ClockWrite),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkIntent {
    NoCopy(Ssid),
    Key {
        key: Key,
        at_ms: u32,
    },
    Choose(AccessPoint),
    AskForget(AccessPoint),
    Scroll {
        rows: i8,
    },
    Leave,
    Answer(Confirm),
    CloseSetup,
    SwitchHost,
    ScanNow,
    SetOpenAccessPoint(bool),
    Dismiss,
    /// Browser network writes: the link, not the page draft, takes these.
    Join(Credentials),
    Forget(Ssid),
    Disconnect,
    Rescan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpIntent {
    Get(Url),
    Add(Url),
    Remove(Url),
    CheckAll,
    /// After the request in flight.
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebIntent {
    /// Local toggle or remote start; `false` holds only where a local control can resume it.
    SetServing(bool),
    /// Remote timed pause; the worker resumes after `SERVER_PAUSE_SECS`.
    Pause,
    /// Worker countdown report; `0` means no automatic resume is pending.
    ResumeIn(u16),
    /// Worker report when the pause elapsed; a no-op if serving was already restored.
    AutoResume,
    /// The panel's listener switches; the service writes state and the worker persists.
    SetWeb(WebConfig),
    /// The setup page replaced the key; the service writes state and the worker persists.
    SetKey(DeviceKey),
    /// Absolute values, so a lost message costs one stale frame rather than a wrong total.
    Stats {
        served: u32,
        heap_free: u32,
        rx_bytes: u64,
        tx_bytes: u64,
        ws_sessions: u32,
        ws_rx_bytes: u64,
        ws_tx_bytes: u64,
        ws_rx_messages: u64,
        ws_tx_messages: u64,
        web: WebConfig,
    },
    /// Worker report that the new key is effective; the panel's KEY line follows.
    Key(DeviceKey),
}

/// Certificate requests and the worker's effective-CA reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificateIntent {
    /// Replace the extra DNS names; the service writes state and the worker persists.
    SetNames(CertNames),
    /// Replace the CA; the old anchor stops matching.
    Regenerate,
    /// Worker report: the CA carries these names.
    Names(CertNames),
    /// Worker report: the anchor fingerprint in force.
    Fingerprint([u8; 32]),
}

/// What the radio reports, and nothing the page decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkIntent {
    Status(LinkStatus),
    Mac([u8; 6]),
    /// A scan round landed; the record already holds the list, so this is only the notice.
    Scan,
    /// One sampling window moved bytes in the driver counters; only state changes are sent.
    Traffic {
        upload: bool,
        download: bool,
    },
}

/// `Stop` keeps what it captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioIntent {
    Start,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingIntent {
    Start,
    Stop,
    Refresh,
    Play(u8),
    StopPlay,
    Delete(u8),
    /// The control socket closed; stops capture without counting as a user action.
    SessionStop,
    /// The control socket closed; stops saved-recording playback without counting as an action.
    SessionStopPlay,
}

/// What the file page asks the file store to do. Row indexes are positions in the visible page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileIntent {
    Refresh,
    Enter(u8),
    Up,
    PrevPage,
    NextPage,
    Delete(u8),
    NewFolder {
        name: [u8; crate::shared::model::FILE_NAME_BYTES],
        len: u8,
    },
    Rename {
        index: u8,
        name: [u8; crate::shared::model::FILE_NAME_BYTES],
        len: u8,
    },
    Play(u8),
    StopPlay,
}

/// Local reading and playback: user actions and the media worker's reports share one owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaIntent {
    OpenText(FilePath),
    PlayMusic(FilePath),
    PlayVideo(FilePath),
    Pause,
    Resume,
    Stop,
    /// Worker report: the session opened its decoder or document and is live.
    Started {
        kind: LocalMediaKind,
        path: FilePath,
        generation: u16,
    },
    /// Worker report: the session reached its natural end and released its channel.
    Finished {
        kind: LocalMediaKind,
        path: FilePath,
        generation: u16,
    },
    /// Worker report: the session failed and released its channel.
    Failed {
        kind: LocalMediaKind,
        path: FilePath,
        generation: u16,
        error: LocalMediaError,
    },
}

impl BusinessIntent {
    /// Whether this intent is a user, page or web action rather than a worker report or
    /// session cleanup; the health counter only advances for these.
    pub fn is_action(&self) -> bool {
        match self {
            Self::Navigation(intent) => !matches!(intent, NavigationIntent::SplashOver),
            Self::Link(_) => false,
            Self::Network(intent) => !matches!(intent, NetworkIntent::NoCopy(_)),
            Self::Http(_) => true,
            Self::Web(intent) => matches!(
                intent,
                WebIntent::SetServing(_)
                    | WebIntent::Pause
                    | WebIntent::SetWeb(_)
                    | WebIntent::SetKey(_)
            ),
            Self::Certificate(intent) => matches!(
                intent,
                CertificateIntent::SetNames(_) | CertificateIntent::Regenerate
            ),
            Self::Audio(_) => true,
            Self::Playback(action) => matches!(
                action,
                PlaybackAction::Play(_)
                    | PlaybackAction::SetMuted(_)
                    | PlaybackAction::SetVolume(_)
            ),
            Self::Recording(intent) => !matches!(
                intent,
                RecordingIntent::SessionStop | RecordingIntent::SessionStopPlay
            ),
            Self::Files(_) => true,
            Self::Media(intent) => !matches!(
                intent,
                MediaIntent::Started { .. }
                    | MediaIntent::Finished { .. }
                    | MediaIntent::Failed { .. }
            ),
            Self::System(
                SystemIntent::Reboot
                | SystemIntent::SetClock(_)
                | SystemIntent::SetTimezone(_)
                | SystemIntent::SetSntpServer(_)
                | SystemIntent::SetPcfConfig(_)
                | SystemIntent::SetLogConfig(_)
                | SystemIntent::SyncSntp,
            )
            | Self::Menu(_)
            | Self::Settings(_)
            | Self::Clipboard(_)
            | Self::Light { .. } => true,
            Self::Lighting(intent) => {
                !matches!(intent, LightingIntent::Press { .. } | LightingIntent::LetGo)
            }
            Self::Display(intent) => {
                !matches!(intent, DisplayIntent::RemoteIdle | DisplayIntent::Wake)
            }
            Self::System(
                SystemIntent::SetTime(_)
                | SystemIntent::Sensors(_)
                | SystemIntent::SntpSynced(_)
                | SystemIntent::SntpFailed
                | SystemIntent::ClockWrite(_),
            ) => false,
        }
    }

    /// The footer label for an intent that arrived over a browser transport; local input and
    /// worker reports answer `None`.
    pub fn remote_mark(&self) -> Option<RemoteMark> {
        if !self.is_action() {
            return None;
        }
        Some(match self {
            Self::Navigation(_) | Self::Menu(_) => RemoteMark::Page,
            Self::Light { .. } | Self::Lighting(_) => RemoteMark::Light,
            Self::Audio(_) => RemoteMark::Audio,
            Self::Playback(PlaybackAction::SetMuted(_)) => RemoteMark::Mute,
            Self::Playback(PlaybackAction::SetVolume(_)) => RemoteMark::Mute,
            Self::Playback(PlaybackAction::Play(_)) => RemoteMark::Play,
            Self::Playback(_) => return None,
            Self::Recording(RecordingIntent::Play(_) | RecordingIntent::StopPlay) => {
                RemoteMark::Play
            }
            Self::Recording(_) => RemoteMark::Rec,
            Self::Files(FileIntent::Play(_) | FileIntent::StopPlay) => RemoteMark::Play,
            Self::Files(_) => RemoteMark::Set,
            Self::Media(_) => RemoteMark::Play,
            Self::Network(_) | Self::Http(_) => RemoteMark::Net,
            Self::Web(_)
            | Self::Settings(_)
            | Self::Clipboard(_)
            | Self::Display(_)
            | Self::Certificate(_) => RemoteMark::Set,
            Self::Link(_) => return None,
            Self::System(SystemIntent::Reboot) => RemoteMark::Reboot,
            Self::System(
                SystemIntent::SetClock(_)
                | SystemIntent::SetTimezone(_)
                | SystemIntent::SetSntpServer(_)
                | SystemIntent::SetPcfConfig(_)
                | SystemIntent::SetLogConfig(_)
                | SystemIntent::SyncSntp,
            ) => RemoteMark::Set,
            Self::System(
                SystemIntent::SetTime(_)
                | SystemIntent::Sensors(_)
                | SystemIntent::SntpSynced(_)
                | SystemIntent::SntpFailed
                | SystemIntent::ClockWrite(_),
            ) => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuIntent {
    Choose { page: u8 },
}

/// The device's display sink policy; panel presence is a runtime report, not an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayIntent {
    SetPolicy(DisplayPolicy),
    /// The last remote view detached; clears a `RemoteOnly` override back to `Sync`.
    RemoteIdle,
    /// A physical button was pressed; wakes a `RemoteOnly` display back to `Sync`.
    Wake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsIntent {
    SetLang {
        lang: Lang,
    },
    SetTheme {
        theme: ThemeId,
    },
    SetClicks {
        pattern: ClickPattern,
        window_ms: u16,
    },
}

/// The bytes travel in the intent: the page that copied them cannot write the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardIntent {
    Copy { bytes: [u8; CLIP_BYTES], len: u16 },
}

/// Read-only blocks and fields both hand bytes over this way, so neither writes its own
/// buffer copy.
pub fn copy_intent(selected: &[u8]) -> BusinessIntent {
    let mut bytes = [0u8; CLIP_BYTES];
    let len = selected.len().min(CLIP_BYTES);
    bytes[..len].copy_from_slice(&selected[..len]);
    BusinessIntent::Clipboard(ClipboardIntent::Copy {
        bytes,
        len: len as u16,
    })
}

/// The discriminant is the wire tag, so view, hit test and handler cannot drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum LightingControl {
    Off = 1,
    Page,
    All,
    Period,
    Hue,
    Peak,
    Backlight,
    PatternBreath,
    PatternSteady,
    PatternCycle,
    PatternAurora,
    PatternCandle,
    PatternPulse,
    PatternHeartbeat,
    PatternLightning,
    PatternSparkle,
    PatternStrobe,
    PatternPolice,
    PatternSos,
    Saturation,
}

impl Tag for LightingControl {
    const ALL: &'static [Self] = &[
        Self::Off,
        Self::Page,
        Self::All,
        Self::Period,
        Self::Hue,
        Self::Peak,
        Self::Backlight,
        Self::PatternBreath,
        Self::PatternSteady,
        Self::PatternCycle,
        Self::PatternAurora,
        Self::PatternCandle,
        Self::PatternPulse,
        Self::PatternHeartbeat,
        Self::PatternLightning,
        Self::PatternSparkle,
        Self::PatternStrobe,
        Self::PatternPolice,
        Self::PatternSos,
        Self::Saturation,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

impl LightingControl {
    pub const fn slider(self) -> bool {
        matches!(
            self,
            Self::Period | Self::Hue | Self::Saturation | Self::Peak | Self::Backlight
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightingIntent {
    Press {
        id: u8,
        control: LightingControl,
    },
    /// `pct` is already resolved against the box the page drew, so the write needs no geometry.
    Slide {
        control: LightingControl,
        pct: u8,
    },
    Tap {
        control: LightingControl,
        pct: u8,
    },
    LetGo,
    /// An absolute setting from the page; it replaces the step-wise verbs.
    Configure(GlowConfig),
}

/// The glass glow as one absolute write, mirroring the sliders on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlowConfig {
    pub scope: GlowScope,
    pub pattern: Effect,
    pub period_ms: u16,
    pub hue: u8,
    pub saturation: Option<u8>,
    pub peak: u8,
}

/// A gesture the page has already resolved against its own tags and scroll box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureIntent {
    /// `tag` is zero for bare canvas; `value` is the cell inside a family, as on [`Self::Tap`].
    Press {
        id: u8,
        tag: u16,
        value: u16,
        x: u16,
        y: u16,
        rect: Rect,
    },
    /// Outlived the long-press threshold without moving; `rect` lets a page select without a
    /// measured layout.
    Hold {
        id: u8,
        tag: u16,
        x: u16,
        y: u16,
        rect: Rect,
    },
    /// The lift landed on the same control; `value` is the cell inside a family, zero for a
    /// control that is only itself.
    Tap {
        id: u8,
        tag: u16,
        value: u16,
        rect: Rect,
    },
    /// `tag` is the keyboard's own slot.
    Key { tag: u16, key: Key, at_ms: u32 },
    /// Cells run `0..12`.
    Pad { tag: u16, cell: u8 },
    /// `x` is absolute, so a page needs no press sample.
    Slide {
        id: u8,
        tag: u16,
        dx: i16,
        x: u16,
        rect: Rect,
    },
    /// The page snaps to the card the travel picks.
    SlideEnd {
        id: u8,
        tag: u16,
        dx: i16,
        x: u16,
        rect: Rect,
    },
    /// `rect` is the box in the frame the finger touched, so `apply` needs no layout.
    Point {
        id: u8,
        tag: u16,
        x: u16,
        y: u16,
        rect: Rect,
    },
    /// `y` is panel space, `rect` the wheel's box.
    Wheel {
        id: u8,
        tag: u16,
        column: u8,
        y: i16,
        at_ms: u32,
        rect: Rect,
    },
    /// The wheel's lift: a tap on a row when nothing moved, otherwise the fling.
    WheelEnd {
        id: u8,
        tag: u16,
        y: i16,
        at_ms: u32,
        rect: Rect,
    },
    Drag {
        id: u8,
        tag: u16,
        x: u16,
        y: u16,
        at_ms: u32,
        rect: Rect,
    },
}

/// The lamp's verbs; `Cycle` and `TogglePower` are the ones that can leave `Off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightAction {
    /// Off → breath → solid → off.
    Cycle,
    /// The next colour: the palette in solid, the hue group in breath.
    NextColor { forward: bool },
    /// The next step of the mode's own scalar: breath period, or solid brightness.
    Step,
    /// Shift the breathing envelope, or step solid brightness.
    Brightness { up: bool },
    /// The next time-based effect; solid mode enters breathing on its default effect.
    NextEffect,
    /// Off ↔ the last lit state's boot default.
    TogglePower,
    /// An absolute setting: what a web slider names instead of stepping.
    Configure(LightConfig),
}

/// The light modes a page names; `Steady` is a solid colour, not a breathing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightMode {
    Off,
    Solid,
    Breath,
}

/// A whole light setting, so one request cannot leave the surface half applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightConfig {
    pub mode: LightMode,
    pub brightness: u8,
    pub hue: u8,
    pub saturation: Option<u8>,
    pub period_ms: u32,
    pub effect: Effect,
}

impl LightAction {
    /// A diagonal has no axis, so it asks for nothing.
    pub const fn from_swipe(direction: SwipeDirection) -> Option<Self> {
        match direction {
            SwipeDirection::Left => Some(Self::NextColor { forward: false }),
            SwipeDirection::Right => Some(Self::NextColor { forward: true }),
            SwipeDirection::Up => Some(Self::Brightness { up: true }),
            SwipeDirection::Down => Some(Self::Brightness { up: false }),
            SwipeDirection::UpLeft
            | SwipeDirection::UpRight
            | SwipeDirection::DownLeft
            | SwipeDirection::DownRight => None,
        }
    }
}

/// The page and web API ask with `Play`/`SetMuted`/`SetVolume`; the worker answers with the
/// rest. A request while the part is down is the recovery attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackAction {
    Play(Sound),
    SetMuted(bool),
    SetVolume(u8),
    Finished,
    Started,
    /// The level the speaker accepted, `0..=100`.
    Volume(u8),
    /// No sound involved.
    Ready,
    /// The board's own words say why.
    Refused(&'static str),
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Input(InputIntent),
    Business(BusinessIntent),
    /// A browser request: the same state write as `Business`, plus its remote footer mark.
    Remote(BusinessIntent),
}

pub fn recognize(event: InputEvent, source: u8) -> InputIntent {
    InputIntent { source, event }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::input::{ButtonEvent, GestureEvent};

    #[test]
    fn remote_marks_name_only_bus_actions() {
        assert_eq!(
            BusinessIntent::Navigation(NavigationIntent::Go(1)).remote_mark(),
            Some(RemoteMark::Page)
        );
        assert_eq!(
            BusinessIntent::Light {
                instance: 0,
                action: LightAction::Cycle,
            }
            .remote_mark(),
            Some(RemoteMark::Light)
        );
        assert_eq!(
            BusinessIntent::Audio(AudioIntent::Start).remote_mark(),
            Some(RemoteMark::Audio)
        );
        assert_eq!(
            BusinessIntent::Playback(PlaybackAction::Play(Sound::Rise)).remote_mark(),
            Some(RemoteMark::Play)
        );
        assert_eq!(
            BusinessIntent::Playback(PlaybackAction::SetMuted(true)).remote_mark(),
            Some(RemoteMark::Mute)
        );
        assert_eq!(
            BusinessIntent::Playback(PlaybackAction::SetVolume(40)).remote_mark(),
            Some(RemoteMark::Mute)
        );
        assert_eq!(
            BusinessIntent::Playback(PlaybackAction::Volume(40)).remote_mark(),
            None
        );
        assert_eq!(
            BusinessIntent::Recording(RecordingIntent::Start).remote_mark(),
            Some(RemoteMark::Rec)
        );
        assert_eq!(
            BusinessIntent::Recording(RecordingIntent::Play(1)).remote_mark(),
            Some(RemoteMark::Play)
        );
        assert_eq!(
            BusinessIntent::Files(FileIntent::Play(0)).remote_mark(),
            Some(RemoteMark::Play)
        );
        assert_eq!(
            BusinessIntent::Files(FileIntent::Refresh).remote_mark(),
            Some(RemoteMark::Set)
        );
        assert_eq!(
            BusinessIntent::Recording(RecordingIntent::SessionStop).remote_mark(),
            None
        );
        let media_path = FilePath::parse("music/track.mp3").unwrap();
        assert_eq!(
            BusinessIntent::Media(MediaIntent::PlayMusic(media_path)).remote_mark(),
            Some(RemoteMark::Play)
        );
        assert!(BusinessIntent::Media(MediaIntent::PlayMusic(media_path)).is_action());
        assert!(
            !BusinessIntent::Media(MediaIntent::Failed {
                kind: LocalMediaKind::Music,
                path: media_path,
                generation: 1,
                error: LocalMediaError::Decode,
            })
            .is_action()
        );
        assert_eq!(
            BusinessIntent::Media(MediaIntent::OpenText(media_path)).remote_mark(),
            Some(RemoteMark::Play)
        );
        assert_eq!(
            BusinessIntent::Media(MediaIntent::Stop).remote_mark(),
            Some(RemoteMark::Play)
        );
        assert_eq!(
            BusinessIntent::System(SystemIntent::Reboot).remote_mark(),
            Some(RemoteMark::Reboot)
        );
        assert_eq!(
            BusinessIntent::Settings(SettingsIntent::SetLang { lang: Lang::ZhHans }).remote_mark(),
            Some(RemoteMark::Set)
        );
        assert_eq!(BusinessIntent::Link(LinkIntent::Scan).remote_mark(), None);
        assert_eq!(
            BusinessIntent::System(SystemIntent::SetTime(TimeOfDay {
                hour: 1,
                minute: 2,
                second: 3
            }))
            .remote_mark(),
            None
        );
        for intent in [
            NetworkIntent::Disconnect,
            NetworkIntent::Rescan,
            NetworkIntent::Forget(Ssid::from_octets(b"home")),
        ] {
            let intent = BusinessIntent::Network(intent);
            assert!(intent.is_action());
            assert_eq!(intent.remote_mark(), Some(RemoteMark::Net));
        }
        for intent in [
            WebIntent::SetWeb(WebConfig::HTTP_ONLY),
            WebIntent::SetKey(DeviceKey::literal(b"ABCD1234")),
        ] {
            let intent = BusinessIntent::Web(intent);
            assert!(intent.is_action());
            assert_eq!(intent.remote_mark(), Some(RemoteMark::Set));
        }
        for intent in [
            CertificateIntent::SetNames(CertNames::empty()),
            CertificateIntent::Regenerate,
        ] {
            let intent = BusinessIntent::Certificate(intent);
            assert!(intent.is_action());
            assert_eq!(intent.remote_mark(), Some(RemoteMark::Set));
        }
        assert_eq!(
            BusinessIntent::Web(WebIntent::Key(DeviceKey::literal(b"ABCD1234"))).remote_mark(),
            None
        );
        assert_eq!(
            BusinessIntent::Web(WebIntent::Stats {
                served: 0,
                heap_free: 0,
                rx_bytes: 0,
                tx_bytes: 0,
                ws_sessions: 0,
                ws_rx_bytes: 0,
                ws_tx_bytes: 0,
                ws_rx_messages: 0,
                ws_tx_messages: 0,
                web: WebConfig::DEFAULT,
            })
            .remote_mark(),
            None
        );
        assert_eq!(
            BusinessIntent::Certificate(CertificateIntent::Names(CertNames::empty())).remote_mark(),
            None
        );
        assert_eq!(
            BusinessIntent::Certificate(CertificateIntent::Fingerprint([0; 32])).remote_mark(),
            None
        );
        assert_eq!(
            BusinessIntent::Network(NetworkIntent::NoCopy(Ssid::from_octets(b"home")))
                .remote_mark(),
            None
        );
        for intent in [DisplayIntent::RemoteIdle, DisplayIntent::Wake] {
            let intent = BusinessIntent::Display(intent);
            assert!(!intent.is_action());
            assert_eq!(intent.remote_mark(), None);
        }
        assert!(
            BusinessIntent::Display(DisplayIntent::SetPolicy(DisplayPolicy::RemoteOnly))
                .remote_mark()
                == Some(RemoteMark::Set)
        );
    }

    #[test]
    fn lighting_grip_gestures_are_not_actions() {
        let control = LightingControl::Hue;
        for intent in [
            LightingIntent::Press { id: 0, control },
            LightingIntent::LetGo,
        ] {
            let intent = BusinessIntent::Lighting(intent);
            assert!(!intent.is_action());
            assert_eq!(intent.remote_mark(), None);
        }
        for intent in [
            LightingIntent::Slide { control, pct: 20 },
            LightingIntent::Tap { control, pct: 20 },
        ] {
            let intent = BusinessIntent::Lighting(intent);
            assert!(intent.is_action());
            assert_eq!(intent.remote_mark(), Some(RemoteMark::Light));
        }
    }

    #[test]
    fn the_lighting_tags_are_dense_and_read_back() {
        for (index, control) in LightingControl::ALL.iter().enumerate() {
            assert_eq!(control.tag(), index as u16 + 1);
            assert_eq!(LightingControl::from_tag(control.tag()), Some(*control));
        }
        assert_eq!(LightingControl::from_tag(0), None);
        assert_eq!(
            LightingControl::from_tag(LightingControl::ALL.len() as u16 + 1),
            None
        );
    }

    #[test]
    fn only_the_three_breath_rows_and_the_backlight_slide() {
        for control in LightingControl::ALL {
            assert_eq!(
                control.slider(),
                matches!(
                    control,
                    LightingControl::Period
                        | LightingControl::Hue
                        | LightingControl::Saturation
                        | LightingControl::Peak
                        | LightingControl::Backlight
                ),
                "{control:?}"
            );
        }
    }

    /// The whole ring must stay inside the audio capture window: `INTENT_SLOTS` intents may
    /// not exceed one captured sample, so a larger intent payload needs a different queue.
    #[test]
    fn the_intent_ring_fits_the_audio_capture_window() {
        const RING_BYTES: usize = 8 * core::mem::size_of::<Intent>();
        const SAMPLE_BYTES: usize = core::mem::size_of::<crate::drivers::audio::AudioSample>();
        const {
            assert!(
                RING_BYTES < SAMPLE_BYTES,
                "the intent ring must fit in one captured audio sample"
            );
        }
    }

    #[test]
    fn one_intent_stays_one_stack_word() {
        assert!(
            core::mem::size_of::<GestureIntent>() <= 32,
            "{} bytes",
            core::mem::size_of::<GestureIntent>()
        );
    }

    #[test]
    fn wraps_event_and_source() {
        let event = InputEvent::Button(ButtonEvent::Click);
        let intent = recognize(event, 3);
        assert_eq!(intent.source, 3);
        assert_eq!(intent.event, event);
    }

    #[test]
    fn carries_swipe_fields_verbatim() {
        let event = InputEvent::Gesture(GestureEvent::Swipe {
            id: 0,
            direction: SwipeDirection::Up,
            x: 10,
            y: 20,
            end_x: 10,
            end_y: 5,
            held_ms: 75,
            distance_px: 99,
            at_ms: 75,
        });
        let intent = recognize(event, 0);
        assert_eq!(intent.source, 0);
        assert_eq!(
            intent.event, event,
            "recognition keeps the gesture's tracking fields byte-for-byte"
        );
    }
}
