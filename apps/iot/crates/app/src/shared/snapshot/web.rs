//! What the browser reads: one compact copy of the device state, published when it changes.

use iot_core::drivers::audio::AudioPhase;
use iot_core::drivers::network::{LinkPhase, NetworkError, SetupHost};
use iot_core::drivers::playback::PlaybackPhase;
use iot_core::web::json::{push_bool, push_bssid, push_count, push_field, push_number, push_text};
use iot_core::web::wire::{Bounded, Sink, push_usize};

use crate::shared::model::{DeviceState, GlowScope, LightState, MAX_LIGHTS, SurfaceRole};
use crate::shared::route::PageId;

/// The largest state document this build can write. A worst-case test pins the real one under it.
pub const STATE_BYTES: usize = 1_024;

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
    pub muted: bool,
    pub dropped: u32,
    pub health: WebHealth,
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
            muted: state.playback.muted,
            dropped: state.dropped_intents,
            health: WebHealth {
                heap_free: state.server.heap_free,
                heap_min: state.server.heap_min,
                clock: state.clock_mhz,
                uptime: 0,
                served: state.server.served,
            },
        }
    }

    /// The state document, written into `out`; `None` when it does not fit.
    pub fn json(&self, out: &mut [u8]) -> Option<usize> {
        let page = PageId::from_code(self.page).map_or("", |page| page.path());
        let mut sink = Bounded::new(out);
        let mut comma = false;
        let ok = sink.write(b"{")
            && push_field(&mut sink, &mut comma, "page")
            && sink.write(b"{\"code\":")
            && push_usize(&mut sink, usize::from(self.page))
            && sink.write(b",\"name\":")
            && write_string(&mut sink, page.as_bytes())
            && sink.write(b"}")
            && push_field(&mut sink, &mut comma, "link")
            && sink.write(b"{")
            && {
                let mut inner = false;
                push_number(&mut sink, &mut inner, "phase", i64::from(self.phase))
                    && push_number(&mut sink, &mut inner, "error", i64::from(self.error))
                    && push_text(
                        &mut sink,
                        &mut inner,
                        "ssid",
                        &self.ssid[..usize::from(self.ssid_len)],
                    )
                    && match self.address {
                        Some(address) => {
                            push_field(&mut sink, &mut inner, "address")
                                && write_ipv4(&mut sink, address)
                        }
                        None => push_field(&mut sink, &mut inner, "address") && sink.write(b"null"),
                    }
                    && match self.mac {
                        Some(mac) => {
                            push_field(&mut sink, &mut inner, "mac")
                                && sink.write(b"\"")
                                && push_bssid(&mut sink, mac)
                                && sink.write(b"\"")
                        }
                        None => push_field(&mut sink, &mut inner, "mac") && sink.write(b"null"),
                    }
                    && push_bool(&mut sink, &mut inner, "saved", self.saved)
                    && push_bool(&mut sink, &mut inner, "setup", self.setup)
                    && match self.channel {
                        Some(channel) => {
                            push_number(&mut sink, &mut inner, "channel", i64::from(channel))
                        }
                        None => push_field(&mut sink, &mut inner, "channel") && sink.write(b"null"),
                    }
                    && match self.rssi {
                        Some(rssi) => push_number(&mut sink, &mut inner, "rssi", i64::from(rssi)),
                        None => push_field(&mut sink, &mut inner, "rssi") && sink.write(b"null"),
                    }
                    && match self.secured {
                        Some(secured) => push_bool(&mut sink, &mut inner, "secured", secured),
                        None => push_field(&mut sink, &mut inner, "secured") && sink.write(b"null"),
                    }
            }
            && sink.write(b"}")
            && push_field(&mut sink, &mut comma, "roles")
            && sink.write(b"[")
            && {
                let mut inner = false;
                self.roles.iter().all(|role| {
                    sink.write(if inner { &b","[..] } else { &b""[..] })
                        && {
                            inner = true;
                            true
                        }
                        && push_usize(&mut sink, usize::from(*role))
                })
            }
            && sink.write(b"]")
            && push_number(&mut sink, &mut comma, "backed", i64::from(self.backed))
            && push_field(&mut sink, &mut comma, "lights")
            && sink.write(b"[")
            && {
                let mut inner = false;
                self.lights.iter().all(|light| {
                    let mut field = false;
                    sink.write(if inner { &b","[..] } else { &b""[..] })
                        && {
                            inner = true;
                            true
                        }
                        && sink.write(b"{")
                        && push_number(&mut sink, &mut field, "mode", i64::from(light.mode))
                        && push_number(
                            &mut sink,
                            &mut field,
                            "brightness",
                            i64::from(light.brightness),
                        )
                        && push_number(&mut sink, &mut field, "hue", i64::from(light.hue))
                        && push_number(&mut sink, &mut field, "effect", i64::from(light.effect))
                        && push_number(&mut sink, &mut field, "period", i64::from(light.period))
                        && sink.write(b"}")
                })
            }
            && sink.write(b"]")
            && push_number(
                &mut sink,
                &mut comma,
                "backlight",
                i64::from(self.backlight),
            )
            && push_field(&mut sink, &mut comma, "glow")
            && sink.write(b"{")
            && {
                let mut inner = false;
                push_number(&mut sink, &mut inner, "scope", i64::from(self.glow.scope))
                    && push_number(
                        &mut sink,
                        &mut inner,
                        "pattern",
                        i64::from(self.glow.pattern),
                    )
                    && push_number(&mut sink, &mut inner, "period", i64::from(self.glow.period))
                    && push_number(&mut sink, &mut inner, "hue", i64::from(self.glow.hue))
                    && push_number(&mut sink, &mut inner, "peak", i64::from(self.glow.peak))
            }
            && sink.write(b"}")
            && push_number(&mut sink, &mut comma, "audio", i64::from(self.audio))
            && push_number(&mut sink, &mut comma, "playback", i64::from(self.playback))
            && push_bool(&mut sink, &mut comma, "muted", self.muted)
            && push_count(&mut sink, &mut comma, "dropped", self.dropped as usize)
            && push_field(&mut sink, &mut comma, "health")
            && sink.write(b"{")
            && {
                let mut inner = false;
                push_count(
                    &mut sink,
                    &mut inner,
                    "heapFree",
                    self.health.heap_free as usize,
                ) && push_count(
                    &mut sink,
                    &mut inner,
                    "heapMin",
                    self.health.heap_min as usize,
                ) && push_number(&mut sink, &mut inner, "clock", i64::from(self.health.clock))
                    && push_count(&mut sink, &mut inner, "uptime", self.health.uptime as usize)
                    && push_count(&mut sink, &mut inner, "served", self.health.served as usize)
            }
            && sink.write(b"}")
            && sink.write(b"}");
        ok.then(|| sink.written())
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
            muted: true,
            dropped: u32::MAX,
            health: WebHealth {
                heap_free: u32::MAX,
                heap_min: u32::MAX,
                clock: u16::MAX,
                uptime: u32::MAX,
                served: u32::MAX,
            },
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
}
