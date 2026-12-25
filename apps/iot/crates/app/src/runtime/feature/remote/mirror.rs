//! Shape 2 (`remote-mirror`, `/ws/mirror`): damage-driven RGB565 mirroring.
//!
//! Small damage travels as RAW RGB565 patches; first, full or large damage travels as a JPEG
//! keyframe capped at 40 KiB. Each viewing session has its own latest-wins ACK window; one
//! encoded frame is shared by every view of the same screen.

use alloc::sync::Arc;
use alloc::vec::Vec;

use iot_core::drivers::media;
use iot_core::drivers::surface::{DamageRect, FrameDamage};

use super::wire::{FlowWindow, Submitted};

/// The keyframe ceiling promised by the protocol.
pub const KEYFRAME_MAX_BYTES: usize = 40 * 1_024;
/// Damage whose RAW payload stays at or below this many bytes ships as patches.
pub const RAW_PATCH_MAX_BYTES: usize = 16 * 1_024;
/// Qualities tried in order until the keyframe fits the ceiling.
const KEYFRAME_QUALITIES: [u8; 4] = [65, 55, 45, 35];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorKind {
    Keyframe,
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirrorFrame {
    pub kind: MirrorKind,
    pub bytes: Vec<u8>,
}

impl MirrorFrame {
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MirrorPlan {
    Keyframe,
    Raw(Vec<DamageRect>),
}

/// Chooses RAW patches only for small non-full damage; everything else is a keyframe.
pub fn plan(damage: FrameDamage, first: bool) -> MirrorPlan {
    if first || damage.is_full() {
        return MirrorPlan::Keyframe;
    }
    let rects = damage.rects();
    let bytes: usize = rects
        .iter()
        .map(|rect| usize::from(rect.w) * usize::from(rect.h) * 2)
        .sum();
    if rects.is_empty() || bytes > RAW_PATCH_MAX_BYTES {
        MirrorPlan::Keyframe
    } else {
        MirrorPlan::Raw(rects.to_vec())
    }
}

/// Encodes a full RGB565 frame as a JPEG keyframe at quality 65 (or a lower quality when
/// needed to stay within [`KEYFRAME_MAX_BYTES`]).
pub fn encode_keyframe(frame: &[u8], width: usize, height: usize, out: &mut [u8]) -> Option<usize> {
    if width == 0
        || height == 0
        || out.len() < KEYFRAME_MAX_BYTES
        || frame.len() < width.checked_mul(height)?.checked_mul(2)?
    {
        return None;
    }
    let out = &mut out[..KEYFRAME_MAX_BYTES];
    for quality in KEYFRAME_QUALITIES {
        if let Some(len) = media::encode_jpeg565(frame, width, height, 1, quality, out)
            && len <= KEYFRAME_MAX_BYTES
        {
            return Some(len);
        }
    }
    None
}

/// Packs each damaged rectangle as `[x,y,w,h]` u16 LE followed by its RGB565 rows.
pub fn encode_raw(
    frame: &[u8],
    width: usize,
    height: usize,
    rects: &[DamageRect],
) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || frame.len() < width.checked_mul(height)?.checked_mul(2)? {
        return None;
    }
    let stride = width * 2;
    let mut out = Vec::new();
    out.extend_from_slice(b"MRW1");
    out.push(u8::try_from(rects.len()).ok()?);
    for rect in rects {
        let (x, y) = (usize::from(rect.x), usize::from(rect.y));
        let (w, h) = (usize::from(rect.w), usize::from(rect.h));
        if x + w > width || y + h > height || w == 0 || h == 0 {
            return None;
        }
        for value in [rect.x, rect.y, rect.w, rect.h] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for row in y..y + h {
            let start = row * stride + x * 2;
            out.extend_from_slice(&frame[start..start + w * 2]);
        }
    }
    Some(out)
}

/// Applies a RAW patch payload to a target frame, used by host simulations and reconciliation.
pub fn apply_raw(target: &mut [u8], width: usize, height: usize, encoded: &[u8]) -> Option<()> {
    if encoded.get(..4)? != b"MRW1" || target.len() < width * height * 2 {
        return None;
    }
    let count = usize::from(*encoded.get(4)?);
    let mut at = 5usize;
    let stride = width * 2;
    for _ in 0..count {
        let mut rect = [0u16; 4];
        for slot in &mut rect {
            let bytes = encoded.get(at..at + 2)?;
            *slot = u16::from_le_bytes([bytes[0], bytes[1]]);
            at += 2;
        }
        let (x, y, w, h) = (
            usize::from(rect[0]),
            usize::from(rect[1]),
            usize::from(rect[2]),
            usize::from(rect[3]),
        );
        if x + w > width || y + h > height {
            return None;
        }
        for row in y..y + h {
            let src = encoded.get(at..at + w * 2)?;
            at += w * 2;
            let dst = row * stride + x * 2;
            target[dst..dst + w * 2].copy_from_slice(src);
        }
    }
    (at == encoded.len()).then_some(())
}

/// One screen's shared encoder and its per-view send windows.
pub struct MirrorScreen {
    screen_id: u8,
    views: Vec<(u32, FlowWindow<Arc<MirrorFrame>>)>,
    encoded: u32,
}

impl MirrorScreen {
    pub const fn new(screen_id: u8) -> Self {
        Self {
            screen_id,
            views: Vec::new(),
            encoded: 0,
        }
    }

    pub const fn screen_id(&self) -> u8 {
        self.screen_id
    }

    pub const fn encoded(&self) -> u32 {
        self.encoded
    }

    pub fn views(&self) -> usize {
        self.views.len()
    }

    pub fn add_view(&mut self, id: u32) -> bool {
        if self.views.iter().any(|(known, _)| *known == id) {
            return false;
        }
        self.views.push((id, FlowWindow::new()));
        true
    }

    pub fn remove_view(&mut self, id: u32) -> bool {
        let before = self.views.len();
        self.views.retain(|(known, _)| *known != id);
        self.views.len() != before
    }

    pub fn has_demand(&self) -> bool {
        !self.views.is_empty()
    }

    /// Captures one painted frame. Returns the frames to ship to views that are not already
    /// waiting on an ACK; zero views or an empty damage set costs no encode.
    pub fn capture(
        &mut self,
        frame: &[u8],
        width: usize,
        height: usize,
        damage: FrameDamage,
        first: bool,
        keyframe_buffer: &mut [u8],
    ) -> Vec<(u32, u16, Arc<MirrorFrame>)> {
        if self.views.is_empty() {
            return Vec::new();
        }
        let encoded = match plan(damage, first) {
            MirrorPlan::Keyframe => {
                let Some(len) = encode_keyframe(frame, width, height, keyframe_buffer) else {
                    return Vec::new();
                };
                Arc::new(MirrorFrame {
                    kind: MirrorKind::Keyframe,
                    bytes: keyframe_buffer[..len].to_vec(),
                })
            }
            MirrorPlan::Raw(rects) => {
                let Some(bytes) = encode_raw(frame, width, height, &rects) else {
                    return Vec::new();
                };
                Arc::new(MirrorFrame {
                    kind: MirrorKind::Raw,
                    bytes,
                })
            }
        };
        self.encoded += 1;
        let mut outgoing = Vec::new();
        for (view, window) in &mut self.views {
            if let Submitted::Send { seq, frame } = window.submit(Arc::clone(&encoded)) {
                outgoing.push((*view, seq, frame));
            }
        }
        outgoing
    }

    pub fn ack(&mut self, view: u32, seq: u16) -> Option<(u16, Arc<MirrorFrame>)> {
        self.views
            .iter_mut()
            .find(|(id, _)| *id == view)
            .and_then(|(_, window)| window.ack(seq))
    }

    pub fn timeout(&mut self, view: u32, seq: u16) -> Option<(u16, Arc<MirrorFrame>)> {
        self.views
            .iter_mut()
            .find(|(id, _)| *id == view)
            .and_then(|(_, window)| window.timeout(seq))
    }

    pub fn flow(&self, view: u32) -> Option<&FlowWindow<Arc<MirrorFrame>>> {
        self.views
            .iter()
            .find(|(id, _)| *id == view)
            .map(|(_, window)| window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::light::rgb565;

    fn frame(width: usize, height: usize, seed: u16) -> Vec<u8> {
        let mut out = vec![0u8; width * height * 2];
        for y in 0..height {
            for x in 0..width {
                let value = if (x / 8 + y / 8) % 2 == 0 {
                    rgb565(iot_core::light::Rgb(
                        (x * 7 + usize::from(seed)) as u8,
                        (y * 5) as u8,
                        ((x + y) * 3) as u8,
                    ))
                } else {
                    rgb565(iot_core::light::Rgb(0x20, 0x30, 0x40))
                };
                let at = (y * width + x) * 2;
                out[at..at + 2].copy_from_slice(&value.to_be_bytes());
            }
        }
        out
    }

    fn damage(rects: &[(u16, u16, u16, u16)]) -> FrameDamage {
        let mut damage = FrameDamage::NONE;
        for &(x, y, w, h) in rects {
            damage.add(DamageRect::new(x, y, w, h));
        }
        damage
    }

    #[test]
    fn first_and_full_damage_send_bounded_keyframes() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 1);
        let mut out = [0u8; KEYFRAME_MAX_BYTES];
        assert!(matches!(
            plan(FrameDamage::FULL, true),
            MirrorPlan::Keyframe
        ));
        assert!(matches!(
            plan(damage(&[(0, 0, 10, 10)]), true),
            MirrorPlan::Keyframe
        ));
        assert!(matches!(
            plan(damage(&[(0, 0, 320, 240)]), false),
            MirrorPlan::Keyframe
        ));
        let mut screen = MirrorScreen::new(0);
        assert!(screen.add_view(1));
        let sent = screen.capture(&pixels, width, height, FrameDamage::FULL, true, &mut out);
        assert_eq!(sent.len(), 1);
        let (view, seq, encoded) = &sent[0];
        assert_eq!((*view, *seq), (1, 1));
        assert_eq!(encoded.kind, MirrorKind::Keyframe);
        assert!(encoded.len() <= KEYFRAME_MAX_BYTES);
        assert_eq!(&encoded.bytes[..2], &[0xff, 0xd8], "JPEG SOI");
    }

    #[test]
    fn small_damage_sends_raw_rgb565_patches_and_large_damage_a_keyframe() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 2);
        let small = damage(&[(12, 20, 16, 8)]);
        let MirrorPlan::Raw(rects) = plan(small, false) else {
            panic!("small damage must be raw");
        };
        let encoded = encode_raw(&pixels, width, height, &rects).expect("raw patch");
        assert_eq!(&encoded[..4], b"MRW1");
        assert_eq!(encoded.len(), 5 + 4 * 2 + 16 * 8 * 2);
        let mut target = vec![0u8; width * height * 2];
        apply_raw(&mut target, width, height, &encoded).expect("apply");
        for y in 20..28 {
            for x in 12..28 {
                let at = (y * width + x) * 2;
                assert_eq!(&target[at..at + 2], &pixels[at..at + 2]);
            }
        }
        let large = damage(&[(0, 0, 200, 120)]);
        assert!(matches!(plan(large, false), MirrorPlan::Keyframe));
        let mut screen = MirrorScreen::new(0);
        assert!(screen.add_view(1));
        let mut out = [0u8; KEYFRAME_MAX_BYTES];
        let first = screen.capture(&pixels, width, height, small, false, &mut out);
        assert_eq!(first[0].2.kind, MirrorKind::Raw);
        assert_eq!(screen.encoded(), 1);
        let _ = screen.ack(1, first[0].1);
        let next = screen.capture(&pixels, width, height, small, false, &mut out);
        assert_eq!(next.len(), 1);
        assert_eq!(screen.encoded(), 2);
    }

    #[test]
    fn latest_wins_and_timeouts_stay_per_view() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 3);
        let mut screen = MirrorScreen::new(0);
        assert!(screen.add_view(1));
        assert!(screen.add_view(2));
        let mut out = [0u8; KEYFRAME_MAX_BYTES];
        let first = screen.capture(&pixels, width, height, FrameDamage::FULL, true, &mut out);
        assert_eq!(first.len(), 2, "both views get the shared encoded frame");
        assert!(Arc::ptr_eq(&first[0].2, &first[1].2), "encoded once");
        let first_bytes = first[0].2.len();
        assert_eq!(first_bytes, first[1].2.len());

        // While view 1 waits for its ACK, two more frames queue and only the last survives.
        let second = screen.capture(&pixels, width, height, FrameDamage::FULL, false, &mut out);
        assert!(second.is_empty());
        let third = screen.capture(&pixels, width, height, FrameDamage::FULL, false, &mut out);
        assert!(third.is_empty());
        assert_eq!(screen.flow(1).unwrap().pending(), 1);
        assert_eq!(screen.flow(1).unwrap().superseded(), 1);
        let next = screen.ack(1, first[0].1).expect("pending frame advances");
        assert_eq!(next.0, 2);
        let next2 = screen
            .ack(2, first[1].1)
            .expect("view 2 advances independently");
        assert_eq!(next2.0, 2);
        // Timeout retransmits the in-flight frame under a fresh sequence for view 1 only.
        let resent = screen.timeout(1, 2).expect("retransmit");
        assert_eq!(resent.0, 3);
        assert!(Arc::ptr_eq(&resent.1, &next.1), "same encoded frame");
        assert_eq!(screen.flow(1).unwrap().timed_out(), 1);
        // A new capture while view 1 awaits its retransmit ACK stays latest-wins queued.
        let queued = screen.capture(&pixels, width, height, FrameDamage::FULL, false, &mut out);
        assert!(queued.is_empty());
        assert_eq!(screen.flow(1).unwrap().pending(), 1);
        let advanced = screen
            .ack(1, resent.0)
            .expect("retransmit ACK advances pending");
        assert_eq!(advanced.0, 4);
        assert_eq!(advanced.1.kind, MirrorKind::Keyframe);
    }

    #[test]
    fn no_view_means_no_encode_and_removing_the_last_view_stops_capture() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 4);
        let mut screen = MirrorScreen::new(0);
        let mut out = [0u8; KEYFRAME_MAX_BYTES];
        assert!(
            screen
                .capture(&pixels, width, height, FrameDamage::FULL, true, &mut out)
                .is_empty()
        );
        assert_eq!(screen.encoded(), 0);
        assert!(screen.add_view(7));
        assert!(screen.has_demand());
        assert_eq!(
            screen
                .capture(&pixels, width, height, FrameDamage::FULL, true, &mut out)
                .len(),
            1
        );
        assert_eq!(screen.encoded(), 1);
        assert!(screen.remove_view(7));
        assert!(!screen.has_demand());
        assert!(
            screen
                .capture(&pixels, width, height, FrameDamage::FULL, true, &mut out)
                .is_empty()
        );
        assert_eq!(screen.encoded(), 1);
    }
}
