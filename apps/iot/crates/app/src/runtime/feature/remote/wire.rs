//! Shared stateless framing for the three remote-screen channels: the generation fields,
//! negotiation capabilities, JSON control messages and a bounded latest-wins send window.
//! Each feature owns its sessions, codecs and ACK state around these pieces.

use alloc::string::String;
use core::fmt::Write as _;

use iot_core::drivers::input::ButtonInfo;
use iot_core::remote::{FrameKind, Generations, Header};
pub use iot_core::remote::{HEADER_BYTES, PROTOCOL_VERSION};
use iot_core::web::json::Object;

use alloc::vec::Vec;

/// What a browser sends for one pointer contact; coordinates are device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerInput {
    pub id: u8,
    /// Monotonic per-view input sequence used to drop reordered pointer events.
    pub seq: u32,
    pub x: i16,
    pub y: i16,
    pub phase: PointerPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// What a browser sends for one physical-button edge; recognition stays on the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonInput {
    pub id: u8,
    /// Shares the per-view input sequence with pointer reports to drop reordering.
    pub seq: u32,
    pub phase: ButtonPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonPhase {
    Down,
    Up,
}

/// Validated semantic control operation from a browser view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticOpKind {
    Activate,
    SetValue,
    TextCommit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticOp {
    pub seq: u32,
    pub tag: u16,
    pub kind: SemanticOpKind,
    pub value: i32,
    pub text: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Pointer(PointerInput),
    Focus { tag: u16, focused: bool },
    Ime { tag: u16, bytes: Vec<u8> },
    Semantic(crate::shared::intent::SemanticIntent),
    Cancelled { id: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticError {
    Stale,
    BadRequest,
    Unauthorized,
    Detached,
}

pub const CAP_RAW565: u32 = 1;
pub const CAP_JPEG: u32 = 2;
pub const CAP_SCENE: u32 = 4;
pub const CAP_MIRROR_CONFIG: u32 = 8;
pub const CAP_SCENE_TILES: u32 = 16;
pub const CAP_SEMANTIC: u32 = 32;
pub const CAP_SEMANTIC_DELTA: u32 = 64;

/// Bounds for the mirror encoder's shared effective configuration.
pub const MIRROR_MIN_QUALITY: u8 = 20;
pub const MIRROR_MAX_QUALITY: u8 = 95;
pub const MIRROR_DEFAULT_QUALITY: u8 = 65;
pub const MIRROR_MIN_FPS: u8 = 1;
pub const MIRROR_MAX_FPS: u8 = 30;
pub const MIRROR_DEFAULT_FPS: u8 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorConfig {
    pub quality: u8,
    pub max_fps: u8,
}

impl MirrorConfig {
    pub const DEFAULT: Self = Self {
        quality: MIRROR_DEFAULT_QUALITY,
        max_fps: MIRROR_DEFAULT_FPS,
    };

    /// Device-authoritative clamp applied to every requested mirror configuration.
    pub fn clamped(self) -> Self {
        Self {
            quality: self.quality.clamp(MIRROR_MIN_QUALITY, MIRROR_MAX_QUALITY),
            max_fps: self.max_fps.clamp(MIRROR_MIN_FPS, MIRROR_MAX_FPS),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    BadRequest,
    Unauthorized,
    Stale,
    Unsupported,
    Detached,
    Version,
    Capability,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadRequest => "bad-request",
            Self::Unauthorized => "unauthorized",
            Self::Stale => "stale",
            Self::Unsupported => "unsupported",
            Self::Detached => "detached",
            Self::Version => "version",
            Self::Capability => "capability",
        }
    }
}

/// The client's opening message. The key authenticates inside the WebSocket; `ready` returns
/// the screen's authoritative generations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub screen_id: u8,
    pub key: String,
    pub capabilities: u32,
    pub mirror: Option<MirrorConfig>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub screen_id: u8,
    pub generations: Generations,
    pub capabilities: u32,
    pub session: u32,
    pub buttons: Vec<ButtonInfo>,
    pub mirror: Option<MirrorConfig>,
}

pub fn encode_hello(hello: &Hello) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"t\":\"hello\",\"version\":{},\"screen_id\":{},\"key\":\"{}\",\"caps\":{}",
        PROTOCOL_VERSION, hello.screen_id, hello.key, hello.capabilities
    );
    if let Some(mirror) = hello.mirror {
        let _ = write!(
            out,
            ",\"mirror_quality\":{},\"mirror_fps\":{}",
            mirror.quality, mirror.max_fps
        );
    }
    out.push('}');
    out
}

pub fn parse_hello(text: &str) -> Result<Hello, ErrorCode> {
    let object = Object::parse(text.as_bytes()).ok_or(ErrorCode::BadRequest)?;
    if object.str("t") != Some("hello") {
        return Err(ErrorCode::BadRequest);
    }
    let Some(version) = object.int("version") else {
        return Err(ErrorCode::Version);
    };
    if version != i64::from(PROTOCOL_VERSION) {
        return Err(ErrorCode::Version);
    }
    let int = |name: &str| -> Result<u64, ErrorCode> {
        u64::try_from(object.int(name).ok_or(ErrorCode::BadRequest)?)
            .map_err(|_| ErrorCode::BadRequest)
    };
    let screen_id = u8::try_from(int("screen_id")?).map_err(|_| ErrorCode::BadRequest)?;
    let key = String::from(object.str("key").ok_or(ErrorCode::Unauthorized)?);
    let capabilities = u32::try_from(int("caps")?).map_err(|_| ErrorCode::BadRequest)?;
    let mirror = match (object.int("mirror_quality"), object.int("mirror_fps")) {
        (None, None) => None,
        (Some(quality), Some(max_fps)) => Some(MirrorConfig {
            quality: u8::try_from(quality).map_err(|_| ErrorCode::BadRequest)?,
            max_fps: u8::try_from(max_fps).map_err(|_| ErrorCode::BadRequest)?,
        }),
        _ => return Err(ErrorCode::BadRequest),
    };
    Ok(Hello {
        screen_id,
        key,
        capabilities,
        mirror,
    })
}

pub fn encode_ready(ready: &Ready) -> String {
    let mut out = String::new();
    let g = ready.generations;
    let _ = write!(
        out,
        "{{\"t\":\"ready\",\"version\":{},\"screen_id\":{},\"topology_gen\":{},\"viewport_gen\":{},\"layout_gen\":{},\"state_epoch\":{},\"caps\":{},\"session\":{},\"buttons\":[",
        PROTOCOL_VERSION,
        ready.screen_id,
        g.topology_gen,
        g.viewport_gen,
        g.layout_gen,
        g.state_epoch,
        ready.capabilities,
        ready.session
    );
    for (index, button) in ready.buttons.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"id\":{},\"label\":\"{}\"}}",
            button.id, button.label
        );
    }
    out.push(']');
    if let Some(mirror) = ready.mirror {
        let _ = write!(
            out,
            ",\"mirror_quality\":{},\"mirror_fps\":{}",
            mirror.quality, mirror.max_fps
        );
    }
    out.push('}');
    out
}

/// Runtime mirror configuration request and the device's effective-config reply share a shape;
/// only clients that negotiated [`CAP_MIRROR_CONFIG`] may use it.
pub fn encode_config(config: &MirrorConfig) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"t\":\"config\",\"quality\":{},\"max_fps\":{}}}",
        config.quality, config.max_fps
    );
    out
}

pub fn parse_config(text: &str) -> Result<MirrorConfig, ErrorCode> {
    let object = Object::parse(text.as_bytes()).ok_or(ErrorCode::BadRequest)?;
    if object.str("t") != Some("config") {
        return Err(ErrorCode::BadRequest);
    }
    let quality = u64::try_from(object.int("quality").ok_or(ErrorCode::BadRequest)?)
        .ok()
        .and_then(|value| u8::try_from(value).ok())
        .ok_or(ErrorCode::BadRequest)?;
    let max_fps = u64::try_from(object.int("max_fps").ok_or(ErrorCode::BadRequest)?)
        .ok()
        .and_then(|value| u8::try_from(value).ok())
        .ok_or(ErrorCode::BadRequest)?;
    Ok(MirrorConfig { quality, max_fps })
}

pub fn encode_ack(seq: u16, generations: Generations) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"t\":\"ack\",\"seq\":{seq},\"screen_id\":{},\"topology_gen\":{},\"viewport_gen\":{},\"layout_gen\":{},\"state_epoch\":{}}}",
        generations.screen_id,
        generations.topology_gen,
        generations.viewport_gen,
        generations.layout_gen,
        generations.state_epoch
    );
    out
}

pub fn parse_ack(text: &str) -> Result<(u16, Generations), ErrorCode> {
    let object = Object::parse(text.as_bytes()).ok_or(ErrorCode::BadRequest)?;
    if object.str("t") != Some("ack") {
        return Err(ErrorCode::BadRequest);
    }
    let int = |name: &str| -> Result<u64, ErrorCode> {
        u64::try_from(object.int(name).ok_or(ErrorCode::BadRequest)?)
            .map_err(|_| ErrorCode::BadRequest)
    };
    Ok((
        u16::try_from(int("seq")?).map_err(|_| ErrorCode::BadRequest)?,
        Generations::new(
            u8::try_from(int("screen_id")?).map_err(|_| ErrorCode::BadRequest)?,
            u32::try_from(int("topology_gen")?).map_err(|_| ErrorCode::BadRequest)?,
            u32::try_from(int("viewport_gen")?).map_err(|_| ErrorCode::BadRequest)?,
            u32::try_from(int("layout_gen")?).map_err(|_| ErrorCode::BadRequest)?,
            u32::try_from(int("state_epoch")?).map_err(|_| ErrorCode::BadRequest)?,
        ),
    ))
}

pub fn encode_error(code: ErrorCode, generations: Generations) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"t\":\"err\",\"code\":\"{}\",\"screen_id\":{},\"topology_gen\":{},\"viewport_gen\":{},\"layout_gen\":{},\"state_epoch\":{}}}",
        code.as_str(),
        generations.screen_id,
        generations.topology_gen,
        generations.viewport_gen,
        generations.layout_gen,
        generations.state_epoch
    );
    out
}

pub fn encode_detach(screen_id: u8, topology_gen: u32, reason: &str) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"t\":\"detach\",\"screen_id\":{screen_id},\"topology_gen\":{topology_gen},\"reason\":\"{reason}\"}}"
    );
    out
}

/// What the device advertises and the client accepts; only the intersection is used.
pub const fn negotiate(device: u32, client: u32) -> u32 {
    device & client
}

/// Decodes the binary input payload `[id u8][seq u32 LE][x i16 LE][y i16 LE][phase u8]`.
pub fn decode_pointer_payload(payload: &[u8]) -> Option<PointerInput> {
    let bytes = payload.get(..10)?;
    let seq = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    let x = i16::from_le_bytes([bytes[5], bytes[6]]);
    let y = i16::from_le_bytes([bytes[7], bytes[8]]);
    let phase = match bytes[9] {
        0 => PointerPhase::Down,
        1 => PointerPhase::Move,
        2 => PointerPhase::Up,
        3 => PointerPhase::Cancel,
        _ => return None,
    };
    Some(PointerInput {
        id: bytes[0],
        seq,
        x,
        y,
        phase,
    })
}

/// A binary frame header carrying the current screen generations.
pub fn binary_header(kind: FrameKind, seq: u16, generations: Generations) -> Header {
    Header::new(kind, seq, generations)
}

pub fn generations_match(a: &Generations, b: &Generations) -> bool {
    a.screen_id == b.screen_id
        && a.topology_gen == b.topology_gen
        && a.viewport_gen == b.viewport_gen
        && a.layout_gen == b.layout_gen
        && a.state_epoch == b.state_epoch
}

/// What `submit` asks the transport to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submitted<T> {
    Send { seq: u16, frame: T },
    Queued,
}

/// Single-in-flight, latest-wins send window owned by one view. A slow view holds only its
/// own slot: submitting while in flight keeps just the newest frame and counts the replaced
/// pending frame.
#[derive(Clone, Debug)]
pub struct FlowWindow<T> {
    inflight: Option<(u16, T)>,
    pending: Option<T>,
    next_seq: u16,
    acked: u32,
    superseded: u32,
    timed_out: u32,
}

impl<T: Clone> FlowWindow<T> {
    pub const fn new() -> Self {
        Self {
            inflight: None,
            pending: None,
            next_seq: 1,
            acked: 0,
            superseded: 0,
            timed_out: 0,
        }
    }

    pub fn inflight(&self) -> Option<u16> {
        self.inflight.as_ref().map(|(seq, _)| *seq)
    }

    pub fn inflight_frame(&self) -> Option<&T> {
        self.inflight.as_ref().map(|(_, frame)| frame)
    }

    pub fn pending(&self) -> usize {
        usize::from(self.pending.is_some())
    }

    pub const fn acked(&self) -> u32 {
        self.acked
    }

    pub const fn superseded(&self) -> u32 {
        self.superseded
    }

    pub const fn timed_out(&self) -> u32 {
        self.timed_out
    }

    fn next(&mut self) -> u16 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        if self.next_seq == 0 {
            self.next_seq = 1;
        }
        seq
    }

    pub fn submit(&mut self, frame: T) -> Submitted<T> {
        if self.inflight.is_none() {
            let seq = self.next();
            self.inflight = Some((seq, frame.clone()));
            Submitted::Send { seq, frame }
        } else {
            if self.pending.replace(frame).is_some() {
                self.superseded += 1;
            }
            Submitted::Queued
        }
    }

    /// Accepts the ACK for the in-flight sequence and returns the pending frame to send next.
    pub fn ack(&mut self, seq: u16) -> Option<(u16, T)> {
        if self.inflight.as_ref().map(|(at, _)| *at) != Some(seq) {
            return None;
        }
        self.inflight = None;
        self.acked += 1;
        self.pending.take().map(|frame| {
            let next = self.next();
            self.inflight = Some((next, frame.clone()));
            (next, frame)
        })
    }

    /// Retransmits the same in-flight frame under a fresh sequence. A pending frame waits for
    /// the acknowledged baseline it was computed against, so deltas never skip an unacknowledged
    /// frame.
    pub fn timeout(&mut self, seq: u16) -> Option<(u16, T)> {
        let (at, frame) = self.inflight.as_ref()?;
        if *at != seq {
            return None;
        }
        self.timed_out += 1;
        let frame = frame.clone();
        let next = self.next();
        self.inflight = Some((next, frame.clone()));
        Some((next, frame))
    }
}

impl<T: Clone> Default for FlowWindow<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_round_trips_key_screen_caps_and_rejects_missing_keys() {
        let hello = Hello {
            screen_id: 2,
            key: String::from("ABCD2345"),
            capabilities: CAP_SCENE,
            mirror: None,
        };
        let text = encode_hello(&hello);
        assert_eq!(parse_hello(&text), Ok(hello.clone()));
        assert_eq!(parse_hello("not json"), Err(ErrorCode::BadRequest));
        assert_eq!(
            parse_hello(r#"{"t":"hello","version":2,"screen_id":2,"caps":0}"#),
            Err(ErrorCode::Unauthorized)
        );
        assert_eq!(
            parse_hello(r#"{"t":"hello","screen_id":2,"key":"ABCD2345","caps":0}"#),
            Err(ErrorCode::Version)
        );
        let old_version = text.replace("\"version\":2", "\"version\":1");
        assert_eq!(parse_hello(&old_version), Err(ErrorCode::Version));
        let wrong_t = text.replace("hello", "other");
        assert_eq!(parse_hello(&wrong_t), Err(ErrorCode::BadRequest));
        let with_mirror = Hello {
            mirror: Some(MirrorConfig {
                quality: 80,
                max_fps: 12,
            }),
            ..hello
        };
        let mirrored = encode_hello(&with_mirror);
        assert!(mirrored.contains("\"mirror_quality\":80,\"mirror_fps\":12"));
        assert_eq!(parse_hello(&mirrored), Ok(with_mirror));
        assert_eq!(
            parse_hello(&mirrored.replace(",\"mirror_fps\":12", "")),
            Err(ErrorCode::BadRequest)
        );
    }

    #[test]
    fn ready_advertises_the_physical_buttons_the_board_reported() {
        let ready = Ready {
            screen_id: 1,
            generations: Generations::new(1, 2, 3, 4, 5),
            capabilities: CAP_RAW565,
            session: 9,
            buttons: alloc::vec![
                iot_core::drivers::input::ButtonInfo {
                    id: 0,
                    label: "Boot",
                },
                iot_core::drivers::input::ButtonInfo {
                    id: 2,
                    label: "Key B",
                },
            ],
            mirror: Some(MirrorConfig {
                quality: 70,
                max_fps: 20,
            }),
        };
        let text = encode_ready(&ready);
        assert!(
            text.contains(
                "\"buttons\":[{\"id\":0,\"label\":\"Boot\"},{\"id\":2,\"label\":\"Key B\"}]"
            ),
            "{text}"
        );
        assert!(text.contains(",\"mirror_quality\":70,\"mirror_fps\":20}"));
        let legacy = encode_ready(&Ready {
            mirror: None,
            ..ready
        });
        assert!(!legacy.contains("mirror_quality"));
    }

    #[test]
    fn mirror_config_round_trips_and_clamps_to_device_bounds() {
        let config = MirrorConfig {
            quality: 80,
            max_fps: 12,
        };
        assert_eq!(parse_config(&encode_config(&config)), Ok(config));
        assert_eq!(
            parse_config(r#"{"t":"config","quality":255,"max_fps":0}"#),
            Ok(MirrorConfig {
                quality: 255,
                max_fps: 0
            })
        );
        assert_eq!(
            MirrorConfig {
                quality: 255,
                max_fps: 0
            }
            .clamped(),
            MirrorConfig {
                quality: MIRROR_MAX_QUALITY,
                max_fps: MIRROR_MIN_FPS,
            }
        );
        assert_eq!(
            MirrorConfig {
                quality: 0,
                max_fps: 255
            }
            .clamped(),
            MirrorConfig {
                quality: MIRROR_MIN_QUALITY,
                max_fps: MIRROR_MAX_FPS,
            }
        );
        assert_eq!(
            parse_config(r#"{"t":"config","quality":-1,"max_fps":5}"#),
            Err(ErrorCode::BadRequest)
        );
        assert_eq!(
            parse_config(r#"{"t":"config","quality":256,"max_fps":5}"#),
            Err(ErrorCode::BadRequest)
        );
        assert_eq!(
            parse_config(r#"{"t":"config","quality":5}"#),
            Err(ErrorCode::BadRequest)
        );
    }

    #[test]
    fn ack_and_error_messages_keep_generations() {
        let gens = Generations::new(0, 7, 8, 9, 10);
        assert_eq!(parse_ack(&encode_ack(42, gens)), Ok((42, gens)));
        let error = encode_error(ErrorCode::Stale, gens);
        assert!(error.contains("\"code\":\"stale\""));
        assert!(error.contains("\"viewport_gen\":8"));
        assert!(encode_detach(3, 12, "removed").contains("\"reason\":\"removed\""));
    }

    #[test]
    fn capabilities_are_the_intersection() {
        assert_eq!(negotiate(CAP_SCENE | CAP_SEMANTIC, CAP_SCENE), CAP_SCENE);
        assert_eq!(
            negotiate(CAP_SEMANTIC | CAP_SEMANTIC_DELTA, CAP_SEMANTIC),
            CAP_SEMANTIC
        );
        assert_eq!(
            negotiate(CAP_SCENE | CAP_SCENE_TILES, CAP_SCENE | CAP_SCENE_TILES),
            CAP_SCENE | CAP_SCENE_TILES
        );
        let header = binary_header(FrameKind::Patch, 9, Generations::new(0, 1, 2, 3, 4));
        let bytes = header.encode_frame(b"x");
        assert_eq!(bytes.len(), HEADER_BYTES + 1);
        assert_eq!(Header::decode(&bytes), Some(header));
    }

    #[test]
    fn a_send_window_keeps_one_inflight_and_supersedes_pending() {
        let mut window = FlowWindow::<u32>::new();
        assert_eq!(window.submit(1), Submitted::Send { seq: 1, frame: 1 });
        assert_eq!(window.submit(2), Submitted::Queued);
        assert_eq!(window.submit(3), Submitted::Queued);
        assert_eq!(window.superseded(), 1, "frame 2 was replaced by 3");
        assert_eq!(window.ack(9), None, "wrong seq does not complete");
        assert_eq!(window.ack(1), Some((2, 3)));
        assert_eq!(window.inflight(), Some(2));
        // No pending frame: timeout retransmits the same frame under a fresh sequence.
        assert_eq!(window.timeout(2), Some((3, 3)));
        assert_eq!(window.inflight(), Some(3));
        assert_eq!(window.ack(2), None, "timed out sequence is not accepted");
        assert_eq!(window.ack(3), None, "retransmit accepted, nothing pending");
        assert_eq!(window.acked(), 2);
        assert_eq!(window.timed_out(), 1);
        // With a pending frame, timeout retransmits the in-flight frame and keeps the pending
        // one queued for the acknowledged baseline it was built against.
        assert_eq!(window.submit(4), Submitted::Send { seq: 4, frame: 4 });
        assert_eq!(window.submit(5), Submitted::Queued);
        assert_eq!(window.timeout(4), Some((5, 4)));
        assert_eq!(window.ack(5), Some((6, 5)));
        assert_eq!(window.submit(6), Submitted::Queued);
        assert_eq!(window.ack(6), Some((7, 6)));
        assert_eq!(window.ack(7), None);
        assert_eq!(window.superseded(), 1);
    }

    #[test]
    fn pointer_payload_decodes_little_endian_and_rejects_short_or_bad_phase() {
        let mut payload = [0u8; 10];
        payload[0] = 7;
        payload[1..5].copy_from_slice(&9u32.to_le_bytes());
        payload[5..7].copy_from_slice(&(-12i16).to_le_bytes());
        payload[7..9].copy_from_slice(&640i16.to_le_bytes());
        payload[9] = 2;
        assert_eq!(
            decode_pointer_payload(&payload),
            Some(PointerInput {
                id: 7,
                seq: 9,
                x: -12,
                y: 640,
                phase: PointerPhase::Up,
            })
        );
        assert_eq!(decode_pointer_payload(&payload[..9]), None);
        payload[9] = 4;
        assert_eq!(decode_pointer_payload(&payload), None);
    }
}
