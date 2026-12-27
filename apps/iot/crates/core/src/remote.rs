//! Remote-screen protocol values shared by the four remote forms: the 24-byte binary frame
//! header and generation fields.
//!
//! The values are protocol data, never page state: each remote feature owns its own channel,
//! session and ACK state around these fields.

use alloc::vec::Vec;

/// Binary frame header length for every new remote channel (`/ws/mirror`, `/semantic`, `/scene`).
pub const HEADER_BYTES: usize = 24;
/// The only protocol version v1 speaks.
pub const PROTOCOL_VERSION: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FrameKind {
    Hello = 1,
    Ready = 2,
    Ack = 3,
    Error = 4,
    Detach = 5,
    Baseline = 6,
    Patch = 7,
    Input = 8,
    Focus = 9,
    Ime = 10,
    Resource = 11,
    Keyframe = 12,
    PatchRaw = 13,
    Capability = 14,
}

impl FrameKind {
    pub const fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            1 => Self::Hello,
            2 => Self::Ready,
            3 => Self::Ack,
            4 => Self::Error,
            5 => Self::Detach,
            6 => Self::Baseline,
            7 => Self::Patch,
            8 => Self::Input,
            9 => Self::Focus,
            10 => Self::Ime,
            11 => Self::Resource,
            12 => Self::Keyframe,
            13 => Self::PatchRaw,
            14 => Self::Capability,
            _ => return None,
        })
    }
}

/// Common generation fields preserved from day one even when v1 enables one screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Generations {
    pub screen_id: u8,
    pub topology_gen: u32,
    pub viewport_gen: u32,
    pub layout_gen: u32,
    pub state_epoch: u32,
}

impl Generations {
    pub const fn new(
        screen_id: u8,
        topology_gen: u32,
        viewport_gen: u32,
        layout_gen: u32,
        state_epoch: u32,
    ) -> Self {
        Self {
            screen_id,
            topology_gen,
            viewport_gen,
            layout_gen,
            state_epoch,
        }
    }
}

/// The binary header every remote frame carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: FrameKind,
    pub flags: u8,
    pub seq: u16,
    pub generations: Generations,
}

impl Header {
    pub const fn new(kind: FrameKind, seq: u16, generations: Generations) -> Self {
        Self {
            kind,
            flags: 0,
            seq,
            generations,
        }
    }

    pub fn encode(self, out: &mut [u8; HEADER_BYTES]) {
        out.fill(0);
        out[0] = PROTOCOL_VERSION;
        out[1] = self.kind as u8;
        out[2] = self.generations.screen_id;
        out[3] = self.flags;
        out[4..6].copy_from_slice(&self.seq.to_le_bytes());
        // [6..8] reserved, stays zero
        out[8..12].copy_from_slice(&self.generations.topology_gen.to_le_bytes());
        out[12..16].copy_from_slice(&self.generations.viewport_gen.to_le_bytes());
        out[16..20].copy_from_slice(&self.generations.layout_gen.to_le_bytes());
        out[20..24].copy_from_slice(&self.generations.state_epoch.to_le_bytes());
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.get(..HEADER_BYTES)?;
        if bytes[0] != PROTOCOL_VERSION {
            return None;
        }
        let kind = FrameKind::from_u8(bytes[1])?;
        let word = |at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        Some(Self {
            kind,
            flags: bytes[3],
            seq: u16::from_le_bytes([bytes[4], bytes[5]]),
            generations: Generations {
                screen_id: bytes[2],
                topology_gen: word(8),
                viewport_gen: word(12),
                layout_gen: word(16),
                state_epoch: word(20),
            },
        })
    }

    pub fn encode_frame(self, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_BYTES + payload.len());
        let mut head = [0u8; HEADER_BYTES];
        self.encode(&mut head);
        out.extend_from_slice(&head);
        out.extend_from_slice(payload);
        out
    }
}

/// The painted RGB565 frame supplied as the real camera image resource for scene views.
#[derive(Clone, Copy)]
pub struct ScenePixels<'a> {
    pub pixels: &'a [u8],
    pub width: usize,
    pub height: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_round_trips_all_reserved_generation_fields() {
        let header = Header {
            kind: FrameKind::Patch,
            flags: 0b101,
            seq: 42,
            generations: Generations::new(3, 7, 8, 9, 10),
        };
        let mut bytes = [0u8; HEADER_BYTES];
        header.encode(&mut bytes);
        assert_eq!(bytes[0], PROTOCOL_VERSION);
        assert_eq!(bytes[1], FrameKind::Patch as u8);
        assert_eq!(bytes[2], 3);
        assert_eq!(bytes[3], 0b101);
        assert_eq!(&bytes[6..8], &[0, 0]);
        assert_eq!(Header::decode(&bytes), Some(header));
        assert_eq!(Header::decode(&bytes[..23]), None);
        bytes[0] = PROTOCOL_VERSION.wrapping_add(1);
        assert_eq!(Header::decode(&bytes), None);
    }

    #[test]
    fn a_frame_is_header_followed_by_payload() {
        let frame =
            Header::new(FrameKind::Baseline, 1, Generations::default()).encode_frame(b"scene");
        assert_eq!(frame.len(), HEADER_BYTES + 5);
        assert_eq!(&frame[HEADER_BYTES..], b"scene");
    }
}
