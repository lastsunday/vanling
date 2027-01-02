//! What the browser reads: one compact copy of the device state, published when it changes.

use crate::drivers::audio::AudioPhase;
use crate::drivers::network::{LinkPhase, NetworkError, SetupHost};
use crate::drivers::playback::PlaybackPhase;
use crate::web::WebConfig;
use crate::web::json::{
    push_bool, push_bssid, push_count, push_field, push_null, push_number, push_string, push_text,
    push_u64,
};
use crate::web::wire::{Bounded, Sink, push_i64, push_usize};

use crate::shared::model::{
    CertInfo, CivilTime, DeviceState, FilePath, GlowScope, LightState, LogConfig, MAX_LIGHTS,
    MAX_RECORDINGS, MAX_SENSOR_ENTRIES, PCF_CHANNELS, PcfConfig, SENSOR_ABSENT, SENSOR_PCF8591,
    SensorEntry, SntpServer, SntpSync, SurfaceRole, UtcOffset,
};
use crate::shared::route::PageId;

/// The largest state document this build can write. A worst-case test pins the real one under it.
pub const STATE_BYTES: usize = 4_096;

/// One bit per top-level group, so a page can subscribe to the parts it draws.
pub const FIELD_PAGE: u32 = 1 << 0;
pub const FIELD_LINK: u32 = 1 << 1;
pub const FIELD_ROLES: u32 = 1 << 2;
pub const FIELD_BACKED: u32 = 1 << 3;
pub const FIELD_LIGHTS: u32 = 1 << 4;
pub const FIELD_BACKLIGHT: u32 = 1 << 5;
pub const FIELD_GLOW: u32 = 1 << 6;
pub const FIELD_AUDIO: u32 = 1 << 7;
pub const FIELD_PLAYBACK: u32 = 1 << 8;
pub const FIELD_MUTED: u32 = 1 << 9;
pub const FIELD_DROPPED: u32 = 1 << 10;
pub const FIELD_HEALTH: u32 = 1 << 11;
pub const FIELD_INPUT: u32 = 1 << 12;
pub const FIELD_MOTION: u32 = 1 << 13;
pub const FIELD_LEVEL: u32 = 1 << 14;
pub const FIELD_VOLUME: u32 = 1 << 15;
pub const FIELD_RECORDINGS: u32 = 1 << 16;
pub const FIELD_SERVER: u32 = 1 << 17;
pub const FIELD_DISPLAY: u32 = 1 << 18;
pub const FIELD_SENSORS: u32 = 1 << 19;
pub const FIELD_LOCAL_MEDIA: u32 = 1 << 20;
pub const FIELD_ALL: u32 = u32::MAX;

/// A group's name as the page names it; `None` for a name this build has no group for.
pub fn field_mask(name: &str) -> Option<u32> {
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
        "recordings" => FIELD_RECORDINGS,
        "server" => FIELD_SERVER,
        "display" => FIELD_DISPLAY,
        "sensors" => FIELD_SENSORS,
        "local_media" => FIELD_LOCAL_MEDIA,
        _ => return None,
    })
}

/// The mask a `sub` message asks for; `None` keeps every group.
pub fn fields_mask(fields: Option<&str>) -> u32 {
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
    pub saturation: u8,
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
    pub saturation: u8,
    pub peak: u8,
}

/// Display output policy and runtime panel presence for logical screen 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebDisplay {
    /// `0` sync local and remote output, `1` remote only.
    pub policy: u8,
    pub panel_present: bool,
}

/// The glass's last contact, as the input card reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebInput {
    pub down: bool,
    pub x: u16,
    pub y: u16,
}

/// One saved recording as the browser lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebRecording {
    pub id: u8,
    pub ms: u32,
    pub bytes: u32,
}

/// The one local file the device is opening, reading or playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WebLocalMedia {
    pub kind: u8,
    pub phase: u8,
    pub error: u8,
    pub paused: bool,
    pub path: FilePath,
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
    pub actions: u32,
    /// IP-layer bytes received since boot.
    pub rx_bytes: u64,
    /// IP-layer bytes sent since boot.
    pub tx_bytes: u64,
    /// Authenticated WebSocket sessions open now, both lanes.
    pub ws_sessions: u32,
    /// WebSocket frame bytes received since boot, both lanes.
    pub ws_rx_bytes: u64,
    /// WebSocket frame bytes sent since boot, both lanes.
    pub ws_tx_bytes: u64,
    /// WebSocket text/binary messages received since boot.
    pub ws_rx_messages: u64,
    /// WebSocket text/binary messages sent since boot.
    pub ws_tx_messages: u64,
    /// Calibrated internal chip temperature in tenths of a degree Celsius.
    pub temperature_c10: Option<i16>,
    /// Coordinator loop busy share estimate, whole percent.
    pub cpu_load: Option<u8>,
    /// Stable reset reason code from `crate::diagnostics::ResetReason`.
    pub reset_reason: u8,
    /// Crashed boots in a row recorded at boot.
    pub crashed_boots: u16,
    /// Second-core stack high-water mark and size, when the part has a second core.
    pub stack_used: Option<u32>,
    pub stack_total: Option<u32>,
    pub chip_revision_major: Option<u8>,
    pub chip_revision_minor: Option<u8>,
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
    /// Seconds left on an automatic pause; `0` when serving or held stopped.
    pub resume_secs: u16,
    /// Effective station listeners, after a no-TLS build turns them plain.
    pub web: WebConfig,
    /// Whether this build carries TLS at all.
    pub tls: bool,
    /// The CA the worker last reported as in force; the setup page reads it as `/api/v1/cert`.
    pub cert: Option<CertInfo>,
    pub channel: Option<u8>,
    pub rssi: Option<i8>,
    pub secured: Option<bool>,
    /// `0` absent, `1` screen, `2` lamp, one per surface slot.
    pub roles: [u8; MAX_LIGHTS],
    /// Motion `1`, microphone `2`, speaker `4`, camera `8`, network `16`, recording `32`.
    pub backed: u8,
    pub lights: [WebLight; MAX_LIGHTS],
    pub display: WebDisplay,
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
    /// Roll, pitch, and integrated yaw, in tenths of a degree.
    pub motion_tilt: [i32; 3],
    pub motion_valid: bool,
    /// A-weighted microphone RMS in LSB; `0` while no capture runs.
    pub level: u16,
    pub recordings: [WebRecording; MAX_RECORDINGS],
    pub recording_count: u8,
    pub local_media: WebLocalMedia,
    /// `0` unsupported, `1` no hardware, `2` present but no valid reading, `3` valid.
    pub env_availability: u8,
    /// Present environment slots (BMP180, DHT12, PCF8591), never the RTC.
    pub env_sensors: [SensorEntry; MAX_SENSOR_ENTRIES],
    pub env_sensor_count: u8,
    /// Per-chip PCF8591 channel meanings, address order `0x48..=0x4F`.
    pub pcf_config: PcfConfig,
    /// `0` unsupported, `1` no hardware, `2` present but invalid, `3` valid time.
    pub clock_availability: u8,
    /// Local wall time converted from the RTC's stored UTC with `timezone`.
    pub clock_time: Option<CivilTime>,
    /// Fixed local display offset in minutes from UTC.
    pub timezone: UtcOffset,
    /// `0` idle, `1` saving, `2` confirmed, `3` failed.
    pub clock_write: u8,
    /// Saved SNTP server used by background fallback and manual sync.
    pub sntp_server: SntpServer,
    /// `0` idle, `1` syncing, `2` succeeded, `3` failed.
    pub sntp_sync: u8,
    /// System log flush interval, segment/total caps and retention.
    pub log_config: LogConfig,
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
        let mut env_sensors = [SensorEntry::empty(); MAX_SENSOR_ENTRIES];
        let mut env_sensor_count = 0u8;
        for entry in state
            .sensors
            .entries()
            .iter()
            .copied()
            .filter(|entry| entry.is_environment() && entry.state() != SENSOR_ABSENT)
        {
            env_sensors[usize::from(env_sensor_count)] = entry;
            env_sensor_count += 1;
        }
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
            resume_secs: state.server.resume_secs,
            web: state.server.web,
            tls: cfg!(feature = "tls"),
            cert: state.certificate.info(),
            channel,
            rssi,
            secured,
            roles: state.surface_roles.map(role_code),
            backed: backed_code(state),
            lights: state.shown_lights().map(light),
            display: WebDisplay {
                policy: state.display.policy.code(),
                panel_present: state.display.panel_present,
            },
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
                saturation: state.glow.breath.saturation,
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
            volume: state.playback.volume,
            muted: state.playback.muted,
            dropped: state.dropped_intents,
            health: WebHealth {
                heap_free: state.server.heap_free,
                heap_min: state.server.heap_min,
                clock: state.clock_mhz,
                uptime: state.uptime_secs,
                served: state.server.served,
                actions: state.actions,
                rx_bytes: state.server.rx_bytes,
                tx_bytes: state.server.tx_bytes,
                ws_sessions: state.server.ws_sessions,
                ws_rx_bytes: state.server.ws_rx_bytes,
                ws_tx_bytes: state.server.ws_tx_bytes,
                ws_rx_messages: state.server.ws_rx_messages,
                ws_tx_messages: state.server.ws_tx_messages,
                temperature_c10: state.diagnostics.chip.temperature_c10,
                cpu_load: state.diagnostics.cpu_load,
                reset_reason: state.diagnostics.chip.reset_reason.code(),
                crashed_boots: state.diagnostics.chip.crashed_boots,
                stack_used: state
                    .diagnostics
                    .chip
                    .second_core_stack
                    .map(|stack| stack.used),
                stack_total: state
                    .diagnostics
                    .chip
                    .second_core_stack
                    .map(|stack| stack.total),
                chip_revision_major: state.diagnostics.chip.chip_revision.map(|rev| rev.major),
                chip_revision_minor: state.diagnostics.chip.chip_revision.map(|rev| rev.minor),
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
            motion_tilt: state.motion.sample.map_or([0; 3], |sample| {
                [
                    i32::from(sample.tilt_deg_x10[0]),
                    i32::from(sample.tilt_deg_x10[1]),
                    i32::from(sample.tilt_deg_x10[2]),
                ]
            }),
            motion_valid: state.motion.sample.is_some_and(|sample| sample.valid),
            level: state.audio.view.live.dba_lsb,
            recordings: {
                let mut recordings = [WebRecording::default(); MAX_RECORDINGS];
                for (slot, item) in recordings.iter_mut().zip(state.recording.items()) {
                    *slot = WebRecording {
                        id: item.id,
                        ms: item.ms,
                        bytes: item.bytes,
                    };
                }
                recordings
            },
            recording_count: state.recording.items().len() as u8,
            local_media: WebLocalMedia {
                kind: state.local_media.kind.code(),
                phase: state.local_media.phase.code(),
                error: state.local_media.error.code(),
                paused: state.local_media.paused,
                path: state.local_media.path,
            },
            env_availability: if !state.sensors.supported {
                0
            } else if state.sensors.environment_valid() {
                3
            } else if state.sensors.environment_present() {
                2
            } else {
                1
            },
            env_sensors,
            env_sensor_count,
            pcf_config: state.pcf_config,
            clock_availability: if !state.sensors.supported {
                0
            } else if state.sensors.clock().is_some() {
                3
            } else if state.sensors.clock_present() || state.sensors.clock_invalid() {
                2
            } else {
                1
            },
            clock_time: state.local_clock(),
            timezone: state.timezone,
            clock_write: match state.clock_write {
                crate::shared::model::ClockWrite::Idle => 0,
                crate::shared::model::ClockWrite::Saving => 1,
                crate::shared::model::ClockWrite::Confirmed => 2,
                crate::shared::model::ClockWrite::Failed => 3,
            },
            sntp_server: state.sntp_server,
            sntp_sync: match state.sntp_sync {
                SntpSync::Idle => 0,
                SntpSync::Syncing => 1,
                SntpSync::Succeeded => 2,
                SntpSync::Failed => 3,
            },
            log_config: state.log_config,
        }
    }

    /// The state document, written into `out`; `None` when it does not fit.
    pub fn json(&self, out: &mut [u8]) -> Option<usize> {
        self.json_fields(out, FIELD_ALL)
    }

    /// Only the groups in `mask`; an empty mask writes `{}`.
    pub fn json_fields(&self, out: &mut [u8], mask: u32) -> Option<usize> {
        let mut sink = Bounded::new(out);
        let mut comma = false;
        let ok =
            sink.write(b"{") && self.write_fields(&mut sink, &mut comma, mask) && sink.write(b"}");
        ok.then(|| sink.written())
    }

    /// The groups in `mask` whose value differs from `prev`; nothing changed writes `{}`.
    pub fn diff_fields(&self, prev: &Self, out: &mut [u8], mask: u32) -> Option<usize> {
        let mut sink = Bounded::new(out);
        let mut comma = false;
        let ok = sink.write(b"{")
            && self.write_diff(&mut sink, &mut comma, prev, mask)
            && sink.write(b"}");
        ok.then(|| sink.written())
    }

    fn write_fields(&self, out: &mut impl Sink, comma: &mut bool, mask: u32) -> bool {
        (mask & FIELD_PAGE == 0 || self.write_page(out, comma))
            && (mask & FIELD_LINK == 0 || self.write_link(out, comma))
            && (mask & FIELD_ROLES == 0 || self.write_roles(out, comma))
            && (mask & FIELD_BACKED == 0
                || push_number(out, comma, "backed", i64::from(self.backed)))
            && (mask & FIELD_LIGHTS == 0 || self.write_lights(out, comma))
            && (mask & FIELD_DISPLAY == 0 || self.write_display(out, comma))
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
            && (mask & FIELD_SERVER == 0 || self.write_server(out, comma))
            && (mask & FIELD_HEALTH == 0 || self.write_health(out, comma))
            && (mask & FIELD_INPUT == 0 || self.write_input(out, comma))
            && (mask & FIELD_MOTION == 0 || self.write_motion(out, comma))
            && (mask & FIELD_LEVEL == 0 || push_number(out, comma, "level", i64::from(self.level)))
            && (mask & FIELD_RECORDINGS == 0 || self.write_recordings(out, comma))
            && (mask & FIELD_LOCAL_MEDIA == 0 || self.write_local_media(out, comma))
            && (mask & FIELD_SENSORS == 0 || self.write_sensors(out, comma))
    }

    fn write_sensors(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        let clock = self.clock_time.unwrap_or_default();
        push_number(
            out,
            comma,
            "env_availability",
            i64::from(self.env_availability),
        ) && push_number(
            out,
            comma,
            "clock_availability",
            i64::from(self.clock_availability),
        ) && push_number(
            out,
            comma,
            "timezone_minutes",
            i64::from(self.timezone.minutes()),
        ) && push_number(out, comma, "clock_write", i64::from(self.clock_write))
            && push_field(out, comma, "sntp_server")
            && push_string(out, self.sntp_server.as_bytes())
            && push_number(out, comma, "sntp_sync", i64::from(self.sntp_sync))
            && push_number(out, comma, "clock_year", i64::from(clock.year))
            && push_number(out, comma, "clock_month", i64::from(clock.month))
            && push_number(out, comma, "clock_date", i64::from(clock.date))
            && push_number(out, comma, "clock_hour", i64::from(clock.hour))
            && push_number(out, comma, "clock_minute", i64::from(clock.minute))
            && push_number(out, comma, "clock_second", i64::from(clock.second))
            && self.write_pcf_config(out, comma)
            && push_bool(out, comma, "log_enabled", self.log_config.enabled)
            && push_number(
                out,
                comma,
                "log_flush_secs",
                i64::from(self.log_config.flush_interval_secs),
            )
            && push_number(
                out,
                comma,
                "log_segment_bytes",
                i64::from(self.log_config.segment_bytes),
            )
            && push_number(
                out,
                comma,
                "log_total_bytes",
                i64::from(self.log_config.total_bytes),
            )
            && push_number(
                out,
                comma,
                "log_retention_days",
                i64::from(self.log_config.retention_days),
            )
            && self.write_env_sensors(out, comma)
    }

    fn write_pcf_config(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "pcf_config")
            && out.write(b"[")
            && {
                let bytes = self.pcf_config.to_bytes();
                bytes
                    .chunks(PCF_CHANNELS)
                    .enumerate()
                    .all(|(row, channels)| {
                        out.write(if row == 0 { &b""[..] } else { &b","[..] })
                            && out.write(b"[")
                            && channels.iter().enumerate().all(|(index, code)| {
                                out.write(if index == 0 { &b""[..] } else { &b","[..] })
                                    && push_usize(out, usize::from(*code))
                            })
                            && out.write(b"]")
                    })
            }
            && out.write(b"]")
    }

    fn write_env_sensors(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "env_sensors")
            && out.write(b"[")
            && {
                let count = usize::from(self.env_sensor_count).min(MAX_SENSOR_ENTRIES);
                self.env_sensors[..count]
                    .iter()
                    .enumerate()
                    .all(|(index, entry)| {
                        let mut field = false;
                        out.write(if index == 0 { &b""[..] } else { &b","[..] })
                            && out.write(b"{")
                            && push_number(out, &mut field, "kind", i64::from(entry.kind()))
                            && push_number(out, &mut field, "address", i64::from(entry.address()))
                            && push_number(out, &mut field, "state", i64::from(entry.state()))
                            && match entry.temperature_c_x10() {
                                Some(value) => push_number(
                                    out,
                                    &mut field,
                                    "temperature_c10",
                                    i64::from(value),
                                ),
                                None => true,
                            }
                            && match entry.humidity_rh_x10() {
                                Some(value) => push_number(
                                    out,
                                    &mut field,
                                    "humidity_rh_x10",
                                    i64::from(value),
                                ),
                                None => true,
                            }
                            && match entry.pressure_pa() {
                                Some(value) => {
                                    push_number(out, &mut field, "pressure_pa", i64::from(value))
                                }
                                None => true,
                            }
                            && (entry.kind() != SENSOR_PCF8591
                                || match entry.raw_adc() {
                                    Some(values) => {
                                        push_field(out, &mut field, "raw_adc")
                                            && out.write(b"[")
                                            && values.iter().enumerate().all(|(index, value)| {
                                                out.write(if index == 0 {
                                                    &b""[..]
                                                } else {
                                                    &b","[..]
                                                }) && push_usize(out, usize::from(*value))
                                            })
                                            && out.write(b"]")
                                    }
                                    None => true,
                                })
                            && out.write(b"}")
                    })
            }
            && out.write(b"]")
    }

    fn write_diff(&self, out: &mut impl Sink, comma: &mut bool, prev: &Self, mask: u32) -> bool {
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
        if mask & FIELD_DISPLAY != 0
            && self.display != prev.display
            && !self.write_display(out, comma)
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
        if mask & FIELD_SERVER != 0
            && (self.serving != prev.serving
                || self.resume_secs != prev.resume_secs
                || self.web != prev.web
                || self.tls != prev.tls)
            && !self.write_server(out, comma)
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
            && (self.motion != prev.motion
                || self.motion_tilt != prev.motion_tilt
                || self.motion_valid != prev.motion_valid)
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
        if mask & FIELD_RECORDINGS != 0
            && self.recordings != prev.recordings
            && !self.write_recordings(out, comma)
        {
            return false;
        }
        if mask & FIELD_LOCAL_MEDIA != 0
            && self.local_media != prev.local_media
            && !self.write_local_media(out, comma)
        {
            return false;
        }
        if mask & FIELD_SENSORS != 0
            && (self.env_availability != prev.env_availability
                || self.env_sensor_count != prev.env_sensor_count
                || self.env_sensors != prev.env_sensors
                || self.pcf_config != prev.pcf_config
                || self.clock_availability != prev.clock_availability
                || self.clock_time != prev.clock_time
                || self.timezone != prev.timezone
                || self.clock_write != prev.clock_write
                || self.sntp_server != prev.sntp_server
                || self.sntp_sync != prev.sntp_sync
                || self.log_config != prev.log_config)
            && !self.write_sensors(out, comma)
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
                        && push_number(out, &mut field, "saturation", i64::from(light.saturation))
                        && push_number(out, &mut field, "effect", i64::from(light.effect))
                        && push_number(out, &mut field, "period", i64::from(light.period))
                        && out.write(b"}")
                })
            }
            && out.write(b"]")
    }

    fn write_display(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "display")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_number(out, &mut inner, "policy", i64::from(self.display.policy))
                    && push_bool(out, &mut inner, "panelPresent", self.display.panel_present)
            }
            && out.write(b"}")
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
                    && push_number(
                        out,
                        &mut inner,
                        "saturation",
                        i64::from(self.glow.saturation),
                    )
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
                    && push_field(out, &mut inner, "tilt")
                    && write_numbers(out, &self.motion_tilt)
                    && push_bool(out, &mut inner, "valid", self.motion_valid)
            }
            && out.write(b"}")
    }

    fn write_recordings(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "recordings")
            && out.write(b"[")
            && {
                let count = usize::from(self.recording_count).min(MAX_RECORDINGS);
                self.recordings[..count]
                    .iter()
                    .enumerate()
                    .all(|(index, item)| {
                        let mut field = false;
                        out.write(if index == 0 { &b""[..] } else { &b","[..] })
                            && out.write(b"{")
                            && push_number(out, &mut field, "id", i64::from(item.id))
                            && push_number(out, &mut field, "ms", i64::from(item.ms))
                            && push_number(out, &mut field, "bytes", i64::from(item.bytes))
                            && out.write(b"}")
                    })
            }
            && out.write(b"]")
    }

    fn write_local_media(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "local_media")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_number(out, &mut inner, "kind", i64::from(self.local_media.kind))
                    && push_number(out, &mut inner, "phase", i64::from(self.local_media.phase))
                    && push_number(out, &mut inner, "error", i64::from(self.local_media.error))
                    && push_bool(out, &mut inner, "paused", self.local_media.paused)
                    && push_field(out, &mut inner, "path")
                    && push_string(out, self.local_media.path.as_bytes())
            }
            && out.write(b"}")
    }

    fn write_server(&self, out: &mut impl Sink, comma: &mut bool) -> bool {
        push_field(out, comma, "server")
            && out.write(b"{")
            && {
                let mut inner = false;
                push_bool(out, &mut inner, "serving", self.serving)
                    && push_number(out, &mut inner, "resumeIn", i64::from(self.resume_secs))
                    && push_bool(out, &mut inner, "http", self.web.http)
                    && push_bool(out, &mut inner, "https", self.web.https)
                    && push_bool(out, &mut inner, "redirect", self.web.redirect)
                    && push_bool(out, &mut inner, "tls", self.tls)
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
                    && push_count(out, &mut inner, "actions", self.health.actions as usize)
                    && push_u64(out, &mut inner, "rxBytes", self.health.rx_bytes)
                    && push_u64(out, &mut inner, "txBytes", self.health.tx_bytes)
                    && push_count(
                        out,
                        &mut inner,
                        "wsSessions",
                        self.health.ws_sessions as usize,
                    )
                    && push_u64(out, &mut inner, "wsRxBytes", self.health.ws_rx_bytes)
                    && push_u64(out, &mut inner, "wsTxBytes", self.health.ws_tx_bytes)
                    && push_u64(out, &mut inner, "wsRxMessages", self.health.ws_rx_messages)
                    && push_u64(out, &mut inner, "wsTxMessages", self.health.ws_tx_messages)
                    && push_optional_number(
                        out,
                        &mut inner,
                        "temperatureC10",
                        self.health.temperature_c10.map(i64::from),
                    )
                    && push_optional_number(
                        out,
                        &mut inner,
                        "cpuLoad",
                        self.health.cpu_load.map(i64::from),
                    )
                    && push_count(
                        out,
                        &mut inner,
                        "resetReason",
                        usize::from(self.health.reset_reason),
                    )
                    && push_count(
                        out,
                        &mut inner,
                        "crashedBoots",
                        usize::from(self.health.crashed_boots),
                    )
                    && push_optional_number(
                        out,
                        &mut inner,
                        "stackUsed",
                        self.health.stack_used.map(i64::from),
                    )
                    && push_optional_number(
                        out,
                        &mut inner,
                        "stackTotal",
                        self.health.stack_total.map(i64::from),
                    )
                    && push_optional_number(
                        out,
                        &mut inner,
                        "chipRevisionMajor",
                        self.health.chip_revision_major.map(i64::from),
                    )
                    && push_optional_number(
                        out,
                        &mut inner,
                        "chipRevisionMinor",
                        self.health.chip_revision_minor.map(i64::from),
                    )
            }
            && out.write(b"}")
    }
}

fn push_optional_number(
    out: &mut impl Sink,
    comma: &mut bool,
    name: &str,
    value: Option<i64>,
) -> bool {
    match value {
        Some(value) => push_number(out, comma, name, value),
        None => push_null(out, comma, name),
    }
}

/// An empty diff body, `{}`.
const EMPTY: usize = 2;

/// Wraps a full state document for the control lane.
pub fn full_message(state: &WebState, out: &mut [u8]) -> Option<usize> {
    wrap(b"{\"t\":\"state\",\"state\":", out, |body| state.json(body))
}

/// Wraps a masked diff; `None` when every subscribed group stayed the same.
pub fn diff_message(state: &WebState, prev: &WebState, mask: u32, out: &mut [u8]) -> Option<usize> {
    let len = wrap(b"{\"t\":\"diff\",\"d\":", out, |body| {
        state.diff_fields(prev, body, mask)
    })?;
    // A diff whose subscribed groups all stayed put is not worth a frame.
    let head = b"{\"t\":\"diff\",\"d\":".len();
    (len != head + EMPTY + 1).then_some(len)
}

fn wrap(
    head: &[u8],
    out: &mut [u8],
    body: impl FnOnce(&mut [u8]) -> Option<usize>,
) -> Option<usize> {
    let start = head.len();
    if out.len() <= start + 1 {
        return None;
    }
    let end = out.len() - 1;
    let len = body(&mut out[start..end])?;
    out[..start].copy_from_slice(head);
    out[start + len] = b'}';
    Some(start + len + 1)
}

fn light(state: LightState) -> WebLight {
    match state {
        LightState::Off => WebLight::default(),
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => WebLight {
            mode: 2,
            brightness,
            hue,
            saturation,
            ..WebLight::default()
        },
        LightState::Breath(breath) => WebLight {
            mode: 1,
            brightness: breath.max_brightness,
            hue: breath.hue,
            saturation: breath.saturation,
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
        | (u8::from(backed.recording) << 5)
        | (u8::from(backed.files) << 6)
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
            (index == 0 || out.write(b",")) && push_i64(out, i64::from(*value))
        })
        && out.write(b"]")
}

fn write_string(out: &mut impl Sink, bytes: &[u8]) -> bool {
    push_string(out, bytes)
}

fn write_ipv4(out: &mut impl Sink, octets: [u8; 4]) -> bool {
    out.write(b"\"")
        && octets.iter().enumerate().all(|(index, octet)| {
            (index == 0 || out.write(b".")) && push_usize(out, usize::from(*octet))
        })
        && out.write(b"\"")
}

#[cfg(test)]
mod tests;
