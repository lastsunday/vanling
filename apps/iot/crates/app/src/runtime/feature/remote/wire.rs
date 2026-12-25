//! Shared stateless framing for the three remote-screen channels: the generation fields,
//! negotiation capabilities, JSON control messages and a bounded latest-wins send window.
//! Each feature owns its sessions, codecs and ACK state around these pieces.

use alloc::string::String;
use core::fmt::Write as _;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    Pointer(PointerInput),
    Focus { tag: u16, focused: bool },
    Ime { bytes: Vec<u8> },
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
pub const CAP_BITMAP_FALLBACK: u32 = 8;
pub const CAP_GLYPH_REF: u32 = 16;
pub const CAP_SEMANTIC: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    BadRequest,
    Unauthorized,
    Stale,
    Unsupported,
    Detached,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadRequest => "bad-request",
            Self::Unauthorized => "unauthorized",
            Self::Stale => "stale",
            Self::Unsupported => "unsupported",
            Self::Detached => "detached",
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub screen_id: u8,
    pub generations: Generations,
    pub capabilities: u32,
    pub session: u32,
}

pub fn encode_hello(hello: &Hello) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "{{\"t\":\"hello\",\"screen_id\":{},\"key\":\"{}\",\"caps\":{}}}",
        hello.screen_id, hello.key, hello.capabilities
    );
    out
}

pub fn parse_hello(text: &str) -> Result<Hello, ErrorCode> {
    let object = Object::parse(text.as_bytes()).ok_or(ErrorCode::BadRequest)?;
    if object.str("t") != Some("hello") {
        return Err(ErrorCode::BadRequest);
    }
    let int = |name: &str| -> Result<u64, ErrorCode> {
        u64::try_from(object.int(name).ok_or(ErrorCode::BadRequest)?)
            .map_err(|_| ErrorCode::BadRequest)
    };
    let screen_id = u8::try_from(int("screen_id")?).map_err(|_| ErrorCode::BadRequest)?;
    let key = String::from(object.str("key").ok_or(ErrorCode::Unauthorized)?);
    let capabilities = u32::try_from(int("caps")?).map_err(|_| ErrorCode::BadRequest)?;
    Ok(Hello {
        screen_id,
        key,
        capabilities,
    })
}

pub fn encode_ready(ready: &Ready) -> String {
    let mut out = String::new();
    let g = ready.generations;
    let _ = write!(
        out,
        "{{\"t\":\"ready\",\"screen_id\":{},\"topology_gen\":{},\"viewport_gen\":{},\"layout_gen\":{},\"state_epoch\":{},\"caps\":{},\"session\":{}}}",
        ready.screen_id,
        g.topology_gen,
        g.viewport_gen,
        g.layout_gen,
        g.state_epoch,
        ready.capabilities,
        ready.session
    );
    out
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

    /// Retransmits a timed-out frame under a fresh sequence. A newer pending frame supersedes the
    /// old one; otherwise the same in-flight frame is sent again so a dropped frame never stalls.
    pub fn timeout(&mut self, seq: u16) -> Option<(u16, T)> {
        let (at, frame) = self.inflight.take()?;
        if at != seq {
            self.inflight = Some((at, frame));
            return None;
        }
        self.timed_out += 1;
        let next_frame = self.pending.take().unwrap_or(frame);
        let next = self.next();
        self.inflight = Some((next, next_frame.clone()));
        Some((next, next_frame))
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
            capabilities: CAP_SCENE | CAP_BITMAP_FALLBACK,
        };
        let text = encode_hello(&hello);
        assert_eq!(parse_hello(&text), Ok(hello));
        assert_eq!(parse_hello("not json"), Err(ErrorCode::BadRequest));
        assert_eq!(
            parse_hello(r#"{"t":"hello","screen_id":2,"caps":0}"#),
            Err(ErrorCode::Unauthorized)
        );
        let wrong_t = text.replace("hello", "other");
        assert_eq!(parse_hello(&wrong_t), Err(ErrorCode::BadRequest));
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
        assert_eq!(
            negotiate(CAP_SCENE | CAP_BITMAP_FALLBACK | CAP_GLYPH_REF, CAP_SCENE),
            CAP_SCENE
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
        // With a pending frame, timeout advances to the newer pending frame.
        assert_eq!(window.submit(4), Submitted::Send { seq: 4, frame: 4 });
        assert_eq!(window.submit(5), Submitted::Queued);
        assert_eq!(window.timeout(4), Some((5, 5)));
        assert_eq!(window.submit(6), Submitted::Queued);
        assert_eq!(window.ack(5), Some((6, 6)));
        assert_eq!(window.submit(7), Submitted::Queued);
        assert_eq!(window.ack(6), Some((7, 7)));
        assert_eq!(window.superseded(), 1);
    }
}
