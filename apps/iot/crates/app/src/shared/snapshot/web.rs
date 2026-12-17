//! What the browser reads: one compact copy of the device state, published when it changes.

use iot_core::drivers::audio::AudioPhase;
use iot_core::drivers::network::{LinkPhase, NetworkError, SetupHost};
use iot_core::drivers::playback::PlaybackPhase;
use iot_core::web::json::{push_bool, push_bssid, push_count, push_field, push_number, push_text};
use iot_core::web::wire::{Bounded, Sink, push_usize};

use crate::shared::model::{DeviceState, GlowScope, LightState, MAX_LIGHTS, SurfaceRole};
use crate::shared::route::PageId;

/// The largest state document this build can write. A worst-case test pins the real one under it.
pub const STATE_BYTES: usize = 1_280;

/// One bit per top-level group, so a page can subscribe to the parts it draws.
pub const FIELD_PAGE: u16 = 1 << 0;
pub const FIELD_LINK: u16 = 1 << 1;
pub const FIELD_ROLES: u16 = 1 << 2;
pub const FIELD_BACKED: u16 = 1 << 3;
pub const FIELD_LIGHTS: u16 = 1 << 4;
pub const FIELD_BACKLIGHT: u16 = 1 << 5;
pub const FIELD_GLOW: u16 = 1 << 6;
pub const FIELD_AUDIO: u16 = 1 << 7;
pub const FIELD_PLAYBACK: u16 = 1 << 8;
pub const FIELD_MUTED: u16 = 1 << 9;
pub const FIELD_DROPPED: u16 = 1 << 10;
pub const FIELD_HEALTH: u16 = 1 << 11;
pub const FIELD_INPUT: u16 = 1 << 12;
pub const FIELD_MOTION: u16 = 1 << 13;
pub const FIELD_LEVEL: u16 = 1 << 14;
pub const FIELD_VOLUME: u16 = 1 << 15;
pub const FIELD_ALL: u16 = u16::MAX;

/// A group's name as the page names it; `None` for a name this build has no group for.
pub fn field_mask(name: &str) -> Option<u16> {
    Some(match name {
        "page" => FIELD_PAGE,
        "link" => FIELD_LINK,
        "roles" => FIELD_ROLES,
        "backed" => FIELD_BACKED,
        "lights" => FIELD_LIGHTS,
        "backlight" => FIELD_BACKLIGHT,
        "glow" => FIELD_GLOW,
        "audio" => FIELD_AUDIO,
        "playback" => FIELD_PLAYBACK,
        "muted" => FIELD_MUTED,
        "dropped" => FIELD_DROPPED,
        "health" => FIELD_HEALTH,
        "input" => FIELD_INPUT,
        "motion" => FIELD_MOTION,
        "level" => FIELD_LEVEL,
        "volume" => FIELD_VOLUME,
        _ => return None,
    })
}

/// The mask a `sub` message asks for; `None` keeps every group.
pub fn fields_mask(fields: Option<&str>) -> u16 {
    match fields {
        None => FIELD_ALL,
        Some(text) => text
            .split([',', ' '])
            .filter(|name| !name.is_empty())
            .fold(0, |mask, name| mask | field_mask(name).unwrap_or(0)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebLight {
    /// `0` off, `1` breathing, `2` solid.
    pub mode: u8,
    pub brightness: u8,
    pub hue: u8,
    /// The breathing effect's code; `0` outside breathing.
    pub effect: u8,
    /// The breathing period in milliseconds; `0` outside breathing.
    pub period: u16,
}

/// The glass glow as the page's sliders read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebGlow {
    /// `0` off, `1` this page, `2` every page.
    pub scope: u8,
    pub pattern: u8,
    pub period: u16,
    pub hue: u8,
    pub peak: u8,
}

/// The glass's last contact, as the input card reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebInput {
    pub down: bool,
    pub x: u16,
    pub y: u16,
}

/// The counters the system page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebHealth {
    pub heap_free: u32,
    /// The lowest sampled free heap since boot; sampled per report, not an allocator watermark.
    pub heap_min: u32,
    pub clock: u16,
    pub uptime: u32,
    pub served: u32,
}

/// The device as the page reads it. Every field is a small copy, so the coordinator publishes
/// a value and the worker compares it without holding a borrow of the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebState {
    pub page: u8,
    pub phase: u8,
    pub error: u8,
    pub ssid: [u8; 32],
    pub ssid_len: u8,
    pub address: Option<[u8; 4]>,
    pub mac: Option<[u8; 6]>,
    pub saved: bool,
    pub setup: bool,
    /// Whether the serve loop answers at all.
    pub serving: bool,
    pub channel: Option<u8>,
    pub rssi: Option<i8>,
    pub secured: Option<bool>,
    /// `0` absent, `1` screen, `2` lamp, one per surface slot.
    pub roles: [u8; MAX_LIGHTS],
    /// Motion `1`, microphone `2`, speaker `4`, camera `8`, network `16`.
    pub backed: u8,
    pub lights: [WebLight; MAX_LIGHTS],
    pub backlight: u8,
    pub glow: WebGlow,
    pub audio: u8,
    pub playback: u8,
    /// Last speaker level accepted from the page, `0..=100`.
    pub volume: u8,
    pub muted: bool,
    pub dropped: u32,
    pub health: WebHealth,
    pub input: WebInput,
    /// Accelerometer mG then gyroscope tenths of a degree, per axis.
    pub motion: [i32; 6],
    pub motion_valid: bool,
    /// A-weighted microphone RMS in LSB; `0` while no capture runs.
    pub level: u16,
}

impl WebState {
    pub fn snapshot(state: &DeviceState) -> Self {
        let link = state.network.link;
        let (ssid, ssid_len) = match link.ap {
            Some(ap) => {
                let bytes = ap.ssid.as_bytes();
                let len = bytes.len().min(32);
                let mut ssid = [0u8; 32];
                ssid[..len].copy_from_slice(&bytes[..len]);
                (ssid, len as u8)
            }
            None => ([0u8; 32], 0),
        };
        let (channel, rssi, secured) = match link.ap {
            Some(ap) => (Some(ap.channel), Some(ap.rssi), Some(ap.secured)),
            None => (None, None, None),
        };
        Self {
            page: state.page().code(),
            phase: phase_code(link.phase),
            error: match link.phase {
                LinkPhase::Failed(kind) => error_code(kind),
                _ => 0,
            },
            ssid,
            ssid_len,
            address: link.address.map(|address| address.octets()),
            mac: state.network.mac,
            saved: link.saved,
            setup: link.mode.host() == Some(SetupHost::AccessPoint),
            serving: state.server.serving,
            channel,
            rssi,
            secured,
            roles: state.surface_roles.map(role_code),
            backed: backed_code(state),
            lights: state.lights.map(light),
            backlight: state.backlight.pct(),
            glow: WebGlow {
                scope: match state.glow.scope {
                    GlowScope::Off => 0,
                    GlowScope::Page => 1,
                    GlowScope::Everywhere => 2,
                },
                pattern: state.glow.breath.pattern.code(),
                period: state.glow.breath.period_ms,
                hue: state.glow.breath.hue,
                peak: state.glow.breath.max_value,
            },
            audio: match state.audio.phase {
                AudioPhase::Idle => 0,
                AudioPhase::Recording => 1,
                AudioPhase::Stopped => 2,
            },
            playback: match state.playback.phase {
                PlaybackPhase::Idle => 0,
                PlaybackPhase::Playing => 1,
            },
            volume: 0,
            muted: state.playback.muted,
            dropped: state.dropped_intents,
            health: WebHealth {
                heap_free: state.server.heap_free,
                heap_min: state.server.heap_min,
                clock: state.clock_mhz,
                uptime: 0,
                served: state.server.served,
            },
            input: match state.touch.last {
                Some(event) if event.len > 0 => WebInput {
                    down: true,
                    x: event.points[0].x,
                    y: event.points[0].y,
                },
                _ => WebInput::default(),
            },
            motion: state.motion.sample.map_or([0; 6], |sample| {
                [
                    sample.accel_mg[0],
                    sample.accel_mg[1],
                    sample.accel_mg[2],
                    sample.gyro_dps_x10[0],
                    sample.gyro_dps_x10[1],
                    sample.gyro_dps_x10[2],
                ]
            }),
            motion_valid: state.motion.sample.is_some_and(|sample| sample.valid),
            level: state.audio.view.live.dba_lsb,
        }
    }

    /// The state document, written into `out`; `None` when it does not fit.
    pub fn json(&self, out: &mut [u8]) -> Option<usize> {
        self.json_fields(out, FIELD_ALL)
    }

    /// Only the groups in `mask`; an empty mask writes `{}`.
    pub fn json_fields(&self, out: &mut [u8], mask: u16) -> Option<usize> {
        let mut sink = Bounded::new(out);
        let mut comma = false;
        let ok =
            sink.write(b"{") && self.write_fields(&mut sink, &mut comma, mask) && sink.write(b"}");
        ok.then(|| sink.written())
    }

    /// The groups in `mask` whose value differs from `prev`; nothing changed writes `{}`.
    pub fn diff_fields(&self, prev: &Self, out: &mut [u8], mask: u16) -> Option<usize> {
        let mut sink = Bounded::new(out);
        let mut comma = false;
        let ok = sink.write(b"{")
            && self.write_diff(&mut sink, &mut comma, prev, mask)
            && sink.write(b"}");
        ok.then(|| sink.written())
    }

    fn write_fields(&self, out: &mut impl Sink, comma: &mut bool, mask: u16) -> bool {
        (mask & FIELD_PAGE == 0 || self.write_page(out, comma))
            && (mask & FIELD_LINK == 0 || self.write_link(out, comma))
            && (mask & FIELD_ROLES == 0 || self.write_roles(out, comma))
            && (mask & FIELD_BACKED == 0
                || push_number(out, comma, "backed", i64::from(self.backed)))
            && (mask & FIELD_LIGHTS == 0 || self.write_lights(out, comma))
            && (mask & FIELD_BACKLIGHT == 0
                || push_number(out, comma, "backlight", i64::from(self.backlight)))
            && (mask & FIELD_GLOW == 0 || self.write_glow(out, comma))
            && (mask & FIELD_AUDIO == 0 || push_number(out, comma, "audio", i64::from(self.audio)))
            && (mask & FIELD_PLAYBACK == 0
                || push_number(out, comma, "playback", i64::from(self.playback)))
            && (mask & FIELD_VOLUME == 0
                || push_number(out, comma, "volume", i64::from(self.volume)))
            && (mask & FIELD_MUTED == 0 || push_bool(out, comma, "muted", self.muted))
            && (mask & FIELD_DROPPED == 0
                || push_count(out, comma, "dropped", self.dropped as usize))
            && (mask & FIELD_HEALTH == 0 || self.write_health(out, comma))
            && (mask & FIELD_INPUT == 0 || self.write_input(out, comma))
            && (mask & FIELD_MOTION == 0 || self.write_motion(out, comma))
            && (mask & FIELD_LEVEL == 0 || push_number(out, comma, "level", i64::from(self.level)))
    }

    fn write_diff(&self, out: &mut impl Sink, comma: &mut bool, prev: &Self, mask: u16) -> bool {
        if mask & FIELD_PAGE != 0 && self.page != prev.page && !self.write_page(out, comma) {
            return false;
        }
        if mask & FIELD_LINK != 0 && self.link_differs(prev) && !self.write_link(out, comma) {
            return false;
        }
        if mask & FIELD_ROLES != 0 && self.roles != prev.roles && !self.write_roles(out, comma) {
            return false;
        }
        if mask & FIELD_BACKED != 0
            && self.backed != prev.backed
            && !push_number(out, comma, "backed", i64::from(self.backed))
        {
            return false;
        }
        if mask & FIELD_LIGHTS != 0 && self.lights != prev.lights && !self.write_lights(out, comma)
        {
            return false;
        }
        if mask & FIELD_BACKLIGHT != 0
            && self.backlight != prev.backlight
            && !push_number(out, comma, "backlight", i64::from(self.backlight))
        {
            return false;
        }
        if mask & FIELD_GLOW != 0 && self.glow != prev.glow && !self.write_glow(out, comma) {
            return false;
        }
        if mask & FIELD_AUDIO != 0
            && self.audio != prev.audio
            && !push_number(out, comma, "audio", i64::from(self.audio))
        {
            return false;
        }
        if mask & FIELD_PLAYBACK != 0
            && self.playback != prev.playback
            && !push_number(out, comma, "playback", i64::from(self.playback))
        {
            return false;
        }
        if mask & FIELD_VOLUME != 0
            && self.volume != prev.volume
            && !push_number(out, comma, "volume", i64::from(self.volume))
        {
            return false;
        }
        if mask & FIELD_MUTED != 0
            && self.muted != prev.muted
            && !push_bool(out, comma, "muted", self.muted)
        {
            return false;
        }
        if mask & FIELD_DROPPED != 0
            && self.dropped != prev.dropped
            && !push_count(out, comma, "dropped", self.dropped as usize)
        {
            return false;
        }
        if mask & FIELD_HEALTH != 0 && self.health != prev.health && !self.write_health(out, comma)
        {
            return false;
        }
        if mask & FIELD_INPUT != 0 && self.input != prev.input && !self.write_input(out, comma) {
            return false;
        }
        if mask & FIELD_MOTION != 0
            && (self.motion != prev.motion || self.motion_valid != prev.motion_valid)
            && !self.write_motion(out, comma)
        {
            return false;
        }
        if mask & FIELD_LEVEL != 0
            && self.level != prev.level
            && !push_number(out, comma, "level", i64::from(self.level))
        {
            return false;
        }
        true
    }

    fn link_differs(&self, prev: &Self) -> bool {
        self.phase != prev.phase
            || self.error != prev.error
            || self.ssid != prev.ssid
            || self.ssid_len != prev.ssid_len
            || self.address != prev.address
            || self.mac != prev.mac
            || self.saved != prev.saved
            || self.setup != prev.setup
            || self.channel != prev.channel
            || self.rssi != prev.rssi
            || self.secured != prev.secured
    }

    fn write_page(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        let page = PageId::from_code(self.page).map_or("", |page| page.path());
        push_field(out, comma, "page")
            && out.write(b"{\"code\":")
            && push_usize(out, usize::from(self.page))
            && out.write(b",\"name\":")
            && write_string(out, page.as_bytes())
            && out.write(b"}")
    }

    fn write_link(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "link")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_number(out, &mut inner, "phase", i64::from(self.phase))
                    && push_number(out, &mut inner, "error", i64::from(self.error))
                    && push_text(
                        out,
                        &mut inner,
                        "ssid",
                        &self.ssid[..usize::from(self.ssid_len)],
                    )
                    && match self.address {
                        Some(address) => {
                            push_field(out, &mut inner, "address") && write_ipv4(out, address)
                        }
                        None => push_field(out, &mut inner, "address") && out.write(b"null"),
                    }
                    && match self.mac {
                        Some(mac) => {
                            push_field(out, &mut inner, "mac")
                                && out.write(b"\"")
                                && push_bssid(out, mac)
                                && out.write(b"\"")
                        }
                        None => push_field(out, &mut inner, "mac") && out.write(b"null"),
                    }
                    && push_bool(out, &mut inner, "saved", self.saved)
                    && push_bool(out, &mut inner, "setup", self.setup)
                    && match self.channel {
                        Some(channel) => {
                            push_number(out, &mut inner, "channel", i64::from(channel))
                        }
                        None => push_field(out, &mut inner, "channel") && out.write(b"null"),
                    }
                    && match self.rssi {
                        Some(rssi) => push_number(out, &mut inner, "rssi", i64::from(rssi)),
                        None => push_field(out, &mut inner, "rssi") && out.write(b"null"),
                    }
                    && match self.secured {
                        Some(secured) => push_bool(out, &mut inner, "secured", secured),
                        None => push_field(out, &mut inner, "secured") && out.write(b"null"),
                    }
            }
            && out.write(b"}")
    }

    fn write_roles(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "roles")
            && out.write(b"[")
            && {
                let mut inner = false;
                self.roles.iter().all(|role| {
                    out.write(if inner { &b","[..] } else { &b""[..] })
                        && {
                            inner = true;
                            true
                        }
                        && push_usize(out, usize::from(*role))
                })
            }
            && out.write(b"]")
    }

    fn write_lights(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "lights")
            && out.write(b"[")
            && {
                let mut inner = false;
                self.lights.iter().all(|light| {
                    let mut field = false;
                    out.write(if inner { &b","[..] } else { &b""[..] })
                        && {
                            inner = true;
                            true
                        }
                        && out.write(b"{")
                        && push_number(out, &mut field, "mode", i64::from(light.mode))
                        && push_number(out, &mut field, "brightness", i64::from(light.brightness))
                        && push_number(out, &mut field, "hue", i64::from(light.hue))
                        && push_number(out, &mut field, "effect", i64::from(light.effect))
                        && push_number(out, &mut field, "period", i64::from(light.period))
                        && out.write(b"}")
                })
            }
            && out.write(b"]")
    }

    fn write_glow(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "glow")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_number(out, &mut inner, "scope", i64::from(self.glow.scope))
                    && push_number(out, &mut inner, "pattern", i64::from(self.glow.pattern))
                    && push_number(out, &mut inner, "period", i64::from(self.glow.period))
                    && push_number(out, &mut inner, "hue", i64::from(self.glow.hue))
                    && push_number(out, &mut inner, "peak", i64::from(self.glow.peak))
            }
            && out.write(b"}")
    }

    fn write_input(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "input")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_bool(out, &mut inner, "down", self.input.down)
                    && push_count(out, &mut inner, "x", usize::from(self.input.x))
                    && push_count(out, &mut inner, "y", usize::from(self.input.y))
            }
            && out.write(b"}")
    }

    fn write_motion(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "motion")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_field(out, &mut inner, "accel")
                    && write_numbers(out, &self.motion[..3])
                    && push_field(out, &mut inner, "gyro")
                    && write_numbers(out, &self.motion[3..])
                    && push_bool(out, &mut inner, "valid", self.motion_valid)
            }
            && out.write(b"}")
    }

    fn write_health(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "health")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_count(out, &mut inner, "heapFree", self.health.heap_free as usize)
                    && push_count(out, &mut inner, "heapMin", self.health.heap_min as usize)
                    && push_number(out, &mut inner, "clock", i64::from(self.health.clock))
                    && push_count(out, &mut inner, "uptime", self.health.uptime as usize)
                    && push_count(out, &mut inner, "served", self.health.served as usize)
            }
            && out.write(b"}")
    }
}

fn light(state: LightState) -> WebLight {
    match state {
        LightState::Off => WebLight::default(),
        LightState::Solid { color, brightness } => WebLight {
            mode: 2,
            brightness,
            hue: iot_core::light::rgb_hue(color),
            ..WebLight::default()
        },
        LightState::Breath(breath) => WebLight {
            mode: 1,
            brightness: breath.max_brightness,
            hue: breath.hue,
            effect: breath.effect.code(),
            period: breath.period_ms.min(u32::from(u16::MAX)) as u16,
        },
    }
}

const fn role_code(role: SurfaceRole) -> u8 {
    match role {
        SurfaceRole::Absent => 0,
        SurfaceRole::Screen => 1,
        SurfaceRole::Lamp => 2,
    }
}

fn backed_code(state: &DeviceState) -> u8 {
    let backed = state.backed;
    u8::from(backed.motion.is_some())
        | (u8::from(backed.audio) << 1)
        | (u8::from(backed.playback) << 2)
        | (u8::from(backed.camera) << 3)
        | (u8::from(backed.network) << 4)
}

fn phase_code(phase: LinkPhase) -> u8 {
    match phase {
        LinkPhase::Off => 0,
        LinkPhase::Scanning => 1,
        LinkPhase::Connecting => 2,
        LinkPhase::Connected => 3,
        LinkPhase::Failed(_) => 4,
    }
}

fn error_code(error: NetworkError) -> u8 {
    match error {
        NetworkError::Busy => 1,
        NetworkError::InvalidArguments => 2,
        NetworkError::NoMemory => 3,
        NetworkError::NotFound => 4,
        NetworkError::Credentials => 5,
        NetworkError::Driver => 6,
    }
}

fn write_numbers(out: &mut impl Sink, values: &[i32]) -> bool {
    out.write(b"[")
        && values.iter().enumerate().all(|(index, value)| {
            (index == 0 || out.write(b",")) && iot_core::web::wire::push_i64(out, i64::from(*value))
        })
        && out.write(b"]")
}

fn write_string(out: &mut impl Sink, bytes: &[u8]) -> bool {
    iot_core::web::json::push_string(out, bytes)
}

fn write_ipv4(out: &mut impl Sink, octets: [u8; 4]) -> bool {
    out.write(b"\"")
        && octets.iter().enumerate().all(|(index, octet)| {
            (index == 0 || out.write(b".")) && push_usize(out, usize::from(*octet))
        })
        && out.write(b"\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_state_fits_the_document_buffer() {
        let mut out = [0u8; STATE_BYTES];
        let len = WebState::default().json(&mut out).expect("default fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert!(text.starts_with('{') && text.ends_with('}'), "{text}");
        assert!(text.contains("\"page\":{\"code\":"), "{text}");
        assert!(text.contains("\"mac\":null"), "{text}");
        assert!(text.contains("\"address\":null"), "{text}");
        assert!(text.contains("\"glow\":{"), "{text}");
        assert!(text.contains("\"health\":{"), "{text}");
        assert!(text.contains("\"input\":{"), "{text}");
        assert!(text.contains("\"motion\":{"), "{text}");
        assert!(text.contains("\"level\":0"), "{text}");
        assert!(text.contains("\"volume\":0"), "{text}");
        assert_eq!(text.matches("\"mode\":").count(), MAX_LIGHTS, "{text}");
    }

    #[test]
    fn the_worst_case_state_still_fits_the_buffer() {
        let mut state = WebState {
            page: u8::MAX,
            phase: 4,
            error: 6,
            ssid: [0u8; 32],
            ssid_len: 32,
            address: Some([255; 4]),
            mac: Some([255; 6]),
            saved: true,
            setup: true,
            serving: true,
            channel: Some(255),
            rssi: Some(-128),
            secured: Some(true),
            roles: [1, 2],
            backed: 31,
            lights: [WebLight {
                mode: 2,
                brightness: 255,
                hue: 255,
                effect: 11,
                period: 5_000,
            }; MAX_LIGHTS],
            backlight: 100,
            glow: WebGlow {
                scope: 2,
                pattern: 11,
                period: 5_000,
                hue: 255,
                peak: 255,
            },
            audio: 2,
            playback: 1,
            volume: u8::MAX,
            muted: true,
            dropped: u32::MAX,
            health: WebHealth {
                heap_free: u32::MAX,
                heap_min: u32::MAX,
                clock: u16::MAX,
                uptime: u32::MAX,
                served: u32::MAX,
            },
            input: WebInput {
                down: true,
                x: u16::MAX,
                y: u16::MAX,
            },
            motion: [i32::MIN; 6],
            motion_valid: true,
            level: u16::MAX,
        };
        // Quotes escape to two bytes each, so a hostile SSID is the widest form.
        state.ssid = [b'"'; 32];
        let mut out = [0u8; STATE_BYTES];
        let len = state.json(&mut out).expect("the worst case fits");
        assert!(len < STATE_BYTES, "state took {len} of {STATE_BYTES} B");
    }

    #[test]
    fn a_named_link_is_written_with_its_address() {
        let mut state = WebState {
            ssid_len: 4,
            saved: true,
            address: Some([192, 168, 1, 20]),
            mac: Some([0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef]),
            channel: Some(6),
            rssi: Some(-55),
            secured: Some(true),
            ..WebState::default()
        };
        state.ssid[..4].copy_from_slice(b"home");
        let mut out = [0u8; STATE_BYTES];
        let len = state.json(&mut out).expect("a link fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert!(text.contains("\"ssid\":\"home\""), "{text}");
        assert!(text.contains("\"address\":\"192.168.1.20\""), "{text}");
        assert!(text.contains("\"mac\":\"02:1F:88:AB:CD:EF\""), "{text}");
        assert!(text.contains("\"saved\":true"), "{text}");
        assert!(text.contains("\"channel\":6"), "{text}");
        assert!(text.contains("\"rssi\":-55"), "{text}");
        assert!(text.contains("\"secured\":true"), "{text}");
    }

    #[test]
    fn a_document_that_does_not_fit_is_refused_rather_than_truncated() {
        let mut out = [0u8; 8];
        assert!(WebState::default().json(&mut out).is_none());
    }

    #[test]
    fn a_subscription_names_fields_and_ignores_unknown_ones() {
        assert_eq!(fields_mask(None), FIELD_ALL);
        assert_eq!(fields_mask(Some("page, level")), FIELD_PAGE | FIELD_LEVEL);
        assert_eq!(fields_mask(Some("volume")), FIELD_VOLUME);
        assert_eq!(fields_mask(Some("page,bogus")), FIELD_PAGE);
        assert_eq!(fields_mask(Some("bogus")), 0);
        assert_eq!(fields_mask(Some("")), 0);
    }

    #[test]
    fn a_full_document_carries_every_group_while_a_diff_honours_the_mask() {
        let previous = WebState::default();
        let current = WebState {
            page: 1,
            level: 42,
            ..WebState::default()
        };
        let mut out = [0u8; STATE_BYTES];
        let len = current.json(&mut out).expect("the full document fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert!(text.contains("\"page\":"), "{text}");
        assert!(text.contains("\"level\":42"), "{text}");
        assert!(text.contains("\"health\":"), "{text}");

        let len = current
            .diff_fields(&previous, &mut out, FIELD_PAGE)
            .expect("page fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert!(text.contains("\"page\":"), "{text}");
        assert!(!text.contains("\"level\""), "{text}");

        let len = current
            .diff_fields(&previous, &mut out, FIELD_LEVEL)
            .expect("level fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert!(text.contains("\"level\":42"), "{text}");
        assert!(!text.contains("\"page\""), "{text}");

        let len = current
            .diff_fields(&previous, &mut out, FIELD_INPUT)
            .expect("an untouched group writes an empty object");
        assert_eq!(&out[..len], b"{}");
        let same = WebState {
            level: 42,
            ..current
        };
        let len = same
            .diff_fields(&current, &mut out, FIELD_LEVEL)
            .expect("an unchanged value writes an empty object");
        assert_eq!(&out[..len], b"{}");

        let louder = WebState {
            volume: 75,
            ..previous
        };
        let len = louder
            .diff_fields(&previous, &mut out, FIELD_VOLUME)
            .expect("volume fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert_eq!(text, "{\"volume\":75}");
    }
}
