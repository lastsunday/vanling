//! Binary wire form of [`FrameSnapshot`]: full baselines and block deltas for the scene
//! channel. Both the device encoder and the browser WASM decoder use this one codec.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::demand::{
    Claim, DemandKey, DemandKind, EffectiveDemand, Mode, Priority, Speed, SpeedRequest,
};
use crate::drivers::audio::weighting::{AWeight, Biquad, DbaMeter};
use crate::drivers::audio::{AudioEnvelope, AudioPhase};
use crate::drivers::camera::{CameraCounters, CameraSnapshot, WindowGeometry};
use crate::drivers::credentials::{CERT_NAME_BYTES, CertNames, MAX_CERT_NAMES};
use crate::drivers::http::{HttpError, URL_BYTES, Url};
use crate::drivers::input::{FingerLast, MAX_TRACKED_POINTS, SwipeDirection};
use crate::drivers::motion::{MotionCapabilities, MotionCounts, MotionSample};
use crate::drivers::network::{
    AccessPoint, ApList, Ipv4, LinkPhase, LinkStatus, MAX_LISTED_APS, NetworkError, NetworkMode,
    PASSWORD_BYTES, SetupHost, SetupPass, Ssid,
};
use crate::drivers::playback::{PlaybackPhase, Sound};
use crate::drivers::surface::{FpsSource, MAX_LIGHTS};
use crate::shared::i18n::Lang;
use crate::shared::intent::ime::{COMPOSE, Script};
use crate::shared::intent::{Confirm, Layer};
use crate::shared::model::{
    Answer, Backed, Backlight, ButtonMark, CertificateState, Clipboard, ClockWrite, DeviceFacts,
    DiagnosticsState, Entry, EntryPending, EntryShift, FetchReport, GlassBreath, Glow, GlowPattern,
    GlowScope, Health, HttpBits, HttpPhase, HttpState, InputMark, LinkMark, LocalMediaError,
    LocalMediaKind, LocalMediaPhase, LocalMediaState, LogConfig, MAX_RECORDINGS, MonthDay,
    NetworkView, PCF_CONFIG_BYTES, PcfConfig, RecordingSummary, RemoteMark, ScrollBarMode,
    ServerState, SetupWait, TimeOfDay, TouchMark, UtcOffset,
};
use crate::shared::route::PageId;
use crate::shared::ui::foundation::selection::{Selection, Side};
use crate::shared::ui::widgets::EmptyTone;
use crate::shared::ui::widgets::keyboard::{Text, TextPending, TextShift};
use crate::shared::ui::widgets::list::{ListViewData, More, Refresh};
use crate::shared::ui::widgets::picker::{PickerOpen, PickerViewData};
use crate::shared::ui::widgets::time_picker::TimeViewData;
use crate::shared::ui::widgets::toast::Tone as ToastTone;
use crate::shared::ui::widgets::wheel::WheelViewData;
use crate::ui::{MAX_SCROLL_AREAS, Rect, ThemeId};

use crate::shared::model::{FILE_NAME_BYTES, FILE_ROWS, FileError, FilePath};

use super::{
    AdvancedSnapshot, AudioSnapshot as FrameAudioSnapshot, BreathSnapshot, ChartSnapshot,
    ClockSnapshot, DataSnapshot, EnvMenu, EnvSnapshot, ExtendedSnapshot, FeedbackSnapshot,
    FileDialog, FileRow, FilesSnapshot, FrameSnapshot, HttpSnapshot, LightSnapshot, ListSnapshot,
    PageSnapshot, PlannerSnapshot, PlaybackSnapshot, RecordingSnapshot, RecordsSnapshot,
    ScrollAreaViewData, ScrollDemoSnapshot, ScrollFrame, ServerSnapshot, StatusSnapshot,
    SystemSnapshot, TextLine, TextSnapshot, ToastSnapshot, TouchSnapshot, WidgetsSnapshot,
};

pub use super::FrameOverrides;

pub const FRAME_MAGIC: [u8; 4] = *b"VSF1";
pub const FRAME_VERSION: u8 = 17;
pub const DELTA_MAGIC: [u8; 4] = *b"VSD1";
pub const DELTA_VERSION: u8 = 17;
pub const MAX_DECODED_BYTES: usize = 256 * 1024;

/// Interning arena for the static strings and byte slices a decoded snapshot carries. The
/// renderer keeps one for its whole lifetime, so a repeated snapshot never leaks new memory.
#[derive(Default)]
pub struct SnapshotArena {
    strings: Vec<&'static str>,
    blobs: Vec<&'static [u8]>,
}

impl SnapshotArena {
    fn intern_str(&mut self, bytes: &[u8]) -> Option<&'static str> {
        let text = core::str::from_utf8(bytes).ok()?;
        if let Some(found) = self.strings.iter().copied().find(|known| *known == text) {
            return Some(found);
        }
        let leaked: &'static str = Box::leak(Box::<str>::from(text));
        self.strings.push(leaked);
        Some(leaked)
    }

    fn intern_blob(&mut self, bytes: &[u8]) -> &'static [u8] {
        if let Some(found) = self.blobs.iter().copied().find(|known| *known == bytes) {
            return found;
        }
        let leaked: &'static [u8] = Box::leak(bytes.to_vec().into_boxed_slice());
        self.blobs.push(leaked);
        leaked
    }
}

struct Enc {
    out: Vec<u8>,
}

impl Enc {
    fn u8(&mut self, value: u8) {
        self.out.push(value);
    }
    fn i8(&mut self, value: i8) {
        self.out.push(value as u8);
    }
    fn bool(&mut self, value: bool) {
        self.u8(value as u8);
    }
    fn u16(&mut self, value: u16) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    fn i16(&mut self, value: i16) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    fn u32(&mut self, value: u32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    fn i32(&mut self, value: i32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    fn u64(&mut self, value: u64) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    fn bytes(&mut self, bytes: &[u8]) {
        let len = bytes.len().min(u16::MAX as usize);
        self.u16(len as u16);
        self.out.extend_from_slice(&bytes[..len]);
    }
    fn blob(&mut self, bytes: &[u8]) {
        let len = bytes.len().min(MAX_DECODED_BYTES);
        self.u32(len as u32);
        self.out.extend_from_slice(&bytes[..len]);
    }
    fn str(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }
    fn array_u8<const N: usize>(&mut self, values: &[u8; N]) {
        self.out.extend_from_slice(values);
    }
    fn array_u16<const N: usize>(&mut self, values: &[u16; N]) {
        for &value in values {
            self.u16(value);
        }
    }
    fn rect(&mut self, rect: Rect) {
        self.i32(rect.x);
        self.i32(rect.y);
        self.i32(rect.w);
        self.i32(rect.h);
    }
    fn finish(self) -> Vec<u8> {
        self.out
    }
}

struct Dec<'a, 'b> {
    data: &'a [u8],
    at: usize,
    arena: &'b mut SnapshotArena,
}

impl<'a, 'b> Dec<'a, 'b> {
    fn new(data: &'a [u8], arena: &'b mut SnapshotArena) -> Self {
        Self { data, at: 0, arena }
    }
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(len)?;
        if end > self.data.len() {
            return None;
        }
        let slice = &self.data[self.at..end];
        self.at = end;
        Some(slice)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn i8(&mut self) -> Option<i8> {
        Some(self.u8()? as i8)
    }
    fn bool(&mut self) -> Option<bool> {
        match self.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let len = usize::from(self.u16()?);
        self.take(len)
    }
    fn blob(&mut self) -> Option<&'a [u8]> {
        let len = self.u32()? as usize;
        if len > MAX_DECODED_BYTES {
            return None;
        }
        self.take(len)
    }
    fn str(&mut self) -> Option<&'static str> {
        let bytes = self.bytes()?;
        self.arena.intern_str(bytes)
    }
    fn static_blob(&mut self) -> Option<&'static [u8]> {
        let bytes = self.blob()?;
        Some(self.arena.intern_blob(bytes))
    }
    fn array_u8<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = self.take(N)?;
        Some(core::array::from_fn(|index| bytes[index]))
    }
    fn array_u16<const N: usize>(&mut self) -> Option<[u16; N]> {
        let mut out = [0u16; N];
        for slot in &mut out {
            *slot = self.u16()?;
        }
        Some(out)
    }
    fn rect(&mut self) -> Option<Rect> {
        Some(Rect::new(
            self.i32()?,
            self.i32()?,
            self.i32()?,
            self.i32()?,
        ))
    }
}

fn opt<T>(e: &mut Enc, value: Option<T>, f: impl FnOnce(&mut Enc, T)) {
    match value {
        Some(value) => {
            e.u8(1);
            f(e, value);
        }
        None => e.u8(0),
    }
}

fn read_opt<T>(
    d: &mut Dec<'_, '_>,
    f: impl FnOnce(&mut Dec<'_, '_>) -> Option<T>,
) -> Option<Option<T>> {
    match d.u8()? {
        0 => Some(None),
        1 => f(d).map(Some),
        _ => None,
    }
}

fn mode_u8(mode: Mode) -> u8 {
    match mode {
        Mode::Off => 0,
        Mode::OnChange => 1,
        Mode::Continuous => 2,
    }
}
fn mode_from(v: u8) -> Option<Mode> {
    Some(match v {
        0 => Mode::Off,
        1 => Mode::OnChange,
        2 => Mode::Continuous,
        _ => return None,
    })
}
fn priority_u8(priority: Priority) -> u8 {
    match priority {
        Priority::Primary => 0,
        Priority::Secondary => 1,
        Priority::Background => 2,
    }
}
fn priority_from(v: u8) -> Option<Priority> {
    Some(match v {
        0 => Priority::Primary,
        1 => Priority::Secondary,
        2 => Priority::Background,
        _ => return None,
    })
}
fn kind_u8(kind: DemandKind) -> u8 {
    match kind {
        DemandKind::Interaction => 0,
        DemandKind::Motion => 1,
        DemandKind::Audio => 2,
        DemandKind::Camera => 3,
        DemandKind::Display => 4,
    }
}
fn kind_from(v: u8) -> Option<DemandKind> {
    Some(match v {
        0 => DemandKind::Interaction,
        1 => DemandKind::Motion,
        2 => DemandKind::Audio,
        3 => DemandKind::Camera,
        4 => DemandKind::Display,
        _ => return None,
    })
}
fn speed_u8(speed: Speed) -> u8 {
    match speed {
        Speed::Slow => 0,
        Speed::Normal => 1,
        Speed::Fast => 2,
    }
}
fn speed_from(v: u8) -> Option<Speed> {
    Some(match v {
        0 => Speed::Slow,
        1 => Speed::Normal,
        2 => Speed::Fast,
        _ => return None,
    })
}

fn encode_claim(e: &mut Enc, claim: Claim) {
    e.u8(mode_u8(claim.mode));
    e.u32(claim.period_ms);
    e.u8(priority_u8(claim.priority));
}
fn decode_claim(d: &mut Dec<'_, '_>) -> Option<Claim> {
    Some(Claim::new(
        mode_from(d.u8()?)?,
        d.u32()?,
        priority_from(d.u8()?)?,
    ))
}

fn encode_demand(e: &mut Enc, demand: &EffectiveDemand) {
    e.u8(demand.len);
    for (key, claim) in &demand.claims[..usize::from(demand.len).min(demand.claims.len())] {
        e.u8(kind_u8(key.kind));
        e.u8(key.instance);
        encode_claim(e, *claim);
    }
    match demand.speed {
        SpeedRequest::Auto => e.u8(0),
        SpeedRequest::Fixed(speed) => {
            e.u8(1);
            e.u8(speed_u8(speed));
        }
    }
}
fn decode_demand(d: &mut Dec<'_, '_>) -> Option<EffectiveDemand> {
    let len = d.u8()?;
    if usize::from(len) > 8 {
        return None;
    }
    let mut claims = [(DemandKey::INTERACTION, Claim::off()); 8];
    for slot in claims.iter_mut().take(usize::from(len)) {
        let kind = kind_from(d.u8()?)?;
        let instance = d.u8()?;
        let claim = decode_claim(d)?;
        *slot = (DemandKey::instance(kind, instance), claim);
    }
    let speed = match d.u8()? {
        0 => SpeedRequest::Auto,
        1 => SpeedRequest::Fixed(speed_from(d.u8()?)?),
        _ => return None,
    };
    Some(EffectiveDemand { claims, len, speed })
}

fn encode_touch(e: &mut Enc, touch: &TouchSnapshot) {
    e.u8(touch.taps);
    e.u8(touch.presses);
    e.u8(touch.long_presses);
    e.u8(touch.ghost);
    for point in &touch.points {
        match point {
            Some((x, y)) => {
                e.u8(1);
                e.u16(*x);
                e.u16(*y);
            }
            None => e.u8(0),
        }
    }
    e.array_u8(&touch.live_dir);
    e.u8(touch.two_finger_runs);
    e.u16(touch.frames);
    for finger in &touch.finger {
        e.u8(finger.kind);
        e.u16(finger.value);
    }
    e.u16(touch.held_ms);
    e.u8(touch.swipes);
    e.u8(touch.last_swipe_dir);
    e.u16(touch.last_swipe_dist);
    for point in [touch.last_gesture_origin, touch.last_gesture_end] {
        match point {
            Some((x, y)) => {
                e.u8(1);
                e.u16(x);
                e.u16(y);
            }
            None => e.u8(0),
        }
    }
    e.u8(touch.chip_gesture_id);
}
fn decode_touch(d: &mut Dec<'_, '_>) -> Option<TouchSnapshot> {
    let taps = d.u8()?;
    let presses = d.u8()?;
    let long_presses = d.u8()?;
    let ghost = d.u8()?;
    let mut points = [None; MAX_TRACKED_POINTS];
    for slot in &mut points {
        *slot = read_opt(d, |d| Some((d.u16()?, d.u16()?)))?;
    }
    let live_dir = d.array_u8()?;
    let two_finger_runs = d.u8()?;
    let frames = d.u16()?;
    let mut finger = [FingerLast::empty(); MAX_TRACKED_POINTS];
    for slot in &mut finger {
        *slot = FingerLast {
            kind: d.u8()?,
            value: d.u16()?,
        };
    }
    let held_ms = d.u16()?;
    let swipes = d.u8()?;
    let last_swipe_dir = d.u8()?;
    let last_swipe_dist = d.u16()?;
    let last_gesture_origin = read_opt(d, |d| Some((d.u16()?, d.u16()?)))?;
    let last_gesture_end = read_opt(d, |d| Some((d.u16()?, d.u16()?)))?;
    let chip_gesture_id = d.u8()?;
    Some(TouchSnapshot {
        taps,
        presses,
        long_presses,
        ghost,
        points,
        live_dir,
        two_finger_runs,
        frames,
        finger,
        held_ms,
        swipes,
        last_swipe_dir,
        last_swipe_dist,
        last_gesture_origin,
        last_gesture_end,
        chip_gesture_id,
    })
}

fn encode_breath(e: &mut Enc, breath: BreathSnapshot) {
    e.u16(breath.period_ms);
    e.u16(breath.hue_period_ms);
    e.u8(breath.hue_span);
    e.u8(breath.group_len);
    e.u8(breath.min_brightness);
    e.u8(breath.max_brightness);
}
fn decode_breath(d: &mut Dec<'_, '_>) -> Option<BreathSnapshot> {
    Some(BreathSnapshot {
        period_ms: d.u16()?,
        hue_period_ms: d.u16()?,
        hue_span: d.u8()?,
        group_len: d.u8()?,
        min_brightness: d.u8()?,
        max_brightness: d.u8()?,
    })
}

fn encode_light(e: &mut Enc, light: LightSnapshot) {
    e.u8(light.mode);
    e.u8(light.brightness);
    e.u8(light.hue);
    e.u8(light.saturation);
    e.u8(light.effect);
    encode_breath(e, light.breath);
}
fn decode_light(d: &mut Dec<'_, '_>) -> Option<LightSnapshot> {
    Some(LightSnapshot {
        mode: d.u8()?,
        brightness: d.u8()?,
        hue: d.u8()?,
        saturation: d.u8()?,
        effect: d.u8()?,
        breath: decode_breath(d)?,
    })
}

fn encode_glass_breath(e: &mut Enc, breath: &GlassBreath) {
    e.u16(breath.period_ms);
    e.u8(breath.hue);
    e.u8(breath.saturation);
    e.u8(breath.min_value);
    e.u8(breath.max_value);
    e.u8(breath.pattern.code());
}
fn decode_glass_breath(d: &mut Dec<'_, '_>) -> Option<GlassBreath> {
    Some(GlassBreath {
        period_ms: d.u16()?,
        hue: d.u8()?,
        saturation: d.u8()?,
        min_value: d.u8()?,
        max_value: d.u8()?,
        pattern: GlowPattern::from_code(d.u8()?)?,
    })
}

fn encode_ssid(e: &mut Enc, ssid: &Ssid) {
    e.bytes(ssid.as_bytes());
}
fn decode_ssid(d: &mut Dec<'_, '_>) -> Option<Ssid> {
    Some(Ssid::from_octets(d.bytes()?))
}

fn encode_ap(e: &mut Enc, ap: &AccessPoint) {
    encode_ssid(e, &ap.ssid);
    e.array_u8(&ap.bssid);
    e.u8(ap.channel);
    e.i8(ap.rssi);
    e.bool(ap.secured);
}
fn decode_ap(d: &mut Dec<'_, '_>) -> Option<AccessPoint> {
    Some(AccessPoint {
        ssid: decode_ssid(d)?,
        bssid: d.array_u8()?,
        channel: d.u8()?,
        rssi: d.i8()?,
        secured: d.bool()?,
    })
}

fn encode_cert_names(e: &mut Enc, names: &CertNames) {
    e.u8(names.len);
    e.array_u8(&names.lengths);
    for entry in &names.entries {
        e.array_u8(entry);
    }
}
fn decode_cert_names(d: &mut Dec<'_, '_>) -> Option<CertNames> {
    let len = d.u8()?;
    if usize::from(len) > MAX_CERT_NAMES {
        return None;
    }
    let lengths = d.array_u8::<MAX_CERT_NAMES>()?;
    let mut entries = [[0u8; CERT_NAME_BYTES]; MAX_CERT_NAMES];
    for entry in &mut entries {
        *entry = d.array_u8()?;
    }
    Some(CertNames {
        entries,
        lengths,
        len,
    })
}

fn encode_lang(e: &mut Enc, lang: Lang) {
    e.u8(match lang {
        Lang::En => 0,
        Lang::ZhHans => 1,
        Lang::ZhHant => 2,
    });
}
fn decode_lang(d: &mut Dec<'_, '_>) -> Option<Lang> {
    Some(match d.u8()? {
        0 => Lang::En,
        1 => Lang::ZhHans,
        2 => Lang::ZhHant,
        _ => return None,
    })
}

fn encode_theme(e: &mut Enc, theme: ThemeId) {
    e.u8(match theme {
        ThemeId::Dark => 0,
        ThemeId::Light => 1,
    });
}
fn decode_theme(d: &mut Dec<'_, '_>) -> Option<ThemeId> {
    Some(match d.u8()? {
        0 => ThemeId::Dark,
        1 => ThemeId::Light,
        _ => return None,
    })
}

fn encode_scroll_mode(e: &mut Enc, mode: ScrollBarMode) {
    e.u8(mode.index());
}
fn decode_scroll_mode(d: &mut Dec<'_, '_>) -> Option<ScrollBarMode> {
    Some(match d.u8()? {
        0 => ScrollBarMode::Off,
        1 => ScrollBarMode::Auto,
        2 => ScrollBarMode::On,
        _ => return None,
    })
}

fn encode_empty_tone(e: &mut Enc, tone: EmptyTone) {
    e.u8(match tone {
        EmptyTone::Empty => 0,
        EmptyTone::Error => 1,
        EmptyTone::Success => 2,
        EmptyTone::Warning => 3,
    });
}
fn decode_empty_tone(d: &mut Dec<'_, '_>) -> Option<EmptyTone> {
    Some(match d.u8()? {
        0 => EmptyTone::Empty,
        1 => EmptyTone::Error,
        2 => EmptyTone::Success,
        3 => EmptyTone::Warning,
        _ => return None,
    })
}

fn encode_toast_tone(e: &mut Enc, tone: ToastTone) {
    e.u8(match tone {
        ToastTone::Info => 0,
        ToastTone::Success => 1,
        ToastTone::Warn => 2,
        ToastTone::Error => 3,
    });
}
fn decode_toast_tone(d: &mut Dec<'_, '_>) -> Option<ToastTone> {
    Some(match d.u8()? {
        0 => ToastTone::Info,
        1 => ToastTone::Success,
        2 => ToastTone::Warn,
        3 => ToastTone::Error,
        _ => return None,
    })
}

fn encode_glow_scope(e: &mut Enc, scope: GlowScope) {
    e.u8(match scope {
        GlowScope::Off => 0,
        GlowScope::Page => 1,
        GlowScope::Everywhere => 2,
    });
}
fn decode_glow_scope(d: &mut Dec<'_, '_>) -> Option<GlowScope> {
    Some(match d.u8()? {
        0 => GlowScope::Off,
        1 => GlowScope::Page,
        2 => GlowScope::Everywhere,
        _ => return None,
    })
}

fn encode_health(e: &mut Enc, health: Health) {
    match health {
        Health::Ready => {
            e.u8(0);
        }
        Health::Down(reason) => {
            e.u8(1);
            e.str(reason);
        }
    }
}
fn decode_health(d: &mut Dec<'_, '_>) -> Option<Health> {
    Some(match d.u8()? {
        0 => Health::Ready,
        1 => Health::Down(d.str()?),
        _ => return None,
    })
}

fn encode_audio_phase(e: &mut Enc, phase: AudioPhase) {
    e.u8(match phase {
        AudioPhase::Idle => 0,
        AudioPhase::Recording => 1,
        AudioPhase::Stopped => 2,
    });
}
fn decode_audio_phase(d: &mut Dec<'_, '_>) -> Option<AudioPhase> {
    Some(match d.u8()? {
        0 => AudioPhase::Idle,
        1 => AudioPhase::Recording,
        2 => AudioPhase::Stopped,
        _ => return None,
    })
}

fn encode_playback_phase(e: &mut Enc, phase: PlaybackPhase) {
    e.u8(match phase {
        PlaybackPhase::Idle => 0,
        PlaybackPhase::Playing => 1,
    });
}
fn decode_playback_phase(d: &mut Dec<'_, '_>) -> Option<PlaybackPhase> {
    Some(match d.u8()? {
        0 => PlaybackPhase::Idle,
        1 => PlaybackPhase::Playing,
        _ => return None,
    })
}

fn encode_sound(e: &mut Enc, sound: Sound) {
    e.u8(match sound {
        Sound::Tap => 0,
        Sound::Notice => 1,
        Sound::Warn => 2,
        Sound::Error => 3,
        Sound::Rise => 4,
        Sound::Sweep => 5,
    });
}
fn decode_sound(d: &mut Dec<'_, '_>) -> Option<Sound> {
    Some(match d.u8()? {
        0 => Sound::Tap,
        1 => Sound::Notice,
        2 => Sound::Warn,
        3 => Sound::Error,
        4 => Sound::Rise,
        5 => Sound::Sweep,
        _ => return None,
    })
}

fn encode_biquad(e: &mut Enc, q: &Biquad) {
    for value in [q.b0, q.b1, q.b2, q.a1, q.a2, q.x1, q.x2, q.y1, q.y2] {
        e.i32(value);
    }
}
fn decode_biquad(d: &mut Dec<'_, '_>) -> Option<Biquad> {
    Some(Biquad {
        b0: d.i32()?,
        b1: d.i32()?,
        b2: d.i32()?,
        a1: d.i32()?,
        a2: d.i32()?,
        x1: d.i32()?,
        x2: d.i32()?,
        y1: d.i32()?,
        y2: d.i32()?,
    })
}

fn encode_envelope(e: &mut Enc, envelope: &AudioEnvelope) {
    e.array_u16(&envelope.columns);
    e.array_u16(&envelope.weighted_columns);
    e.array_u16(&envelope.rms);
    e.array_u16(&envelope.weighted_rms);
    e.u16(envelope.cursor);
    e.u8(envelope.committed);
    e.u16(envelope.peak);
    e.u16(envelope.weighted_peak);
    e.u64(envelope.sum_squares);
    e.u64(envelope.weighted_sum_squares);
    encode_biquad(e, &envelope.weight.hum_shelf);
    encode_biquad(e, &envelope.weight.voice_shelf);
    encode_biquad(e, &envelope.weight.midband);
    e.u64(envelope.dba.avg_sq);
    e.u16(envelope.filled);
    e.bool(envelope.clipped);
    opt(e, envelope.columns_since_clip, |e, value| e.u16(value));
}
fn decode_envelope(d: &mut Dec<'_, '_>) -> Option<AudioEnvelope> {
    let columns = d.array_u16()?;
    let weighted_columns = d.array_u16()?;
    let rms = d.array_u16()?;
    let weighted_rms = d.array_u16()?;
    let cursor = d.u16()?;
    let committed = d.u8()?;
    let peak = d.u16()?;
    let weighted_peak = d.u16()?;
    let sum_squares = d.u64()?;
    let weighted_sum_squares = d.u64()?;
    let weight = AWeight {
        hum_shelf: decode_biquad(d)?,
        voice_shelf: decode_biquad(d)?,
        midband: decode_biquad(d)?,
    };
    let dba = DbaMeter { avg_sq: d.u64()? };
    let filled = d.u16()?;
    let clipped = d.bool()?;
    let columns_since_clip = read_opt(d, |d| d.u16())?;
    Some(AudioEnvelope {
        columns,
        weighted_columns,
        rms,
        weighted_rms,
        cursor,
        committed,
        peak,
        weighted_peak,
        sum_squares,
        weighted_sum_squares,
        weight,
        dba,
        filled,
        clipped,
        columns_since_clip,
    })
}

fn encode_http_error(e: &mut Enc, error: HttpError) {
    e.u8(match error {
        HttpError::NoLink => 0,
        HttpError::BadUrl => 1,
        HttpError::Dns => 2,
        HttpError::Connect => 3,
        HttpError::Io => 4,
        HttpError::TooSmall => 5,
        HttpError::Timeout => 6,
        HttpError::Tls => 7,
        HttpError::Cancelled => 8,
    });
}
fn decode_http_error(d: &mut Dec<'_, '_>) -> Option<HttpError> {
    Some(match d.u8()? {
        0 => HttpError::NoLink,
        1 => HttpError::BadUrl,
        2 => HttpError::Dns,
        3 => HttpError::Connect,
        4 => HttpError::Io,
        5 => HttpError::TooSmall,
        6 => HttpError::Timeout,
        7 => HttpError::Tls,
        8 => HttpError::Cancelled,
        _ => return None,
    })
}

fn encode_report(e: &mut Enc, report: FetchReport) {
    match report {
        FetchReport::Done { status, bytes } => {
            e.u8(0);
            e.u16(status);
            e.u32(bytes);
        }
        FetchReport::Failed(error) => {
            e.u8(1);
            encode_http_error(e, error);
        }
    }
}
fn decode_report(d: &mut Dec<'_, '_>) -> Option<FetchReport> {
    Some(match d.u8()? {
        0 => FetchReport::Done {
            status: d.u16()?,
            bytes: d.u32()?,
        },
        1 => FetchReport::Failed(decode_http_error(d)?),
        _ => return None,
    })
}

fn encode_answer(e: &mut Enc, answer: &Answer) {
    encode_report(e, answer.outcome);
    e.u32(answer.ms);
}
fn decode_answer(d: &mut Dec<'_, '_>) -> Option<Answer> {
    Some(Answer {
        outcome: decode_report(d)?,
        ms: d.u32()?,
    })
}

fn encode_url(e: &mut Enc, url: &Url) {
    e.bytes(url.as_bytes());
}
fn decode_url(d: &mut Dec<'_, '_>) -> Option<Url> {
    let bytes = d.bytes()?;
    if bytes.len() > URL_BYTES {
        return None;
    }
    let mut raw = [0u8; URL_BYTES];
    raw[..bytes.len()].copy_from_slice(bytes);
    Some(Url {
        bytes: raw,
        len: bytes.len() as u8,
    })
}

fn encode_http_phase(e: &mut Enc, phase: HttpPhase) {
    match phase {
        HttpPhase::Idle => e.u8(0),
        HttpPhase::Running {
            batch,
            tally,
            want,
            rows,
            lanes,
            cancel,
        } => {
            e.u8(1);
            e.bool(batch);
            e.u8(tally.answered);
            e.u8(tally.total);
            e.u8(want.0);
            e.u8(rows.0);
            e.u8(lanes.0);
            e.bool(cancel);
        }
    }
}
fn decode_http_phase(d: &mut Dec<'_, '_>) -> Option<HttpPhase> {
    Some(match d.u8()? {
        0 => HttpPhase::Idle,
        1 => HttpPhase::Running {
            batch: d.bool()?,
            tally: super::super::model::Tally {
                answered: d.u8()?,
                total: d.u8()?,
            },
            want: HttpBits(d.u8()?),
            rows: HttpBits(d.u8()?),
            lanes: HttpBits(d.u8()?),
            cancel: d.bool()?,
        },
        _ => return None,
    })
}

fn encode_http(e: &mut Enc, state: &HttpState) {
    opt(e, state.last.as_ref(), encode_answer);
    for url in &state.candidates {
        encode_url(e, url);
    }
    e.u8(state.count);
    for answer in &state.results {
        opt(e, answer.as_ref(), encode_answer);
    }
    encode_http_phase(e, state.phase);
    opt(e, state.last_batch.as_ref(), |e, tally| {
        e.u8(tally.answered);
        e.u8(tally.total);
    });
    opt(e, state.queued_gateway, |e, gateway| e.array_u8(&gateway));
}
fn decode_http(d: &mut Dec<'_, '_>) -> Option<HttpState> {
    let last = read_opt(d, decode_answer)?;
    let mut candidates = [Url::empty(); super::super::model::HTTP_CANDIDATES];
    for slot in &mut candidates {
        *slot = decode_url(d)?;
    }
    let count = d.u8()?;
    if usize::from(count) > super::super::model::HTTP_CANDIDATES {
        return None;
    }
    let mut results = [None; super::super::model::HTTP_CANDIDATES];
    for slot in &mut results {
        *slot = read_opt(d, decode_answer)?;
    }
    let phase = decode_http_phase(d)?;
    let last_batch = read_opt(d, |d| {
        Some(super::super::model::Tally {
            answered: d.u8()?,
            total: d.u8()?,
        })
    })?;
    let queued_gateway = read_opt(d, |d| d.array_u8::<4>())?;
    Some(HttpState {
        last,
        candidates,
        count,
        results,
        phase,
        last_batch,
        queued_gateway,
    })
}

fn encode_link_phase(e: &mut Enc, phase: LinkPhase) {
    match phase {
        LinkPhase::Off => e.u8(0),
        LinkPhase::Scanning => e.u8(1),
        LinkPhase::Connecting => e.u8(2),
        LinkPhase::Connected => e.u8(3),
        LinkPhase::Failed(error) => {
            e.u8(4);
            encode_network_error(e, error);
        }
    }
}
fn decode_link_phase(d: &mut Dec<'_, '_>) -> Option<LinkPhase> {
    Some(match d.u8()? {
        0 => LinkPhase::Off,
        1 => LinkPhase::Scanning,
        2 => LinkPhase::Connecting,
        3 => LinkPhase::Connected,
        4 => LinkPhase::Failed(decode_network_error(d)?),
        _ => return None,
    })
}

fn encode_network_error(e: &mut Enc, error: NetworkError) {
    e.u8(match error {
        NetworkError::Busy => 0,
        NetworkError::InvalidArguments => 1,
        NetworkError::NoMemory => 2,
        NetworkError::NotFound => 3,
        NetworkError::Credentials => 4,
        NetworkError::Driver => 5,
    });
}
fn decode_network_error(d: &mut Dec<'_, '_>) -> Option<NetworkError> {
    Some(match d.u8()? {
        0 => NetworkError::Busy,
        1 => NetworkError::InvalidArguments,
        2 => NetworkError::NoMemory,
        3 => NetworkError::NotFound,
        4 => NetworkError::Credentials,
        5 => NetworkError::Driver,
        _ => return None,
    })
}

fn encode_setup_host(e: &mut Enc, host: SetupHost) {
    e.u8(match host {
        SetupHost::Panel => 0,
        SetupHost::AccessPoint => 1,
    });
}
fn decode_setup_host(d: &mut Dec<'_, '_>) -> Option<SetupHost> {
    Some(match d.u8()? {
        0 => SetupHost::Panel,
        1 => SetupHost::AccessPoint,
        _ => return None,
    })
}

fn encode_network_mode(e: &mut Enc, mode: NetworkMode) {
    match mode {
        NetworkMode::Link => e.u8(0),
        NetworkMode::Browsing => e.u8(1),
        NetworkMode::Setup { host, cancellable } => {
            e.u8(2);
            encode_setup_host(e, host);
            e.bool(cancellable);
        }
    }
}
fn decode_network_mode(d: &mut Dec<'_, '_>) -> Option<NetworkMode> {
    Some(match d.u8()? {
        0 => NetworkMode::Link,
        1 => NetworkMode::Browsing,
        2 => NetworkMode::Setup {
            host: decode_setup_host(d)?,
            cancellable: d.bool()?,
        },
        _ => return None,
    })
}

fn encode_link(e: &mut Enc, link: &LinkStatus) {
    encode_link_phase(e, link.phase);
    opt(e, link.ap.as_ref(), encode_ap);
    opt(e, link.address, |e, address| {
        e.array_u8(&address.octets());
    });
    encode_network_mode(e, link.mode);
    e.bool(link.saved);
    opt(e, link.setup_password.as_ref(), |e, pass| {
        e.bytes(pass.as_bytes());
    });
}
fn decode_link(d: &mut Dec<'_, '_>) -> Option<LinkStatus> {
    let phase = decode_link_phase(d)?;
    let ap = read_opt(d, decode_ap)?;
    let address = read_opt(d, |d| Some(Ipv4::from_octets(d.array_u8::<4>()?)))?;
    let mode = decode_network_mode(d)?;
    let saved = d.bool()?;
    let setup_password = read_opt(d, |d| {
        let bytes = d.bytes()?;
        if bytes.len() != crate::drivers::network::SETUP_PASS_LEN {
            return None;
        }
        let mut octets = [0u8; crate::drivers::network::SETUP_PASS_LEN];
        octets.copy_from_slice(bytes);
        Some(SetupPass::from_array(octets))
    })?;
    Some(LinkStatus {
        phase,
        ap,
        address,
        mode,
        saved,
        setup_password,
    })
}

fn encode_ap_list(e: &mut Enc, list: &ApList) {
    for ap in &list.entries {
        encode_ap(e, ap);
    }
    e.u8(list.len);
    e.u8(list.saved);
}
fn decode_ap_list(d: &mut Dec<'_, '_>) -> Option<ApList> {
    let mut entries = [AccessPoint::EMPTY; MAX_LISTED_APS];
    for slot in &mut entries {
        *slot = decode_ap(d)?;
    }
    let len = d.u8()?;
    if usize::from(len) > MAX_LISTED_APS {
        return None;
    }
    let saved = d.u8()?;
    Some(ApList {
        entries,
        len,
        saved,
    })
}

fn encode_motion_sample(e: &mut Enc, sample: &MotionSample) {
    for value in sample.raw_accel {
        e.i16(value);
    }
    for value in sample.raw_gyro {
        e.i16(value);
    }
    for value in sample.accel_mg {
        e.i32(value);
    }
    for value in sample.gyro_dps_x10 {
        e.i32(value);
    }
    for value in sample.tilt_deg_x10 {
        e.i16(value);
    }
    e.u8(sample.status);
    e.i32(sample.tap_residual_mg);
    e.i32(sample.gravity_deviation_mg);
    e.i32(sample.shake_residual_mg);
    e.bool(sample.valid);
}
fn decode_motion_sample(d: &mut Dec<'_, '_>) -> Option<MotionSample> {
    let mut sample = MotionSample::default();
    for slot in &mut sample.raw_accel {
        *slot = d.i16()?;
    }
    for slot in &mut sample.raw_gyro {
        *slot = d.i16()?;
    }
    for slot in &mut sample.accel_mg {
        *slot = d.i32()?;
    }
    for slot in &mut sample.gyro_dps_x10 {
        *slot = d.i32()?;
    }
    for slot in &mut sample.tilt_deg_x10 {
        *slot = d.i16()?;
    }
    sample.status = d.u8()?;
    sample.tap_residual_mg = d.i32()?;
    sample.gravity_deviation_mg = d.i32()?;
    sample.shake_residual_mg = d.i32()?;
    sample.valid = d.bool()?;
    Some(sample)
}

fn encode_motion_counts(e: &mut Enc, counts: &MotionCounts) {
    for value in [
        counts.taps,
        counts.double_taps,
        counts.triple_taps,
        counts.still,
        counts.moving,
        counts.activity,
        counts.steps,
        counts.tilt_enters,
        counts.tilt_exits,
        counts.shakes,
        counts.lifts,
        counts.places,
        counts.portraits,
        counts.landscapes,
    ] {
        e.u16(value);
    }
}
fn decode_motion_counts(d: &mut Dec<'_, '_>) -> Option<MotionCounts> {
    let mut values = [0u16; 14];
    for slot in &mut values {
        *slot = d.u16()?;
    }
    Some(MotionCounts {
        taps: values[0],
        double_taps: values[1],
        triple_taps: values[2],
        still: values[3],
        moving: values[4],
        activity: values[5],
        steps: values[6],
        tilt_enters: values[7],
        tilt_exits: values[8],
        shakes: values[9],
        lifts: values[10],
        places: values[11],
        portraits: values[12],
        landscapes: values[13],
    })
}

fn encode_window_geometry(e: &mut Enc, g: &WindowGeometry) {
    e.u16(g.out_width);
    e.u16(g.out_height);
    e.u16(g.win_width);
    e.u16(g.win_height);
    e.u16(g.row_start);
    e.u16(g.col_start);
    e.u8(g.subsample);
    e.u8(g.scalar);
    e.array_u8(&g.sub_bins);
    e.bool(g.crop_enabled);
}

fn decode_window_geometry(d: &mut Dec<'_, '_>) -> Option<WindowGeometry> {
    Some(WindowGeometry {
        out_width: d.u16()?,
        out_height: d.u16()?,
        win_width: d.u16()?,
        win_height: d.u16()?,
        row_start: d.u16()?,
        col_start: d.u16()?,
        subsample: d.u8()?,
        scalar: d.u8()?,
        sub_bins: d.array_u8::<8>()?,
        crop_enabled: d.bool()?,
    })
}

fn encode_camera(e: &mut Enc, camera: &CameraSnapshot) {
    let counters = &camera.counters;
    e.u32(counters.frames);
    e.u32(counters.repeated);
    e.u32(counters.restarts);
    e.u32(counters.finished);
    opt(e, camera.geometry.as_ref(), encode_window_geometry);
    e.bool(camera.starting);
    opt(e, camera.fault, |e, fault| e.str(fault));
}

fn decode_camera(d: &mut Dec<'_, '_>) -> Option<CameraSnapshot> {
    let counters = CameraCounters {
        frames: d.u32()?,
        repeated: d.u32()?,
        restarts: d.u32()?,
        finished: d.u32()?,
    };
    let geometry = read_opt(d, decode_window_geometry)?;
    let starting = d.bool()?;
    let fault = read_opt(d, |d| d.str())?;
    Some(CameraSnapshot {
        counters,
        geometry,
        starting,
        fault,
    })
}

fn encode_recording(e: &mut Enc, recording: &RecordingSnapshot) {
    for item in &recording.items {
        e.u8(item.id);
        e.u32(item.ms);
        e.u32(item.bytes);
    }
    e.u8(recording.len);
    e.bool(recording.active);
    opt(e, recording.playing, |e, id| e.u8(id));
}
fn decode_recording(d: &mut Dec<'_, '_>) -> Option<RecordingSnapshot> {
    let mut items = [RecordingSummary::default(); MAX_RECORDINGS];
    for slot in &mut items {
        *slot = RecordingSummary {
            id: d.u8()?,
            ms: d.u32()?,
            bytes: d.u32()?,
        };
    }
    let len = d.u8()?;
    if usize::from(len) > MAX_RECORDINGS {
        return None;
    }
    let active = d.bool()?;
    let playing = read_opt(d, |d| d.u8())?;
    Some(RecordingSnapshot {
        items,
        len,
        active,
        playing,
    })
}

fn encode_local_media(e: &mut Enc, media: &LocalMediaState) {
    e.u8(media.kind.code());
    e.u8(media.phase.code());
    e.bytes(media.path.as_bytes());
    e.u8(media.error.code());
    e.u16(media.generation);
    e.bool(media.paused);
}

fn decode_local_media(d: &mut Dec<'_, '_>) -> Option<LocalMediaState> {
    let kind = LocalMediaKind::from_code(d.u8()?)?;
    let phase = LocalMediaPhase::from_code(d.u8()?)?;
    let path = FilePath::from_bytes(d.bytes()?)?;
    let error = LocalMediaError::from_code(d.u8()?)?;
    let generation = d.u16()?;
    let paused = d.bool()?;
    Some(LocalMediaState {
        kind,
        phase,
        path,
        error,
        generation,
        paused,
    })
}

fn encode_audio(e: &mut Enc, audio: &FrameAudioSnapshot) {
    encode_audio_phase(e, audio.phase);
    encode_envelope(e, &audio.envelope);
    e.u32(audio.elapsed_ms);
    e.u16(audio.restarts);
    e.u16(audio.dba_lsb);
    encode_health(e, audio.health);
}
fn decode_audio(d: &mut Dec<'_, '_>) -> Option<FrameAudioSnapshot> {
    Some(FrameAudioSnapshot {
        phase: decode_audio_phase(d)?,
        envelope: decode_envelope(d)?,
        elapsed_ms: d.u32()?,
        restarts: d.u16()?,
        dba_lsb: d.u16()?,
        health: decode_health(d)?,
    })
}

fn encode_playback(e: &mut Enc, playback: &PlaybackSnapshot) {
    encode_playback_phase(e, playback.phase);
    encode_sound(e, playback.sound);
    e.bool(playback.muted);
    e.u8(playback.volume);
    e.u16(playback.plays);
    e.u16(playback.dropped);
    encode_health(e, playback.health);
    e.array_u8(&playback.peaks);
}
fn decode_playback(d: &mut Dec<'_, '_>) -> Option<PlaybackSnapshot> {
    Some(PlaybackSnapshot {
        phase: decode_playback_phase(d)?,
        sound: decode_sound(d)?,
        muted: d.bool()?,
        volume: d.u8()?,
        plays: d.u16()?,
        dropped: d.u16()?,
        health: decode_health(d)?,
        peaks: d.array_u8()?,
    })
}

fn encode_swipe(e: &mut Enc, direction: SwipeDirection) {
    e.u8(match direction {
        SwipeDirection::Up => 0,
        SwipeDirection::Down => 1,
        SwipeDirection::Left => 2,
        SwipeDirection::Right => 3,
        SwipeDirection::UpLeft => 4,
        SwipeDirection::UpRight => 5,
        SwipeDirection::DownLeft => 6,
        SwipeDirection::DownRight => 7,
    });
}
fn decode_swipe(d: &mut Dec<'_, '_>) -> Option<SwipeDirection> {
    Some(match d.u8()? {
        0 => SwipeDirection::Up,
        1 => SwipeDirection::Down,
        2 => SwipeDirection::Left,
        3 => SwipeDirection::Right,
        4 => SwipeDirection::UpLeft,
        5 => SwipeDirection::UpRight,
        6 => SwipeDirection::DownLeft,
        7 => SwipeDirection::DownRight,
        _ => return None,
    })
}

fn encode_touch_mark(e: &mut Enc, mark: TouchMark) {
    match mark {
        TouchMark::Tap => e.u8(0),
        TouchMark::Hold => e.u8(1),
        TouchMark::Swipe(direction) => {
            e.u8(2);
            encode_swipe(e, direction);
        }
    }
}
fn decode_touch_mark(d: &mut Dec<'_, '_>) -> Option<TouchMark> {
    Some(match d.u8()? {
        0 => TouchMark::Tap,
        1 => TouchMark::Hold,
        2 => TouchMark::Swipe(decode_swipe(d)?),
        _ => return None,
    })
}

fn encode_button_mark(e: &mut Enc, mark: ButtonMark) {
    e.u8(match mark {
        ButtonMark::Click => 0,
        ButtonMark::DoubleClick => 1,
        ButtonMark::TripleClick => 2,
        ButtonMark::LongPress => 3,
    });
}
fn decode_button_mark(d: &mut Dec<'_, '_>) -> Option<ButtonMark> {
    Some(match d.u8()? {
        0 => ButtonMark::Click,
        1 => ButtonMark::DoubleClick,
        2 => ButtonMark::TripleClick,
        3 => ButtonMark::LongPress,
        _ => return None,
    })
}

fn encode_remote_mark(e: &mut Enc, mark: RemoteMark) {
    e.u8(match mark {
        RemoteMark::Page => 0,
        RemoteMark::Light => 1,
        RemoteMark::Audio => 2,
        RemoteMark::Play => 3,
        RemoteMark::Mute => 4,
        RemoteMark::Rec => 5,
        RemoteMark::Net => 6,
        RemoteMark::Reboot => 7,
        RemoteMark::Set => 8,
    });
}
fn decode_remote_mark(d: &mut Dec<'_, '_>) -> Option<RemoteMark> {
    Some(match d.u8()? {
        0 => RemoteMark::Page,
        1 => RemoteMark::Light,
        2 => RemoteMark::Audio,
        3 => RemoteMark::Play,
        4 => RemoteMark::Mute,
        5 => RemoteMark::Rec,
        6 => RemoteMark::Net,
        7 => RemoteMark::Reboot,
        8 => RemoteMark::Set,
        _ => return None,
    })
}

fn encode_input_mark(e: &mut Enc, mark: InputMark) {
    match mark {
        InputMark::Touch(mark) => {
            e.u8(0);
            encode_touch_mark(e, mark);
        }
        InputMark::Button(mark) => {
            e.u8(1);
            encode_button_mark(e, mark);
        }
        InputMark::Remote(mark) => {
            e.u8(2);
            encode_remote_mark(e, mark);
        }
    }
}
fn decode_input_mark(d: &mut Dec<'_, '_>) -> Option<InputMark> {
    Some(match d.u8()? {
        0 => InputMark::Touch(decode_touch_mark(d)?),
        1 => InputMark::Button(decode_button_mark(d)?),
        2 => InputMark::Remote(decode_remote_mark(d)?),
        _ => return None,
    })
}

fn encode_link_mark(e: &mut Enc, mark: LinkMark) {
    e.u8(match mark {
        LinkMark::Off => 0,
        LinkMark::Joining => 1,
        LinkMark::Up => 2,
        LinkMark::Failed => 3,
    });
}
fn decode_link_mark(d: &mut Dec<'_, '_>) -> Option<LinkMark> {
    Some(match d.u8()? {
        0 => LinkMark::Off,
        1 => LinkMark::Joining,
        2 => LinkMark::Up,
        3 => LinkMark::Failed,
        _ => return None,
    })
}

fn encode_time(e: &mut Enc, time: TimeOfDay) {
    e.u8(time.hour);
    e.u8(time.minute);
    e.u8(time.second);
}
fn decode_time(d: &mut Dec<'_, '_>) -> Option<TimeOfDay> {
    Some(TimeOfDay {
        hour: d.u8()?,
        minute: d.u8()?,
        second: d.u8()?,
    })
}

fn encode_month_day(e: &mut Enc, date: MonthDay) {
    e.u16(date.year);
    e.u8(date.month);
    e.u8(date.day);
}
fn decode_month_day(d: &mut Dec<'_, '_>) -> Option<MonthDay> {
    Some(MonthDay {
        year: d.u16()?,
        month: d.u8()?,
        day: d.u8()?,
    })
}

fn encode_status(e: &mut Enc, status: &StatusSnapshot) {
    for value in [
        status.recording,
        status.camera,
        status.playing,
        status.mic_live,
        status.speaker_live,
        status.muted,
        status.serving,
        status.tls,
        status.upload,
        status.download,
    ] {
        e.bool(value);
    }
    e.u16(status.resume_secs);
    opt(e, status.input, encode_input_mark);
    e.u8(status.input_alpha);
    opt(e, status.link_notice, encode_link_mark);
    e.u8(status.link_alpha);
    opt(e, status.clock, encode_time);
    opt(e, status.link, encode_link_mark);
    opt(e, status.attitude, |e, tilt| {
        for value in tilt {
            e.i16(value);
        }
    });
    e.array_u8(&status.playback_wave);
    e.array_u8(&status.recording_wave);
}
fn decode_status(d: &mut Dec<'_, '_>) -> Option<StatusSnapshot> {
    let recording = d.bool()?;
    let camera = d.bool()?;
    let playing = d.bool()?;
    let mic_live = d.bool()?;
    let speaker_live = d.bool()?;
    let muted = d.bool()?;
    let serving = d.bool()?;
    let tls = d.bool()?;
    let upload = d.bool()?;
    let download = d.bool()?;
    let resume_secs = d.u16()?;
    let input = read_opt(d, decode_input_mark)?;
    let input_alpha = d.u8()?;
    let link_notice = read_opt(d, decode_link_mark)?;
    let link_alpha = d.u8()?;
    let clock = read_opt(d, decode_time)?;
    let link = read_opt(d, decode_link_mark)?;
    let attitude = read_opt(d, |d| Some([d.i16()?, d.i16()?, d.i16()?]))?;
    let playback_wave = d.array_u8()?;
    let recording_wave = d.array_u8()?;
    Some(StatusSnapshot {
        recording,
        camera,
        playing,
        mic_live,
        speaker_live,
        muted,
        serving,
        tls,
        resume_secs,
        upload,
        download,
        input,
        input_alpha,
        link_notice,
        link_alpha,
        clock,
        link,
        attitude,
        playback_wave,
        recording_wave,
    })
}

fn encode_shift(e: &mut Enc, shift: TextShift) {
    e.u8(match shift {
        TextShift::Off => 0,
        TextShift::OneShot => 1,
        TextShift::Locked => 2,
    });
}
fn decode_shift(d: &mut Dec<'_, '_>) -> Option<TextShift> {
    Some(match d.u8()? {
        0 => TextShift::Off,
        1 => TextShift::OneShot,
        2 => TextShift::Locked,
        _ => return None,
    })
}

fn encode_pending(e: &mut Enc, pending: &TextPending) {
    e.u8(pending.face);
    e.u8(pending.index);
    e.bool(pending.shifted);
    e.u32(pending.at_ms);
}
fn decode_pending(d: &mut Dec<'_, '_>) -> Option<TextPending> {
    Some(TextPending {
        face: d.u8()?,
        index: d.u8()?,
        shifted: d.bool()?,
        at_ms: d.u32()?,
    })
}

fn encode_entry_shift(e: &mut Enc, shift: EntryShift) {
    e.u8(match shift {
        EntryShift::Off => 0,
        EntryShift::OneShot => 1,
        EntryShift::Locked => 2,
    });
}
fn decode_entry_shift(d: &mut Dec<'_, '_>) -> Option<EntryShift> {
    Some(match d.u8()? {
        0 => EntryShift::Off,
        1 => EntryShift::OneShot,
        2 => EntryShift::Locked,
        _ => return None,
    })
}
fn encode_entry_pending(e: &mut Enc, pending: &EntryPending) {
    e.u8(pending.face);
    e.u8(pending.index);
    e.bool(pending.shifted);
    e.u32(pending.at_ms);
}
fn decode_entry_pending(d: &mut Dec<'_, '_>) -> Option<EntryPending> {
    Some(EntryPending {
        face: d.u8()?,
        index: d.u8()?,
        shifted: d.bool()?,
        at_ms: d.u32()?,
    })
}

fn encode_selection(e: &mut Enc, selection: Selection) {
    e.u16(selection.anchor);
    e.u16(selection.focus);
}
fn decode_selection(d: &mut Dec<'_, '_>) -> Option<Selection> {
    Some(Selection {
        anchor: d.u16()?,
        focus: d.u16()?,
    })
}

fn encode_side(e: &mut Enc, side: Side) {
    e.u8(match side {
        Side::Left => 0,
        Side::Right => 1,
    });
}
fn decode_side(d: &mut Dec<'_, '_>) -> Option<Side> {
    Some(match d.u8()? {
        0 => Side::Left,
        1 => Side::Right,
        _ => return None,
    })
}

fn encode_layer(e: &mut Enc, layer: Layer) {
    e.u8(layer.code() as u8);
}
fn decode_layer(d: &mut Dec<'_, '_>) -> Option<Layer> {
    Some(Layer::from_code(u16::from(d.u8()?)))
}

fn encode_script(e: &mut Enc, script: Script) {
    e.u8(match script {
        Script::Simplified => 0,
        Script::Traditional => 1,
    });
}
fn decode_script(d: &mut Dec<'_, '_>) -> Option<Script> {
    Some(match d.u8()? {
        0 => Script::Simplified,
        1 => Script::Traditional,
        _ => return None,
    })
}

fn encode_log_config(e: &mut Enc, config: LogConfig) {
    e.bool(config.enabled);
    e.u16(config.flush_interval_secs);
    e.u32(config.segment_bytes);
    e.u32(config.total_bytes);
    e.u16(config.retention_days);
}
fn decode_log_config(d: &mut Dec<'_, '_>) -> Option<LogConfig> {
    Some(LogConfig {
        enabled: d.bool()?,
        flush_interval_secs: d.u16()?,
        segment_bytes: d.u32()?,
        total_bytes: d.u32()?,
        retention_days: d.u16()?,
    })
}

fn encode_text<const N: usize>(e: &mut Enc, text: &Text<N>) {
    e.array_u8(&text.octets);
    e.u8(text.len);
    e.u8(text.cursor);
    encode_shift(e, text.shift);
    encode_layer(e, text.layer);
    opt(e, text.pending.as_ref(), |e, pending| {
        encode_pending(e, pending)
    });
    opt(e, text.shift_at, |e, at| e.u32(at));
    e.array_u8(&text.compose);
    e.u8(text.compose_len);
    e.bool(text.ime);
    encode_script(e, text.script);
    e.i32(text.strip);
    e.i32(text.strip_base);
    e.bool(text.strip_drag);
    e.i32(text.strip_viewport);
    opt(e, text.sel, encode_selection);
    opt(e, text.grab, encode_side);
    e.bool(text.caret_bar);
}
fn decode_text<const N: usize>(d: &mut Dec<'_, '_>) -> Option<Text<N>> {
    let octets = d.array_u8()?;
    let len = d.u8()?;
    if usize::from(len) > N {
        return None;
    }
    let cursor = d.u8()?;
    if usize::from(cursor) > N {
        return None;
    }
    let shift = decode_shift(d)?;
    let layer = decode_layer(d)?;
    let pending = read_opt(d, decode_pending)?;
    let shift_at = read_opt(d, |d| d.u32())?;
    let compose = d.array_u8::<COMPOSE>()?;
    let compose_len = d.u8()?;
    if usize::from(compose_len) > COMPOSE {
        return None;
    }
    let ime = d.bool()?;
    let script = decode_script(d)?;
    let strip = d.i32()?;
    let strip_base = d.i32()?;
    let strip_drag = d.bool()?;
    let strip_viewport = d.i32()?;
    let sel = read_opt(d, decode_selection)?;
    let grab = read_opt(d, decode_side)?;
    let caret_bar = d.bool()?;
    Some(Text {
        octets,
        len,
        cursor,
        shift,
        layer,
        pending,
        shift_at,
        compose,
        compose_len,
        ime,
        script,
        strip,
        strip_base,
        strip_drag,
        strip_viewport,
        sel,
        grab,
        caret_bar,
    })
}

fn encode_entry(e: &mut Enc, entry: &Entry) {
    let octets: [u8; PASSWORD_BYTES - 1] = entry.octets;
    e.array_u8(&octets);
    e.u8(entry.len);
    encode_entry_shift(e, entry.shift);
    encode_layer(e, entry.layer);
    opt(e, entry.pending.as_ref(), |e, pending| {
        encode_entry_pending(e, pending)
    });
    opt(e, entry.shift_at, |e, at| e.u32(at));
}
fn decode_entry(d: &mut Dec<'_, '_>) -> Option<Entry> {
    let octets = d.array_u8::<{ PASSWORD_BYTES - 1 }>()?;
    let len = d.u8()?;
    if usize::from(len) >= PASSWORD_BYTES {
        return None;
    }
    let shift = decode_entry_shift(d)?;
    let layer = decode_layer(d)?;
    let pending = read_opt(d, decode_entry_pending)?;
    let shift_at = read_opt(d, |d| d.u32())?;
    Some(Entry {
        octets,
        len,
        shift,
        layer,
        pending,
        shift_at,
    })
}

fn encode_confirm(e: &mut Enc, confirm: &Confirm) {
    match confirm {
        Confirm::Leave => e.u8(0),
        Confirm::Forget(ap) => {
            e.u8(1);
            encode_ap(e, ap);
        }
    }
}
fn decode_confirm(d: &mut Dec<'_, '_>) -> Option<Confirm> {
    Some(match d.u8()? {
        0 => Confirm::Leave,
        1 => Confirm::Forget(decode_ap(d)?),
        _ => return None,
    })
}

fn encode_setup_wait(e: &mut Enc, wait: &SetupWait) {
    match wait {
        SetupWait::Host(host) => {
            e.u8(0);
            encode_setup_host(e, *host);
        }
        SetupWait::Open(open) => {
            e.u8(1);
            e.bool(*open);
        }
    }
}
fn decode_setup_wait(d: &mut Dec<'_, '_>) -> Option<SetupWait> {
    Some(match d.u8()? {
        0 => SetupWait::Host(decode_setup_host(d)?),
        1 => SetupWait::Open(d.bool()?),
        _ => return None,
    })
}

fn encode_network_view(e: &mut Enc, view: &NetworkView) {
    opt(e, view.selected.as_ref(), encode_ap);
    opt(e, view.entry.as_ref(), encode_entry);
    e.bool(view.keyboard);
    e.bool(view.revealed);
    opt(e, view.refused, encode_network_error);
    e.u8(view.list_top);
    opt(e, view.confirm.as_ref(), |e, confirm| {
        encode_confirm(e, confirm)
    });
    e.bool(view.rescan_wait);
    e.bool(view.join_wait);
    opt(e, view.setup_wait.as_ref(), |e, wait| {
        encode_setup_wait(e, wait)
    });
}
fn decode_network_view(d: &mut Dec<'_, '_>) -> Option<NetworkView> {
    Some(NetworkView {
        selected: read_opt(d, decode_ap)?,
        entry: read_opt(d, decode_entry)?,
        keyboard: d.bool()?,
        revealed: d.bool()?,
        refused: read_opt(d, decode_network_error)?,
        list_top: d.u8()?,
        confirm: read_opt(d, decode_confirm)?,
        rescan_wait: d.bool()?,
        join_wait: d.bool()?,
        setup_wait: read_opt(d, decode_setup_wait)?,
    })
}

fn encode_scroll_area(e: &mut Enc, area: &ScrollAreaViewData) {
    e.rect(area.rect);
    e.rect(area.header);
    e.rect(area.gutter);
    e.i16(area.offset);
    e.i16(area.max);
    e.u8(area.bar_alpha);
}
fn decode_scroll_area(d: &mut Dec<'_, '_>) -> Option<ScrollAreaViewData> {
    Some(ScrollAreaViewData {
        rect: d.rect()?,
        header: d.rect()?,
        gutter: d.rect()?,
        offset: d.i16()?,
        max: d.i16()?,
        bar_alpha: d.u8()?,
    })
}

fn encode_scroll_frame(e: &mut Enc, frame: &ScrollFrame) {
    for area in &frame.areas {
        encode_scroll_area(e, area);
    }
    e.bool(frame.moving);
    encode_scroll_mode(e, frame.mode);
    e.bool(frame.bar_active);
    e.u8(frame.count);
}
fn decode_scroll_frame(d: &mut Dec<'_, '_>) -> Option<ScrollFrame> {
    let mut areas = [ScrollAreaViewData::default(); MAX_SCROLL_AREAS];
    for slot in &mut areas {
        *slot = decode_scroll_area(d)?;
    }
    Some(ScrollFrame {
        areas,
        moving: d.bool()?,
        mode: decode_scroll_mode(d)?,
        bar_active: d.bool()?,
        count: d.u8()?,
    })
}

fn encode_wheel(e: &mut Enc, wheel: WheelViewData) {
    e.i32(wheel.position);
    e.u16(wheel.count);
    e.bool(wheel.wrap);
    e.bool(wheel.moving);
}
fn decode_wheel(d: &mut Dec<'_, '_>) -> Option<WheelViewData> {
    Some(WheelViewData {
        position: d.i32()?,
        count: d.u16()?,
        wrap: d.bool()?,
        moving: d.bool()?,
    })
}

fn encode_picker_open(e: &mut Enc, open: PickerOpen) {
    e.u8(match open {
        PickerOpen::None => 0,
        PickerOpen::Date => 1,
        PickerOpen::Month => 2,
        PickerOpen::Time => 3,
    });
}
fn decode_picker_open(d: &mut Dec<'_, '_>) -> Option<PickerOpen> {
    Some(match d.u8()? {
        0 => PickerOpen::None,
        1 => PickerOpen::Date,
        2 => PickerOpen::Month,
        3 => PickerOpen::Time,
        _ => return None,
    })
}

fn encode_picker(e: &mut Enc, picker: &PickerViewData) {
    encode_picker_open(e, picker.open);
    for wheel in &picker.date {
        encode_wheel(e, *wheel);
    }
    encode_month_day(e, picker.month);
    for wheel in &picker.time.wheels {
        encode_wheel(e, *wheel);
    }
    e.u8(picker.time.columns);
    e.bool(picker.moving);
}
fn decode_picker(d: &mut Dec<'_, '_>) -> Option<PickerViewData> {
    let open = decode_picker_open(d)?;
    let mut date = [WheelViewData::default(); 3];
    for slot in &mut date {
        *slot = decode_wheel(d)?;
    }
    let month = decode_month_day(d)?;
    let mut time = TimeViewData::default();
    for wheel in &mut time.wheels {
        *wheel = decode_wheel(d)?;
    }
    time.columns = d.u8()?;
    let moving = d.bool()?;
    Some(PickerViewData {
        open,
        date,
        month,
        time,
        moving,
    })
}

fn encode_text_snapshot(e: &mut Enc, text: &TextSnapshot) {
    for line in &text.lines {
        e.u16(line.start);
        e.u16(line.end);
        e.u16(line.width);
    }
    e.u8(text.line_count);
    for &row in &text.rows {
        e.u16(row);
    }
    e.u16(text.missing);
    e.bool(text.ascii);
    opt(e, text.selection, |e, selection| {
        encode_selection(e, selection)
    });
    e.u8(text.active);
    e.bool(text.file);
    e.u16(text.page);
    e.bool(text.more);
    e.bool(text.limited);
    let window_len = usize::from(text.window_len).min(text.window.len());
    e.bytes(&text.window[..window_len]);
}
fn decode_text_snapshot(d: &mut Dec<'_, '_>) -> Option<TextSnapshot> {
    let mut lines = [TextLine::default(); super::TEXT_LINES];
    for slot in &mut lines {
        *slot = TextLine {
            start: d.u16()?,
            end: d.u16()?,
            width: d.u16()?,
        };
    }
    let line_count = d.u8()?;
    if usize::from(line_count) > super::TEXT_LINES {
        return None;
    }
    let mut rows = [0u16; super::TEXT_ROWS];
    for slot in &mut rows {
        *slot = d.u16()?;
    }
    let missing = d.u16()?;
    let ascii = d.bool()?;
    let selection = read_opt(d, decode_selection)?;
    let active = d.u8()?;
    let file = d.bool()?;
    let page = d.u16()?;
    let more = d.bool()?;
    let limited = d.bool()?;
    let bytes = d.bytes()?;
    if bytes.len() > crate::shared::text::TEXT_WINDOW_BYTES {
        return None;
    }
    let mut window = [0u8; crate::shared::text::TEXT_WINDOW_BYTES];
    window[..bytes.len()].copy_from_slice(bytes);
    Some(TextSnapshot {
        lines,
        line_count,
        rows,
        missing,
        ascii,
        selection,
        active,
        window,
        window_len: bytes.len() as u16,
        file,
        page,
        more,
        limited,
    })
}

fn encode_list_view(e: &mut Enc, view: &ListViewData) {
    e.i16(view.pull);
    e.u8(match view.refresh {
        Refresh::Idle => 0,
        Refresh::Running => 1,
    });
    e.u8(match view.more {
        More::Idle => 0,
        More::Running => 1,
        More::End => 2,
        More::Failed => 3,
    });
    opt(e, view.selected, |e, row| e.u16(row));
    opt(e, view.reveal, |e, (row, offset)| {
        e.u16(row);
        e.i16(offset);
    });
}
fn decode_list_view(d: &mut Dec<'_, '_>) -> Option<ListViewData> {
    Some(ListViewData {
        pull: d.i16()?,
        refresh: match d.u8()? {
            0 => Refresh::Idle,
            1 => Refresh::Running,
            _ => return None,
        },
        more: match d.u8()? {
            0 => More::Idle,
            1 => More::Running,
            2 => More::End,
            3 => More::Failed,
            _ => return None,
        },
        selected: read_opt(d, |d| d.u16())?,
        reveal: read_opt(d, |d| Some((d.u16()?, d.i16()?)))?,
    })
}

fn encode_file_error(e: &mut Enc, error: FileError) {
    e.u8(match error {
        FileError::Unavailable => 0,
        FileError::NoSuchFile => 1,
        FileError::AlreadyExists => 2,
        FileError::NotADirectory => 3,
        FileError::IsADirectory => 4,
        FileError::DirectoryNotEmpty => 5,
        FileError::InvalidPath => 6,
        FileError::InvalidOffset => 7,
        FileError::NoSpace => 8,
        FileError::ReadOnly => 9,
        FileError::Unsupported => 10,
        FileError::Io => 11,
        FileError::Busy => 12,
        FileError::TooLarge => 13,
        FileError::Other => 14,
    });
}

fn decode_file_error(code: u8) -> Option<FileError> {
    Some(match code {
        0 => FileError::Unavailable,
        1 => FileError::NoSuchFile,
        2 => FileError::AlreadyExists,
        3 => FileError::NotADirectory,
        4 => FileError::IsADirectory,
        5 => FileError::DirectoryNotEmpty,
        6 => FileError::InvalidPath,
        7 => FileError::InvalidOffset,
        8 => FileError::NoSpace,
        9 => FileError::ReadOnly,
        10 => FileError::Unsupported,
        11 => FileError::Io,
        12 => FileError::Busy,
        13 => FileError::TooLarge,
        14 => FileError::Other,
        _ => return None,
    })
}

fn encode_files(e: &mut Enc, files: &FilesSnapshot) {
    e.bytes(files.path.as_bytes());
    e.u8(files.row_count);
    for row in files.rows() {
        e.bytes(row.name());
        e.bool(row.is_dir);
        e.u64(row.size);
        e.bool(row.playable);
        e.bool(row.playing);
    }
    e.u16(files.total);
    e.u16(files.page);
    e.u16(files.pages);
    e.bool(files.can_prev);
    e.bool(files.can_next);
    e.bool(files.has_space);
    e.u64(files.space_total);
    e.u64(files.space_free);
    e.bool(files.busy);
    e.bool(files.loaded);
    opt(e, files.error, encode_file_error);
    e.u8(match files.dialog {
        FileDialog::None => 0,
        FileDialog::Delete(index) => 1 + index.min(FILE_ROWS as u8 - 1),
        FileDialog::NewFolder => 8,
        FileDialog::Rename(index) => 9 + index.min(FILE_ROWS as u8 - 1),
    });
    encode_text(e, &files.text);
    e.bool(files.focused);
    e.bool(files.invalid);
    opt(e, files.playing, |e, id| e.u8(id));
    opt(e, files.row_open, |e, row| e.u8(row));
    e.i16(files.row_reveal);
    e.bool(files.row_drag);
    e.bool(files.row_settle);
    opt(e, files.menu_row, |e, row| e.u8(row));
    e.i16(files.menu_x);
    e.i16(files.menu_y);
    e.bool(files.marquee);
    e.u16(files.marquee_offset);
}

fn decode_files(d: &mut Dec<'_, '_>) -> Option<FilesSnapshot> {
    let path = FilePath::from_bytes(d.bytes()?)?;
    let row_count = d.u8()?;
    if usize::from(row_count) > FILE_ROWS {
        return None;
    }
    let mut rows = [FileRow::default(); FILE_ROWS];
    for row in &mut rows[..usize::from(row_count)] {
        let name = d.bytes()?;
        if name.len() > FILE_NAME_BYTES {
            return None;
        }
        row.set_name(name);
        row.is_dir = d.bool()?;
        row.size = d.u64()?;
        row.playable = d.bool()?;
        row.playing = d.bool()?;
    }
    let total = d.u16()?;
    let page = d.u16()?;
    let pages = d.u16()?;
    let can_prev = d.bool()?;
    let can_next = d.bool()?;
    let has_space = d.bool()?;
    let space_total = d.u64()?;
    let space_free = d.u64()?;
    let busy = d.bool()?;
    let loaded = d.bool()?;
    let error = read_opt(d, |d| decode_file_error(d.u8()?))?;
    let dialog = match d.u8()? {
        0 => FileDialog::None,
        code @ 1..=6 if usize::from(code - 1) < FILE_ROWS => FileDialog::Delete(code - 1),
        8 => FileDialog::NewFolder,
        code @ 9..=14 if usize::from(code - 9) < FILE_ROWS => FileDialog::Rename(code - 9),
        _ => return None,
    };
    let text = decode_text(d)?;
    let focused = d.bool()?;
    let invalid = d.bool()?;
    let playing = read_opt(d, |d| d.u8())?;
    let row_open = read_opt(d, |d| d.u8())?;
    let row_reveal = d.i16()?;
    let row_drag = d.bool()?;
    let row_settle = d.bool()?;
    let menu_row = read_opt(d, |d| d.u8())?;
    let menu_x = d.i16()?;
    let menu_y = d.i16()?;
    let marquee = d.bool()?;
    let marquee_offset = d.u16()?;
    Some(FilesSnapshot {
        path,
        rows,
        row_count,
        total,
        page,
        pages,
        can_prev,
        can_next,
        has_space,
        space_total,
        space_free,
        busy,
        loaded,
        error,
        dialog,
        text,
        focused,
        invalid,
        playing,
        row_open,
        row_reveal,
        row_drag,
        row_settle,
        menu_row,
        menu_x,
        menu_y,
        marquee,
        marquee_offset,
    })
}

fn encode_pages(e: &mut Enc, pages: &PageSnapshot) {
    encode_network_view(e, &pages.network);
    encode_scroll_frame(e, &pages.scroll);
    encode_text_snapshot(e, &pages.text);
    let widgets = &pages.widgets;
    e.bool(widgets.spinning);
    e.u8(widgets.selected);
    e.bool(widgets.switch);
    e.bool(widgets.check);
    e.u8(widgets.radio);
    e.u8(widgets.slider);
    e.bool(widgets.focus);
    e.u8(widgets.choice);
    e.bool(widgets.tile);
    e.u8(widgets.group);
    e.u8(widgets.split);
    e.u16(widgets.toggle);
    e.bool(widgets.fab);
    e.bool(widgets.marquee);
    e.u16(widgets.marquee_offset);
    e.u16(widgets.pressed);
    e.u8(widgets.spinner);
    encode_text(e, &widgets.text);
    let advanced = &pages.advanced;
    e.u8(advanced.nav);
    e.u8(advanced.tab);
    e.u8(advanced.segment);
    e.u8(advanced.step);
    e.bool(advanced.open);
    e.bool(advanced.action);
    e.u8(advanced.page);
    e.u8(advanced.pager);
    e.i16(advanced.drag);
    e.u8(advanced.carousel);
    e.i16(advanced.carousel_drag);
    e.bool(advanced.autoplay);
    e.u8(advanced.progress);
    e.bool(pages.feedback.banner);
    e.bool(pages.feedback.skeleton);
    e.bool(pages.feedback.overlay);
    let toast = &pages.toast;
    e.bool(toast.open);
    e.blob(toast.text);
    e.blob(toast.action);
    e.u16(toast.action_tag);
    encode_toast_tone(e, toast.tone);
    e.u16(toast.tag);
    let extended = &pages.extended;
    e.bool(extended.focus);
    e.u8(extended.chips);
    e.bool(extended.form_error);
    e.u16(extended.number);
    opt(e, extended.key, |e, key| e.u8(key));
    e.u8(extended.range_low);
    e.u8(extended.range_high);
    e.bool(extended.reveal);
    opt(e, extended.otp_focus, |e, focus| e.u8(focus));
    e.bool(extended.combo_open);
    opt(e, extended.combo, |e, combo| e.u8(combo));
    encode_text(e, &extended.text);
    let http = &pages.http_page;
    encode_text(e, &http.text);
    e.bool(http.focused);
    e.bool(http.open);
    e.bool(http.invalid);
    e.u8(http.spinner);
    e.bool(pages.server_page.revealed);
    let system = &pages.system_page;
    e.bool(system.focused);
    encode_text(e, &system.text);
    e.bool(system.seeded);
    e.bool(system.invalid);
    e.bool(system.confirm);
    e.bool(system.regen);
    e.bool(system.log_editing);
    opt(e, system.log_draft, encode_log_config);
    e.bool(system.log_confirm);
    e.bool(system.log_invalid);
    e.bool(system.log_focused);
    encode_text(e, &system.log_text);
    opt(e, system.log_field, |e, field| e.u8(field));
    e.bool(pages.env.show_missing);
    e.bool(pages.env.missing_open);
    opt(e, pages.env.menu, |e, menu| {
        e.u8(menu.address);
        e.u8(match menu.channel {
            None => 0,
            Some(channel) => 1 + channel,
        });
        e.i16(menu.anchor);
    });
    match pages.clock.draft {
        None => e.u8(0),
        Some(draft) => {
            e.u8(1);
            e.u16(draft.year);
            e.u8(draft.month);
            e.u8(draft.date);
            e.u8(draft.hour);
            e.u8(draft.minute);
            e.u8(draft.second);
        }
    }
    encode_picker(e, &pages.clock.dialog);
    e.bool(pages.clock.focused);
    encode_text(e, &pages.clock.text);
    e.bool(pages.clock.seeded);
    e.bool(pages.clock.invalid);
    opt(e, pages.clock.choice, |e, choice| e.u8(choice));
    e.bool(pages.clock.open);
    let chart = &pages.chart;
    opt(e, chart.column, |e, column| e.u8(column));
    e.u8(chart.gauge);
    opt(e, chart.line, |e, line| e.u8(line));
    opt(e, chart.area, |e, area| e.u8(area));
    let data = &pages.data;
    opt(e, data.table, |e, value| e.u8(value));
    opt(e, data.data, |e, value| e.u8(value));
    opt(e, data.tree, |e, value| e.u8(value));
    e.array_u8(&data.picks);
    e.i16(data.reveal);
    encode_empty_tone(e, data.empty);
    e.bool(data.dialog);
    e.u8(data.menu);
    e.u8(data.sheet);
    e.bool(data.menu_open);
    e.bool(data.sheet_open);
    e.i16(data.menu_anchor);
    e.bool(data.context_open);
    e.i16(data.context_anchor);
    e.u8(data.context_item);
    let planner = &pages.planner;
    encode_month_day(e, planner.date);
    encode_time(e, planner.time);
    e.u8(planner.rating);
    e.u8(planner.hue);
    e.u8(planner.sat);
    e.u8(planner.val);
    encode_wheel(e, planner.inline);
    encode_picker(e, &planner.dialog);
    let records = &pages.records;
    opt(e, records.tree, |e, value| e.u8(value));
    e.u8(records.open);
    opt(e, records.entry, |e, value| e.u8(value));
    opt(e, records.cell, |e, value| e.u16(value));
    e.array_u8(&records.order);
    opt(e, records.lifted, |e, value| e.u8(value));
    opt(e, records.target, |e, value| e.u8(value));
    e.u16(records.seed);
    encode_list_view(e, &pages.list.view);
    e.u16(pages.list.loaded);
    e.u64(pages.list.removed);
    encode_scroll_mode(e, pages.scroll_demo.mode);
    encode_files(e, &pages.files);
}
fn decode_pages(d: &mut Dec<'_, '_>) -> Option<PageSnapshot> {
    let network = decode_network_view(d)?;
    let scroll = decode_scroll_frame(d)?;
    let text = decode_text_snapshot(d)?;
    let widgets = WidgetsSnapshot {
        spinning: d.bool()?,
        selected: d.u8()?,
        switch: d.bool()?,
        check: d.bool()?,
        radio: d.u8()?,
        slider: d.u8()?,
        focus: d.bool()?,
        choice: d.u8()?,
        tile: d.bool()?,
        group: d.u8()?,
        split: d.u8()?,
        toggle: d.u16()?,
        fab: d.bool()?,
        marquee: d.bool()?,
        marquee_offset: d.u16()?,
        pressed: d.u16()?,
        spinner: d.u8()?,
        text: decode_text(d)?,
    };
    let advanced = AdvancedSnapshot {
        nav: d.u8()?,
        tab: d.u8()?,
        segment: d.u8()?,
        step: d.u8()?,
        open: d.bool()?,
        action: d.bool()?,
        page: d.u8()?,
        pager: d.u8()?,
        drag: d.i16()?,
        carousel: d.u8()?,
        carousel_drag: d.i16()?,
        autoplay: d.bool()?,
        progress: d.u8()?,
    };
    let feedback = FeedbackSnapshot {
        banner: d.bool()?,
        skeleton: d.bool()?,
        overlay: d.bool()?,
    };
    let toast = ToastSnapshot {
        open: d.bool()?,
        text: d.static_blob()?,
        action: d.static_blob()?,
        action_tag: d.u16()?,
        tone: decode_toast_tone(d)?,
        tag: d.u16()?,
    };
    let extended = ExtendedSnapshot {
        focus: d.bool()?,
        chips: d.u8()?,
        form_error: d.bool()?,
        number: d.u16()?,
        key: read_opt(d, |d| d.u8())?,
        range_low: d.u8()?,
        range_high: d.u8()?,
        reveal: d.bool()?,
        otp_focus: read_opt(d, |d| d.u8())?,
        combo_open: d.bool()?,
        combo: read_opt(d, |d| d.u8())?,
        text: decode_text(d)?,
    };
    let http_page = HttpSnapshot {
        text: decode_text(d)?,
        focused: d.bool()?,
        open: d.bool()?,
        invalid: d.bool()?,
        spinner: d.u8()?,
    };
    let server_page = ServerSnapshot {
        revealed: d.bool()?,
    };
    let focused = d.bool()?;
    let system_text = decode_text(d)?;
    let seeded = d.bool()?;
    let invalid = d.bool()?;
    let confirm = d.bool()?;
    let regen = d.bool()?;
    let log_editing = d.bool()?;
    let log_draft = read_opt(d, decode_log_config)?;
    let log_confirm = d.bool()?;
    let log_invalid = d.bool()?;
    let log_focused = d.bool()?;
    let log_text = decode_text(d)?;
    let log_field = read_opt(d, |d| d.u8())?;
    if log_field.is_some_and(|field| field > 3) {
        return None;
    }
    let system_page = SystemSnapshot {
        focused,
        text: system_text,
        seeded,
        invalid,
        confirm,
        regen,
        log_editing,
        log_draft,
        log_field,
        log_confirm,
        log_invalid,
        log_focused,
        log_text,
    };
    let env = EnvSnapshot {
        show_missing: d.bool()?,
        missing_open: d.bool()?,
        menu: read_opt(d, |d| {
            let address = d.u8()?;
            let channel = match d.u8()? {
                0 => None,
                code if code <= 4 => Some(code - 1),
                _ => return None,
            };
            let anchor = d.i16()?;
            let menu = EnvMenu {
                address,
                channel,
                anchor,
            };
            menu.valid().then_some(menu)
        })?,
    };
    let clock = ClockSnapshot {
        draft: match d.u8()? {
            0 => None,
            1 => Some(crate::shared::model::CivilTime {
                year: d.u16()?,
                month: d.u8()?,
                date: d.u8()?,
                hour: d.u8()?,
                minute: d.u8()?,
                second: d.u8()?,
            }),
            _ => return None,
        },
        dialog: decode_picker(d)?,
        focused: d.bool()?,
        text: decode_text(d)?,
        seeded: d.bool()?,
        invalid: d.bool()?,
        choice: {
            let choice = read_opt(d, |d| d.u8())?;
            if choice.is_some_and(|row| row > 4) {
                return None;
            }
            choice
        },
        open: d.bool()?,
    };
    let chart = ChartSnapshot {
        column: read_opt(d, |d| d.u8())?,
        gauge: d.u8()?,
        line: read_opt(d, |d| d.u8())?,
        area: read_opt(d, |d| d.u8())?,
    };
    let data = DataSnapshot {
        table: read_opt(d, |d| d.u8())?,
        data: read_opt(d, |d| d.u8())?,
        tree: read_opt(d, |d| d.u8())?,
        picks: d.array_u8()?,
        reveal: d.i16()?,
        empty: decode_empty_tone(d)?,
        dialog: d.bool()?,
        menu: d.u8()?,
        sheet: d.u8()?,
        menu_open: d.bool()?,
        sheet_open: d.bool()?,
        menu_anchor: d.i16()?,
        context_open: d.bool()?,
        context_anchor: d.i16()?,
        context_item: d.u8()?,
    };
    let planner = PlannerSnapshot {
        date: decode_month_day(d)?,
        time: decode_time(d)?,
        rating: d.u8()?,
        hue: d.u8()?,
        sat: d.u8()?,
        val: d.u8()?,
        inline: decode_wheel(d)?,
        dialog: decode_picker(d)?,
    };
    let records = RecordsSnapshot {
        tree: read_opt(d, |d| d.u8())?,
        open: d.u8()?,
        entry: read_opt(d, |d| d.u8())?,
        cell: read_opt(d, |d| d.u16())?,
        order: d.array_u8()?,
        lifted: read_opt(d, |d| d.u8())?,
        target: read_opt(d, |d| d.u8())?,
        seed: d.u16()?,
    };
    let list = ListSnapshot {
        view: decode_list_view(d)?,
        loaded: d.u16()?,
        removed: d.u64()?,
    };
    let scroll_demo = ScrollDemoSnapshot {
        mode: decode_scroll_mode(d)?,
    };
    let files = decode_files(d)?;
    Some(PageSnapshot {
        network,
        scroll,
        text,
        widgets,
        advanced,
        feedback,
        toast,
        extended,
        http_page,
        server_page,
        system_page,
        env,
        clock,
        chart,
        data,
        planner,
        records,
        list,
        scroll_demo,
        files,
    })
}

fn encode_clipboard(e: &mut Enc, clipboard: &Clipboard) {
    e.bytes(clipboard.as_bytes());
}
fn decode_clipboard(d: &mut Dec<'_, '_>) -> Option<Clipboard> {
    let mut clipboard = Clipboard::default();
    clipboard.set(d.bytes()?);
    Some(clipboard)
}

fn role_code(role: crate::shared::model::SurfaceRole) -> u8 {
    use crate::shared::model::SurfaceRole;
    match role {
        SurfaceRole::Absent => 0,
        SurfaceRole::Screen => 1,
        SurfaceRole::Lamp => 2,
    }
}

fn decode_role(code: u8) -> Option<crate::shared::model::SurfaceRole> {
    use crate::shared::model::SurfaceRole;
    match code {
        0 => Some(SurfaceRole::Absent),
        1 => Some(SurfaceRole::Screen),
        2 => Some(SurfaceRole::Lamp),
        _ => None,
    }
}

fn fps_source_code(source: FpsSource) -> u8 {
    match source {
        FpsSource::Panel => 0,
        FpsSource::Remote => 1,
    }
}

fn decode_fps_source(code: u8) -> Option<FpsSource> {
    match code {
        0 => Some(FpsSource::Panel),
        1 => Some(FpsSource::Remote),
        _ => None,
    }
}

fn encode_sensors(e: &mut Enc, sensors: &crate::shared::model::SensorSnapshot) {
    e.bool(sensors.supported);
    let entries = sensors.entries();
    e.u8(entries.len() as u8);
    for entry in entries {
        e.u8(entry.kind());
        e.u8(entry.address());
        e.u8(entry.state());
        for byte in entry.payload() {
            e.u8(byte);
        }
    }
}

fn decode_sensors(d: &mut Dec<'_, '_>) -> Option<crate::shared::model::SensorSnapshot> {
    let supported = d.bool()?;
    let len = usize::from(d.u8()?);
    if len > crate::shared::model::MAX_SENSOR_ENTRIES {
        return None;
    }
    let mut entries =
        [crate::shared::model::SensorEntry::empty(); crate::shared::model::MAX_SENSOR_ENTRIES];
    for entry in entries.iter_mut().take(len) {
        let kind = d.u8()?;
        let address = d.u8()?;
        let state = d.u8()?;
        let mut payload = [0u8; 8];
        for byte in &mut payload {
            *byte = d.u8()?;
        }
        *entry = crate::shared::model::SensorEntry::from_parts(kind, address, state, payload)?;
    }
    let mut snapshot = crate::shared::model::SensorSnapshot::default();
    snapshot.supported = supported;
    snapshot.set(&entries[..len]);
    Some(snapshot)
}

fn encode_frame_with(e: &mut Enc, s: &FrameSnapshot, overrides: &FrameOverrides) {
    let ground = overrides.ground.unwrap_or(s.ground);
    let (screen_width, screen_height) = overrides
        .screen_size
        .unwrap_or((s.screen_width, s.screen_height));
    let fps = overrides.fps.unwrap_or(s.fps);
    let fps_source = overrides.fps_source.unwrap_or(s.fps_source);
    let debug = overrides.debug.unwrap_or(s.debug);
    let camera = overrides.camera.unwrap_or(s.camera);
    e.str(s.device.chip);
    e.str(s.device.firmware);
    e.u32(s.device.heap_total as u32);
    encode_touch(e, &s.touch);
    encode_demand(e, &s.demand);
    for light in &s.lights {
        encode_light(e, *light);
    }
    opt(e, s.glass_breath, |e, breath| {
        encode_glass_breath(e, &breath)
    });
    e.u8(s.backlight.pct);
    encode_glow_scope(e, s.glow.scope);
    encode_glass_breath(e, &s.glow.breath);
    e.u8(s.page.code());
    opt(e, ground, |e, rgb| e.array_u8(&[rgb.0, rgb.1, rgb.2]));
    e.u16(screen_width);
    e.u16(screen_height);
    e.u8(fps);
    e.u8(fps_source_code(fps_source));
    e.bool(debug);
    let backed = s.backed;
    opt(e, backed.motion, |e, caps| e.u64(caps.bits()));
    e.bool(backed.audio);
    e.bool(backed.playback);
    e.bool(backed.camera);
    e.bool(backed.network);
    e.bool(backed.recording);
    e.bool(backed.files);
    for role in s.surface_roles {
        e.u8(role_code(role));
    }
    encode_lang(e, s.lang);
    encode_theme(e, s.theme);
    e.bool(s.steady);
    encode_link(e, &s.link);
    opt(e, s.mac, |e, mac| e.array_u8(&mac));
    opt(e, s.aps.as_ref(), encode_ap_list);
    encode_http(e, &s.http);
    let server = &s.server;
    opt(e, server.key, |e, key| e.array_u8(&key.to_stored()));
    e.bool(server.serving);
    e.u16(server.resume_secs);
    e.bool(server.web.http);
    e.bool(server.web.https);
    e.bool(server.web.redirect);
    e.bool(server.tls);
    e.u32(server.served);
    e.u64(server.rx_bytes);
    e.u64(server.tx_bytes);
    e.u32(server.ws_sessions);
    e.u64(server.ws_rx_bytes);
    e.u64(server.ws_tx_bytes);
    e.u64(server.ws_rx_messages);
    e.u64(server.ws_tx_messages);
    e.u32(server.heap_free);
    e.u32(server.heap_min);
    let log = s.log_config;
    e.bool(log.enabled);
    e.u16(log.flush_interval_secs);
    e.u32(log.segment_bytes);
    e.u32(log.total_bytes);
    e.u16(log.retention_days);
    opt(e, s.certificate.fingerprint, |e, fp| e.array_u8(&fp));
    encode_cert_names(e, &s.certificate.names);
    let diagnostics = &s.diagnostics;
    let chip = &diagnostics.chip;
    opt(e, chip.temperature_c10, |e, value| e.i16(value));
    e.u8(chip.reset_reason.code());
    e.u16(chip.crashed_boots);
    opt(e, chip.second_core_stack, |e, stack| {
        e.u32(stack.used);
        e.u32(stack.total);
    });
    opt(e, chip.chip_revision, |e, rev| {
        e.u8(rev.major);
        e.u8(rev.minor);
    });
    opt(e, diagnostics.cpu_load, |e, load| e.u8(load));
    encode_sensors(e, &s.sensors);
    e.array_u8(&s.pcf_config.to_bytes());
    e.i16(s.timezone.minutes());
    e.u8(match s.clock_write {
        ClockWrite::Idle => 0,
        ClockWrite::Saving => 1,
        ClockWrite::Confirmed => 2,
        ClockWrite::Failed => 3,
    });
    e.bytes(s.sntp_server.as_bytes());
    e.u8(match s.sntp_sync {
        crate::shared::model::SntpSync::Idle => 0,
        crate::shared::model::SntpSync::Syncing => 1,
        crate::shared::model::SntpSync::Succeeded => 2,
        crate::shared::model::SntpSync::Failed => 3,
    });
    e.u16(s.clock_mhz);
    e.u32(s.uptime_secs);
    e.u32(s.actions);
    e.u32(s.dropped_intents);
    encode_recording(e, &s.recording);
    encode_local_media(e, &s.local_media);
    encode_pages(e, &s.pages);
    encode_camera(e, &camera);
    opt(e, s.motion.as_ref(), |e, sample| {
        encode_motion_sample(e, sample)
    });
    encode_motion_counts(e, &s.motion_counts);
    e.u64(s.motion_caps.bits());
    encode_audio(e, &s.audio);
    encode_playback(e, &s.playback);
    encode_status(e, &s.status);
    encode_clipboard(e, &s.clipboard);
}

fn decode_frame_body(d: &mut Dec<'_, '_>) -> Option<FrameSnapshot> {
    let chip = d.str()?;
    let firmware = d.str()?;
    let heap_total = d.u32()? as usize;
    let touch = decode_touch(d)?;
    let demand = decode_demand(d)?;
    let mut lights = [LightSnapshot::default(); MAX_LIGHTS];
    for slot in &mut lights {
        *slot = decode_light(d)?;
    }
    let glass_breath = read_opt(d, decode_glass_breath)?;
    let backlight = Backlight { pct: d.u8()? };
    let glow_scope = decode_glow_scope(d)?;
    let glow_breath = decode_glass_breath(d)?;
    let page = PageId::from_code(d.u8()?)?;
    let ground = read_opt(d, |d| {
        d.array_u8::<3>()
            .map(|[r, g, b]| crate::color::Rgb(r, g, b))
    })?;
    let screen_width = d.u16()?;
    let screen_height = d.u16()?;
    let fps = d.u8()?;
    let fps_source = decode_fps_source(d.u8()?)?;
    let debug = d.bool()?;
    let motion = read_opt(d, |d| Some(MotionCapabilities::from_bits(d.u64()?)))?;
    let backed = Backed {
        motion,
        audio: d.bool()?,
        playback: d.bool()?,
        camera: d.bool()?,
        network: d.bool()?,
        recording: d.bool()?,
        files: d.bool()?,
    };
    let mut surface_roles = [crate::shared::model::SurfaceRole::Absent; MAX_LIGHTS];
    for slot in &mut surface_roles {
        *slot = decode_role(d.u8()?)?;
    }
    let lang = decode_lang(d)?;
    let theme = decode_theme(d)?;
    let steady = d.bool()?;
    let link = decode_link(d)?;
    let mac = read_opt(d, |d| d.array_u8::<6>())?;
    let aps = read_opt(d, decode_ap_list)?;
    let http = decode_http(d)?;
    let key = read_opt(d, |d| {
        let bytes = d.array_u8::<8>()?;
        crate::web::DeviceKey::from_stored(bytes)
    })?;
    let serving = d.bool()?;
    let resume_secs = d.u16()?;
    let web = crate::web::WebConfig {
        http: d.bool()?,
        https: d.bool()?,
        redirect: d.bool()?,
    };
    let tls = d.bool()?;
    let server = ServerState {
        key,
        serving,
        resume_secs,
        web,
        tls,
        served: d.u32()?,
        rx_bytes: d.u64()?,
        tx_bytes: d.u64()?,
        ws_sessions: d.u32()?,
        ws_rx_bytes: d.u64()?,
        ws_tx_bytes: d.u64()?,
        ws_rx_messages: d.u64()?,
        ws_tx_messages: d.u64()?,
        heap_free: d.u32()?,
        heap_min: d.u32()?,
    };
    let log_config = crate::shared::model::LogConfig {
        enabled: d.bool()?,
        flush_interval_secs: d.u16()?,
        segment_bytes: d.u32()?,
        total_bytes: d.u32()?,
        retention_days: d.u16()?,
    };
    let fingerprint = read_opt(d, |d| d.array_u8::<32>())?;
    let names = decode_cert_names(d)?;
    let temperature_c10 = read_opt(d, |d| d.i16())?;
    let reset_reason = crate::diagnostics::ResetReason::from_code(d.u8()?)?;
    let crashed_boots = d.u16()?;
    let second_core_stack = read_opt(d, |d| {
        Some(crate::diagnostics::StackPeak {
            used: d.u32()?,
            total: d.u32()?,
        })
    })?;
    let chip_revision = read_opt(d, |d| {
        Some(crate::diagnostics::ChipRevision {
            major: d.u8()?,
            minor: d.u8()?,
        })
    })?;
    let cpu_load = read_opt(d, |d| d.u8())?;
    let sensors = decode_sensors(d)?;
    let pcf_bytes = d.array_u8::<PCF_CONFIG_BYTES>()?;
    let pcf_config = PcfConfig::from_bytes(&pcf_bytes)?;
    let timezone = UtcOffset::from_minutes(d.i16()?)?;
    let clock_write = match d.u8()? {
        0 => ClockWrite::Idle,
        1 => ClockWrite::Saving,
        2 => ClockWrite::Confirmed,
        3 => ClockWrite::Failed,
        _ => return None,
    };
    let sntp_server = d
        .bytes()
        .and_then(crate::shared::model::SntpServer::from_octets)?;
    let sntp_sync = match d.u8()? {
        0 => crate::shared::model::SntpSync::Idle,
        1 => crate::shared::model::SntpSync::Syncing,
        2 => crate::shared::model::SntpSync::Succeeded,
        3 => crate::shared::model::SntpSync::Failed,
        _ => return None,
    };
    let clock_mhz = d.u16()?;
    let uptime_secs = d.u32()?;
    let actions = d.u32()?;
    let dropped_intents = d.u32()?;
    let recording = decode_recording(d)?;
    let local_media = decode_local_media(d)?;
    let pages = decode_pages(d)?;
    let camera = decode_camera(d)?;
    let motion_sample = read_opt(d, decode_motion_sample)?;
    let motion_counts = decode_motion_counts(d)?;
    let motion_caps = MotionCapabilities::from_bits(d.u64()?);
    let audio = decode_audio(d)?;
    let playback = decode_playback(d)?;
    let status = decode_status(d)?;
    let clipboard = decode_clipboard(d)?;
    Some(FrameSnapshot {
        device: DeviceFacts {
            chip,
            firmware,
            heap_total,
        },
        touch,
        demand,
        lights,
        glass_breath,
        backlight,
        glow: Glow {
            scope: glow_scope,
            breath: glow_breath,
        },
        page,
        ground,
        screen_width,
        screen_height,
        fps,
        fps_source,
        debug,
        backed,
        surface_roles,
        lang,
        theme,
        steady,
        link,
        mac,
        aps,
        http,
        server,
        log_config,
        certificate: CertificateState { fingerprint, names },
        diagnostics: DiagnosticsState {
            chip: crate::diagnostics::ChipDiagnostics {
                temperature_c10,
                reset_reason,
                crashed_boots,
                second_core_stack,
                chip_revision,
            },
            cpu_load,
        },
        sensors,
        pcf_config,
        timezone,
        clock_write,
        sntp_server,
        sntp_sync,
        clock_mhz,
        uptime_secs,
        actions,
        dropped_intents,
        recording,
        local_media,
        pages,
        camera,
        motion: motion_sample,
        motion_counts,
        motion_caps,
        audio,
        playback,
        status,
        clipboard,
    })
}

/// Applies paint-time overrides to a copied snapshot for callers that must hand a view a value.
pub fn apply_overrides(snapshot: &FrameSnapshot, overrides: &FrameOverrides) -> FrameSnapshot {
    let mut out = *snapshot;
    if let Some(ground) = overrides.ground {
        out.ground = ground;
    }
    if let Some((width, height)) = overrides.screen_size {
        out.screen_width = width;
        out.screen_height = height;
    }
    if let Some(fps) = overrides.fps {
        out.fps = fps;
    }
    if let Some(fps_source) = overrides.fps_source {
        out.fps_source = fps_source;
    }
    if let Some(debug) = overrides.debug {
        out.debug = debug;
    }
    if let Some(camera) = overrides.camera {
        out.camera = camera;
    }
    out
}

/// Encodes a complete frame snapshot as a self-contained baseline.
pub fn encode_frame(snapshot: &FrameSnapshot) -> Vec<u8> {
    encode_frame_overrides(snapshot, &FrameOverrides::default())
}

/// Encodes a baseline with the paint-time fields the caller measured.
pub fn encode_frame_overrides(snapshot: &FrameSnapshot, overrides: &FrameOverrides) -> Vec<u8> {
    let mut out = Vec::new();
    encode_frame_overrides_into(&mut out, snapshot, overrides);
    out
}

/// Re-encodes a baseline into `out`, keeping its allocation: scene updates replace the
/// snapshot repeatedly and the C6 scene heap cannot survive a fresh 4 KiB allocation each time.
pub fn encode_frame_overrides_into(
    out: &mut Vec<u8>,
    snapshot: &FrameSnapshot,
    overrides: &FrameOverrides,
) {
    // One buffer: a body copy would double the peak allocation on the C6 scene heap.
    let mut enc = Enc {
        out: core::mem::take(out),
    };
    enc.out.clear();
    enc.out.extend_from_slice(&FRAME_MAGIC);
    enc.u8(FRAME_VERSION);
    encode_frame_with(&mut enc, snapshot, overrides);
    *out = enc.finish();
}

/// Decodes a baseline produced by [`encode_frame`].
pub fn decode_frame(bytes: &[u8], arena: &mut SnapshotArena) -> Option<FrameSnapshot> {
    if bytes.len() < 5 || bytes[..4] != FRAME_MAGIC || bytes[4] != FRAME_VERSION {
        return None;
    }
    let mut decoder = Dec::new(&bytes[5..], arena);
    let snapshot = decode_frame_body(&mut decoder)?;
    (decoder.at == decoder.data.len()).then_some(snapshot)
}

/// Encodes `next` as a patch over `base`, coalescing adjacent changed 32-byte blocks.
pub fn encode_delta(base: &[u8], next: &[u8]) -> Vec<u8> {
    encode_delta_within(base, next, usize::MAX).expect("unbounded delta fits")
}

/// Encodes a delta only when its exact wire size fits `limit`, so a caller under heap pressure
/// can choose a full baseline without ever allocating the rejected delta.
pub fn encode_delta_within(base: &[u8], next: &[u8], limit: usize) -> Option<Vec<u8>> {
    const BLOCK: usize = 32;
    let (count, size) = delta_shape(base, next)?;
    if size > limit {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&DELTA_MAGIC);
    out.push(DELTA_VERSION);
    out.extend_from_slice(&(next.len() as u32).to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());
    let common = base.len().min(next.len());
    let mut at = 0usize;
    let mut active: Option<(usize, usize)> = None;
    while at < next.len() {
        let end = (at + BLOCK).min(next.len());
        let changed = end > common || base.get(at..end) != next.get(at..end);
        if changed {
            active = Some(match active {
                Some((start, _)) => (start, end),
                None => (at, end),
            });
        } else if let Some((start, patch_end)) = active.take() {
            write_delta_patch(&mut out, next, start, patch_end);
        }
        at = end;
    }
    if let Some((start, patch_end)) = active {
        write_delta_patch(&mut out, next, start, patch_end);
    }
    Some(out)
}

fn delta_shape(base: &[u8], next: &[u8]) -> Option<(usize, usize)> {
    const BLOCK: usize = 32;
    let common = base.len().min(next.len());
    let mut count = 0usize;
    let mut data = 0usize;
    let mut active_len = 0usize;
    let mut at = 0usize;
    while at < next.len() {
        let end = (at + BLOCK).min(next.len());
        let changed = end > common || base.get(at..end) != next.get(at..end);
        if changed {
            if active_len == 0 {
                count = count.checked_add(1)?;
            }
            active_len = active_len.checked_add(end - at)?;
            if active_len > u16::MAX as usize || count > u16::MAX as usize {
                return None;
            }
            data = data.checked_add(end - at)?;
        } else {
            active_len = 0;
        }
        at = end;
    }
    let size = 4usize
        .checked_add(1)?
        .checked_add(4)?
        .checked_add(2)?
        .checked_add(count.checked_mul(6)?)?
        .checked_add(data)?;
    Some((count, size))
}

fn write_delta_patch(out: &mut Vec<u8>, next: &[u8], start: usize, end: usize) {
    out.extend_from_slice(&(start as u32).to_le_bytes());
    out.extend_from_slice(&((end - start) as u16).to_le_bytes());
    out.extend_from_slice(&next[start..end]);
}

/// Applies a baseline or delta update to `base`, leaving it untouched on a malformed input.
pub fn apply_update(base: &mut Vec<u8>, update: &[u8]) -> bool {
    if update.len() >= 5 && update[..4] == FRAME_MAGIC {
        if update[4] != FRAME_VERSION || update.len() - 5 > MAX_DECODED_BYTES {
            return false;
        }
        *base = update.to_vec();
        return true;
    }
    if update.len() < 7 || update[..4] != DELTA_MAGIC || update[4] != DELTA_VERSION {
        return false;
    }
    let Some(next) = apply_delta(base, update) else {
        return false;
    };
    *base = next;
    true
}

fn apply_delta(base: &[u8], delta: &[u8]) -> Option<Vec<u8>> {
    let total = u32::from_le_bytes(delta[5..9].try_into().ok()?) as usize;
    if total > MAX_DECODED_BYTES {
        return None;
    }
    let count = usize::from(u16::from_le_bytes(delta[9..11].try_into().ok()?));
    let mut out = base.to_vec();
    out.resize(total, 0);
    let mut at = 11usize;
    for _ in 0..count {
        let start = u32::from_le_bytes(delta.get(at..at + 4)?.try_into().ok()?) as usize;
        at += 4;
        let len = usize::from(u16::from_le_bytes(delta.get(at..at + 2)?.try_into().ok()?));
        at += 2;
        let end = start.checked_add(len)?;
        if end > total {
            return None;
        }
        let bytes = delta.get(at..at + len)?;
        at += len;
        out[start..end].copy_from_slice(bytes);
    }
    (at == delta.len()).then_some(out)
}

/// Applies an update and decodes the result, without moving the caller's baseline.
pub fn decode_update(
    base: &[u8],
    update: &[u8],
    arena: &mut SnapshotArena,
) -> Option<(Vec<u8>, FrameSnapshot)> {
    let next = if update.len() >= 5 && update[..4] == FRAME_MAGIC {
        if update[4] != FRAME_VERSION || update.len() - 5 > MAX_DECODED_BYTES {
            return None;
        }
        update.to_vec()
    } else if update.len() >= 11 && update[..4] == DELTA_MAGIC && update[4] == DELTA_VERSION {
        apply_delta(base, update)?
    } else {
        return None;
    };
    let snapshot = decode_frame(&next, arena)?;
    Some((next, snapshot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::model::DeviceState;
    use crate::shared::snapshot::ToastSnapshot;
    use crate::shared::ui::widgets::time_picker::MAX_COLUMNS;

    #[test]
    fn default_frame_round_trips() {
        let snapshot = FrameSnapshot::default();
        let bytes = encode_frame(&snapshot);
        assert_eq!(&bytes[..4], &FRAME_MAGIC);
        let mut arena = SnapshotArena::default();
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn rich_frame_round_trips() {
        let mut snapshot = FrameSnapshot::default();
        snapshot.device = DeviceFacts {
            chip: "esp32s3",
            firmware: "1.2.3",
            heap_total: 4096,
        };
        snapshot.page = PageId::System;
        snapshot.lang = Lang::ZhHant;
        snapshot.theme = ThemeId::Light;
        snapshot.steady = true;
        snapshot.backlight = Backlight { pct: 42 };
        snapshot.glow = Glow {
            scope: GlowScope::Everywhere,
            breath: GlassBreath::ALERT,
        };
        snapshot.mac = Some([1, 2, 3, 4, 5, 6]);
        snapshot.clipboard.set(b"copied");
        snapshot.pages.toast = ToastSnapshot {
            open: true,
            text: b"notice",
            action: b"ok",
            action_tag: 7,
            tone: ToastTone::Warn,
            tag: 9,
        };
        snapshot.pages.system_page.text.octets[..2].copy_from_slice(b"hi");
        snapshot.pages.system_page.text.len = 2;
        snapshot.pages.system_page.text.cursor = 2;
        snapshot.pages.system_page.text.pending = Some(TextPending {
            face: 3,
            index: 1,
            shifted: true,
            at_ms: 99,
        });
        snapshot.pages.system_page.text.shift = TextShift::Locked;
        snapshot.pages.system_page.text.sel = Some(Selection::new(0, 2));
        snapshot.pages.system_page.text.grab = Some(Side::Right);
        snapshot.pages.extended.text.ime = true;
        snapshot.pages.extended.text.script = Script::Traditional;
        snapshot.pages.network.selected = Some(AccessPoint {
            ssid: Ssid::from_octets(b"bench"),
            bssid: [9; 6],
            channel: 6,
            rssi: -55,
            secured: true,
        });
        snapshot.pages.network.entry = Some(Entry {
            octets: [b'x'; PASSWORD_BYTES - 1],
            len: 3,
            shift: EntryShift::OneShot,
            layer: Layer::Digits,
            pending: Some(EntryPending {
                face: 2,
                index: 0,
                shifted: false,
                at_ms: 12,
            }),
            shift_at: Some(5),
        });
        snapshot.pages.network.confirm = Some(Confirm::Forget(AccessPoint::EMPTY));
        snapshot.pages.network.setup_wait = Some(SetupWait::Open(true));
        snapshot.pages.planner.dialog.open = PickerOpen::Time;
        snapshot.pages.planner.dialog.time.columns = MAX_COLUMNS;
        snapshot.pages.planner.dialog.date[0].count = 30;
        snapshot.pages.clock.draft = Some(crate::shared::model::CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 23,
            minute: 59,
            second: 58,
        });
        snapshot.pages.clock.dialog.open = PickerOpen::Time;
        snapshot.pages.clock.dialog.time.columns = MAX_COLUMNS;
        snapshot.pages.clock.dialog.date[0].count = 30;
        snapshot.pages.clock.focused = true;
        snapshot.pages.clock.seeded = true;
        snapshot.pages.clock.invalid = true;
        snapshot.pages.clock.choice = Some(4);
        snapshot.pages.clock.open = true;
        snapshot.pages.clock.text.octets[..9].copy_from_slice(b"time.test");
        snapshot.pages.clock.text.len = 9;
        snapshot.pages.clock.text.cursor = 9;
        snapshot.sntp_server = crate::shared::model::SntpServer::from_text("time.cloudflare.com")
            .expect("valid server");
        snapshot.sntp_sync = crate::shared::model::SntpSync::Failed;
        snapshot.pages.data.empty = EmptyTone::Warning;
        snapshot.status.input = Some(InputMark::Touch(TouchMark::Swipe(SwipeDirection::UpLeft)));
        snapshot.status.link = Some(LinkMark::Failed);
        snapshot.status.clock = Some(TimeOfDay {
            hour: 1,
            minute: 2,
            second: 3,
        });
        snapshot.status.attitude = Some([1, 2, 3]);
        snapshot.audio.health = Health::Down("mic bus");
        snapshot.audio.envelope.clipped = true;
        snapshot.local_media = LocalMediaState {
            kind: LocalMediaKind::Music,
            phase: LocalMediaPhase::Failed,
            path: FilePath::parse("music/song.flac").expect("fixture path"),
            error: LocalMediaError::Decode,
            generation: 7,
            paused: false,
        };
        snapshot.playback.sound = Sound::Sweep;
        snapshot.motion = Some(MotionSample {
            raw_accel: [1, 2, 3],
            raw_gyro: [4, 5, 6],
            accel_mg: [7, 8, 9],
            gyro_dps_x10: [10, 11, 12],
            tilt_deg_x10: [13, 14, 15],
            status: 2,
            tap_residual_mg: 20,
            gravity_deviation_mg: 21,
            shake_residual_mg: 22,
            valid: true,
        });
        snapshot.motion_caps = MotionCapabilities::TAP.union(MotionCapabilities::TILT);
        snapshot.backed.motion = Some(snapshot.motion_caps);
        snapshot.backed.audio = true;
        snapshot.surface_roles = [
            crate::shared::model::SurfaceRole::Lamp,
            crate::shared::model::SurfaceRole::Absent,
        ];
        snapshot.http.phase = HttpPhase::Running {
            batch: true,
            tally: crate::shared::model::Tally {
                answered: 2,
                total: 4,
            },
            want: HttpBits(3),
            rows: HttpBits(4),
            lanes: HttpBits(1),
            cancel: false,
        };
        snapshot.http.queued_gateway = Some([192, 168, 1, 1]);
        snapshot.http.candidates[0] = Url::parse("http://a.test/").unwrap();
        snapshot.server.web.https = false;
        snapshot.certificate.names.len = 1;
        snapshot.certificate.names.lengths[0] = 3;
        snapshot.certificate.names.entries[0][..3].copy_from_slice(b"dev");
        snapshot.actions = 11;
        snapshot.clock_mhz = 240;
        let mut state = DeviceState::default();
        state.clipboard.set(b"state");
        snapshot.status.recording_wave[3] = 99;
        snapshot.touch.points[0] = Some((10, 20));
        snapshot.recording.len = 1;
        snapshot.recording.items[0] = RecordingSummary {
            id: 2,
            ms: 3000,
            bytes: 44,
        };
        let bytes = encode_frame(&snapshot);
        let mut arena = SnapshotArena::default();
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn a_file_text_window_round_trips_its_bytes_and_page_metadata() {
        let mut snapshot = FrameSnapshot::default();
        let mut text = TextSnapshot {
            line_count: 2,
            missing: 3,
            ascii: true,
            file: true,
            page: 4,
            more: true,
            limited: true,
            window_len: 9,
            ..TextSnapshot::default()
        };
        text.window[..9].copy_from_slice(b"abc\ndef\n\xC3");
        text.lines[0] = TextLine {
            start: 0,
            end: 3,
            width: 18,
        };
        text.lines[1] = TextLine {
            start: 4,
            end: 9,
            width: 20,
        };
        snapshot.pages.text = text;
        let bytes = encode_frame(&snapshot);
        let mut arena = SnapshotArena::default();
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded, snapshot);
        assert_eq!(
            &decoded.pages.text.window[..9],
            b"abc\ndef\n\xC3",
            "the file window travels with its snapshot"
        );
    }

    #[test]
    fn files_browser_round_trips_every_field_and_dialog() {
        let mut snapshot = FrameSnapshot::default();
        snapshot.backed.files = true;
        snapshot.pages.files = FilesSnapshot {
            path: FilePath::parse("recordings").expect("valid fixture path"),
            row_count: 2,
            total: 14,
            page: 1,
            pages: 3,
            can_prev: true,
            can_next: true,
            has_space: true,
            space_total: 4 * 1024 * 1024,
            space_free: 1536,
            busy: true,
            loaded: true,
            error: Some(FileError::Busy),
            dialog: FileDialog::Delete(2),
            focused: true,
            invalid: true,
            playing: Some(3),
            row_open: Some(1),
            row_reveal: 112,
            row_drag: true,
            row_settle: true,
            menu_row: Some(0),
            menu_x: 42,
            menu_y: 63,
            marquee: true,
            marquee_offset: 17,
            ..FilesSnapshot::default()
        };
        snapshot.pages.files.rows[0] = FileRow {
            name: [b'x'; FILE_NAME_BYTES],
            name_len: 8,
            is_dir: true,
            size: 0,
            playable: false,
            playing: false,
        };
        snapshot.pages.files.rows[0].set_name(b"records");
        snapshot.pages.files.rows[1] = FileRow {
            name: [0; FILE_NAME_BYTES],
            name_len: 0,
            is_dir: false,
            size: 4096,
            playable: true,
            playing: true,
        };
        snapshot.pages.files.rows[1].set_name(b"recording-3.vlr");
        snapshot.pages.files.text.octets[..5].copy_from_slice(b"draft");
        snapshot.pages.files.text.len = 5;
        snapshot.pages.files.text.cursor = 5;
        for dialog in [
            FileDialog::None,
            FileDialog::NewFolder,
            FileDialog::Rename(2),
            FileDialog::Delete(0),
        ] {
            snapshot.pages.files.dialog = dialog;
            let bytes = encode_frame(&snapshot);
            let mut arena = SnapshotArena::default();
            let decoded = decode_frame(&bytes, &mut arena).expect("decodes files");
            assert_eq!(decoded.pages.files, snapshot.pages.files);
            assert_eq!(decoded, snapshot);
        }
    }

    #[test]
    fn ground_screen_camera_and_editable_pages_round_trip() {
        let mut snapshot = FrameSnapshot::default();
        snapshot.ground = Some(crate::color::Rgb(12, 34, 56));
        snapshot.screen_width = 480;
        snapshot.screen_height = 320;
        snapshot.camera = CameraSnapshot {
            counters: CameraCounters {
                frames: 9,
                repeated: 3,
                restarts: 1,
                finished: 11,
            },
            geometry: Some(WindowGeometry {
                out_width: 320,
                out_height: 240,
                win_width: 640,
                win_height: 480,
                row_start: 4,
                col_start: 6,
                subsample: 0x11,
                scalar: 2,
                sub_bins: [1, 2, 3, 4, 5, 6, 7, 8],
                crop_enabled: true,
            }),
            starting: true,
            fault: Some("sensor fault"),
        };
        snapshot.pages.widgets = WidgetsSnapshot {
            spinning: true,
            selected: 0b101,
            switch: true,
            check: true,
            radio: 2,
            slider: 77,
            focus: true,
            choice: 3,
            tile: true,
            group: 1,
            split: 2,
            toggle: 0x1234,
            fab: true,
            marquee: true,
            marquee_offset: 42,
            pressed: 9,
            spinner: 5,
            text: snapshot.pages.widgets.text,
        };
        snapshot.pages.widgets.text.octets[..2].copy_from_slice(b"ab");
        snapshot.pages.widgets.text.len = 2;
        snapshot.pages.advanced.nav = 1;
        snapshot.pages.advanced.tab = 2;
        snapshot.pages.advanced.segment = 1;
        snapshot.pages.advanced.step = 3;
        snapshot.pages.advanced.open = true;
        snapshot.pages.advanced.action = true;
        snapshot.pages.advanced.page = 2;
        snapshot.pages.advanced.pager = 1;
        snapshot.pages.advanced.drag = -14;
        snapshot.pages.advanced.carousel = 2;
        snapshot.pages.advanced.carousel_drag = 21;
        snapshot.pages.advanced.autoplay = true;
        snapshot.pages.advanced.progress = 66;
        snapshot.pages.feedback.banner = true;
        snapshot.pages.feedback.skeleton = true;
        snapshot.pages.feedback.overlay = true;
        snapshot.pages.extended.focus = true;
        snapshot.pages.extended.chips = 0b111;
        snapshot.pages.extended.form_error = true;
        snapshot.pages.extended.number = 1234;
        snapshot.pages.extended.key = Some(2);
        snapshot.pages.extended.range_low = 10;
        snapshot.pages.extended.range_high = 90;
        snapshot.pages.extended.reveal = true;
        snapshot.pages.extended.otp_focus = Some(3);
        snapshot.pages.extended.combo_open = true;
        snapshot.pages.extended.combo = Some(1);
        snapshot.pages.http_page.focused = true;
        snapshot.pages.http_page.open = true;
        snapshot.pages.http_page.invalid = true;
        snapshot.pages.http_page.spinner = 4;
        snapshot.pages.server_page.revealed = true;
        snapshot.pages.system_page.focused = true;
        snapshot.pages.system_page.seeded = true;
        snapshot.pages.system_page.invalid = true;
        snapshot.pages.system_page.confirm = true;
        snapshot.pages.system_page.regen = true;
        snapshot.pages.system_page.log_editing = true;
        snapshot.pages.system_page.log_draft = Some(LogConfig {
            enabled: false,
            flush_interval_secs: 60,
            segment_bytes: 256 * 1024,
            total_bytes: 1024 * 1024,
            retention_days: 7,
        });
        snapshot.pages.system_page.log_field = Some(2);
        snapshot.pages.system_page.log_confirm = true;
        snapshot.pages.system_page.log_invalid = true;
        snapshot.pages.system_page.log_focused = true;
        snapshot.pages.system_page.log_text.octets[..3].copy_from_slice(b"123");
        snapshot.pages.system_page.log_text.len = 3;
        snapshot.pages.chart.column = Some(2);
        snapshot.pages.chart.gauge = 55;
        snapshot.pages.chart.line = Some(3);
        snapshot.pages.chart.area = Some(1);
        snapshot.pages.data.table = Some(1);
        snapshot.pages.data.data = Some(2);
        snapshot.pages.data.tree = Some(0);
        snapshot.pages.data.picks = [3, 4];
        snapshot.pages.data.reveal = -22;
        snapshot.pages.data.empty = crate::shared::ui::widgets::EmptyTone::Warning;
        snapshot.pages.data.dialog = true;
        snapshot.pages.data.menu = 2;
        snapshot.pages.data.sheet = 1;
        snapshot.pages.data.menu_open = true;
        snapshot.pages.data.sheet_open = true;
        snapshot.pages.data.menu_anchor = 48;
        snapshot.pages.data.context_open = true;
        snapshot.pages.data.context_anchor = 32;
        snapshot.pages.data.context_item = 2;
        snapshot.pages.records.tree = Some(1);
        snapshot.pages.records.open = 0b101;
        snapshot.pages.records.entry = Some(2);
        snapshot.pages.records.cell = Some(300);
        snapshot.pages.records.order = [4, 3, 2, 1, 0];
        snapshot.pages.records.lifted = Some(1);
        snapshot.pages.records.target = Some(3);
        snapshot.pages.records.seed = 99;
        snapshot.pages.list.loaded = 17;
        snapshot.pages.list.removed = 0x0102_0304_0506_0708;
        snapshot.pages.scroll_demo.mode = ScrollBarMode::On;
        snapshot.server.tls = true;

        let bytes = encode_frame(&snapshot);
        let mut arena = SnapshotArena::default();
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn paint_overrides_round_trip_and_old_versions_are_rejected() {
        let snapshot = FrameSnapshot::default();
        let readout = crate::drivers::camera::CameraSnapshot {
            starting: false,
            ..crate::drivers::camera::CameraSnapshot::STARTING
        };
        let overrides = FrameOverrides {
            ground: Some(Some(crate::color::Rgb(1, 2, 3))),
            screen_size: Some((320, 240)),
            fps: Some(57),
            fps_source: Some(FpsSource::Remote),
            debug: Some(true),
            camera: Some(readout),
        };
        let bytes = encode_frame_overrides(&snapshot, &overrides);
        let mut arena = SnapshotArena::default();
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded.ground, Some(crate::color::Rgb(1, 2, 3)));
        assert_eq!((decoded.screen_width, decoded.screen_height), (320, 240));
        assert_eq!(decoded.fps, 57);
        assert_eq!(decoded.fps_source, FpsSource::Remote);
        assert!(decoded.debug);
        assert_eq!(decoded.camera, readout);

        let mut old_frame = bytes.clone();
        old_frame[4] = FRAME_VERSION - 1;
        assert!(decode_frame(&old_frame, &mut arena).is_none());
        assert!(!apply_update(&mut Vec::new(), &old_frame));
        let mut old_delta = encode_delta(&bytes, &bytes);
        old_delta[4] = DELTA_VERSION - 1;
        assert!(!apply_update(&mut bytes.clone(), &old_delta));

        let mut remote = FrameSnapshot::default();
        remote.fps = 24;
        remote.fps_source = FpsSource::Remote;
        let bytes = encode_frame(&remote);
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded.fps, 24);
        assert_eq!(decoded.fps_source, FpsSource::Remote);
    }

    #[test]
    fn heap_total_is_not_capped_as_a_length() {
        let mut snapshot = FrameSnapshot::default();
        snapshot.device.heap_total = 6 * 1024 * 1024;
        let bytes = encode_frame(&snapshot);
        let mut arena = SnapshotArena::default();
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded.device.heap_total, snapshot.device.heap_total);
    }

    #[test]
    fn delta_matches_full_baseline() {
        let mut base = FrameSnapshot::default();
        base.pages.widgets.slider = 10;
        let first = encode_frame(&base);
        let mut next = base;
        next.pages.widgets.slider = 200;
        next.status.clock = Some(TimeOfDay {
            hour: 12,
            minute: 34,
            second: 56,
        });
        next.pages.toast.open = true;
        next.pages.toast.text = b"hello";
        let second = encode_frame(&next);
        assert!(second.len() > 0);
        let delta = encode_delta(&first, &second);
        let mut stored = first.clone();
        assert!(apply_update(&mut stored, &delta));
        assert_eq!(stored, second);
        let mut arena = SnapshotArena::default();
        let decoded = decode_update(&first, &delta, &mut arena)
            .expect("decodes")
            .1;
        assert_eq!(decoded, next);
    }

    #[test]
    fn malformed_input_is_rejected() {
        let bytes = encode_frame(&FrameSnapshot::default());
        let mut arena = SnapshotArena::default();
        assert!(decode_frame(&bytes[..bytes.len() - 1], &mut arena).is_none());
        let mut bad = bytes.clone();
        bad[4] = FRAME_VERSION + 1;
        assert!(decode_frame(&bad, &mut arena).is_none());
        let mut base = bytes.clone();
        assert!(!apply_update(&mut base, b"VSD1\x01"));
        assert_eq!(base, bytes);
        assert!(!apply_update(
            &mut base,
            b"VSD1\x01\x00\x00\x00\x00\x00\x00\x00\x00"
        ));
    }
    #[test]
    fn sensor_inventory_round_trips_in_full_frames_and_deltas() {
        use crate::shared::model::{
            CivilTime, SENSOR_ABSENT, SENSOR_INVALID, SENSOR_READY, SensorEntry,
        };
        let mut base = FrameSnapshot::default();
        base.sensors.supported = true;
        base.sensors.set(&[
            SensorEntry::bmp180(0x77, SENSOR_READY, -105, 99_100),
            SensorEntry::bmp180(0x76, SENSOR_READY, 215, 101_325),
            SensorEntry::dht12(0x5C, SENSOR_READY, 234, 456),
            SensorEntry::ds3231(
                0x68,
                SENSOR_READY,
                CivilTime {
                    year: 2026,
                    month: 12,
                    date: 30,
                    hour: 11,
                    minute: 30,
                    second: 59,
                },
            ),
            SensorEntry::pcf8591(0x48, SENSOR_READY, [127; 4]),
            SensorEntry::pcf8591(0x49, SENSOR_ABSENT, [0; 4]),
        ]);
        let bytes = encode_frame(&base);
        let mut arena = SnapshotArena::default();
        let decoded = decode_frame(&bytes, &mut arena).expect("decodes");
        assert_eq!(decoded, base);
        assert_eq!(decoded.sensors.entries()[0].temperature_c_x10(), Some(-105));
        assert_eq!(decoded.sensors.clock().map(|t| t.second), Some(59));

        let mut next = base;
        next.sensors.set(&[SensorEntry::ds3231(
            0x68,
            SENSOR_INVALID,
            CivilTime::default(),
        )]);
        let second = encode_frame(&next);
        let delta = encode_delta(&bytes, &second);
        let (_, updated) = decode_update(&bytes, &delta, &mut arena).expect("delta decodes");
        assert_eq!(updated, next);
        assert!(updated.sensors.clock_invalid());
        assert_eq!(updated.sensors.clock(), None);
    }
}
