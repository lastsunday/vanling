//! Shape 2 (`/ws/mirror`): damage-driven RGB565 mirroring.
//!
//! Small damage travels as RAW RGB565 patches; first, full or large damage travels as a JPEG
//! keyframe capped at 40 KiB. Each viewing session has its own latest-wins ACK window; one
//! encoded frame is shared by every view of the same screen.

use alloc::sync::Arc;
use alloc::vec::Vec;

use iot_core::drivers::media;
use iot_core::drivers::surface::{DamageRect, FrameDamage};

use super::wire::{
    FlowWindow, MIRROR_DEFAULT_QUALITY, MIRROR_MAX_FPS, MIRROR_MAX_QUALITY, MIRROR_MIN_QUALITY,
    MirrorConfig,
};

/// The keyframe ceiling promised by the protocol.
pub const KEYFRAME_MAX_BYTES: usize = 40 * 1_024;
/// Damage whose RAW payload stays at or below this many bytes ships as patches.
pub const RAW_PATCH_MAX_BYTES: usize = 16 * 1_024;
/// Quality step used when the requested keyframe quality exceeds the byte ceiling.
const KEYFRAME_QUALITY_STEP: u8 = 10;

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

/// Encodes a full RGB565 frame as a JPEG keyframe at the requested quality, stepping down
/// until the frame fits [`KEYFRAME_MAX_BYTES`].
pub fn encode_keyframe(
    frame: &[u8],
    width: usize,
    height: usize,
    quality: u8,
    out: &mut [u8],
) -> Option<usize> {
    if width == 0
        || height == 0
        || out.len() < KEYFRAME_MAX_BYTES
        || frame.len() < width.checked_mul(height)?.checked_mul(2)?
    {
        return None;
    }
    let out = &mut out[..KEYFRAME_MAX_BYTES];
    let mut quality = quality.clamp(MIRROR_MIN_QUALITY, MIRROR_MAX_QUALITY);
    loop {
        if let Some(len) = media::encode_jpeg565(frame, width, height, 1, quality, out)
            && len <= KEYFRAME_MAX_BYTES
        {
            return Some(len);
        }
        if quality <= MIRROR_MIN_QUALITY {
            return None;
        }
        quality = quality
            .saturating_sub(KEYFRAME_QUALITY_STEP)
            .max(MIRROR_MIN_QUALITY);
    }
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

struct MirrorView {
    id: u32,
    /// `None` is a legacy view that did not negotiate configuration; it never throttles the
    /// shared encoder and receives no effective-config messages.
    config: Option<MirrorConfig>,
    window: FlowWindow<Arc<MirrorFrame>>,
    /// Damage seen since the last frame queued for this view, including while it was throttled
    /// or waiting on an ACK.
    pending_damage: FrameDamage,
    /// A new or generation-moved view must start from a keyframe baseline.
    needs_keyframe: bool,
}

fn combine_damage(a: FrameDamage, b: FrameDamage) -> FrameDamage {
    if a.is_full() || b.is_full() {
        return FrameDamage::FULL;
    }
    let mut merged = FrameDamage::NONE;
    for rect in a.rects().iter().chain(b.rects()) {
        merged.add(*rect);
        if merged.is_full() {
            break;
        }
    }
    merged
}

/// One screen's shared encoder and its per-view send windows.
pub struct MirrorScreen {
    screen_id: u8,
    views: Vec<MirrorView>,
    encoded: u32,
    last_capture_ms: Option<u64>,
}

impl MirrorScreen {
    pub const fn new(screen_id: u8) -> Self {
        Self {
            screen_id,
            views: Vec::new(),
            encoded: 0,
            last_capture_ms: None,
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
        self.add_view_with_config(id, None)
    }

    pub fn add_view_with_config(&mut self, id: u32, config: Option<MirrorConfig>) -> bool {
        if self.views.iter().any(|view| view.id == id) {
            return false;
        }
        let config = config.map(MirrorConfig::clamped);
        if config.is_some() && !self.views.iter().any(|view| view.config.is_some()) {
            self.last_capture_ms = None;
        }
        self.views.push(MirrorView {
            id,
            config,
            window: FlowWindow::new(),
            pending_damage: FrameDamage::NONE,
            needs_keyframe: true,
        });
        true
    }

    pub fn remove_view(&mut self, id: u32) -> bool {
        let before = self.views.len();
        self.views.retain(|view| view.id != id);
        if self.views.is_empty() || !self.views.iter().any(|view| view.config.is_some()) {
            self.last_capture_ms = None;
        }
        self.views.len() != before
    }

    pub fn has_demand(&self) -> bool {
        !self.views.is_empty()
    }

    /// Effective configuration of the shared encoder: the most conservative requested quality
    /// and frame rate among configured views. Legacy-only screens stay unthrottled.
    pub fn effective_config(&self) -> MirrorConfig {
        let mut quality = MIRROR_MAX_QUALITY;
        let mut max_fps = MIRROR_MAX_FPS;
        let mut configured = false;
        for view in &self.views {
            if let Some(config) = view.config {
                configured = true;
                quality = quality.min(config.quality);
                max_fps = max_fps.min(config.max_fps);
            }
        }
        if configured {
            MirrorConfig { quality, max_fps }
        } else {
            MirrorConfig {
                quality: MIRROR_DEFAULT_QUALITY,
                max_fps: 0,
            }
        }
    }

    pub fn set_view_config(&mut self, view: u32, config: MirrorConfig) -> Option<MirrorConfig> {
        let entry = self.views.iter_mut().find(|entry| entry.id == view)?;
        entry.config?;
        entry.config = Some(config.clamped());
        Some(self.effective_config())
    }

    pub fn configurable_views(&self) -> Vec<u32> {
        self.views
            .iter()
            .filter(|view| view.config.is_some())
            .map(|view| view.id)
            .collect()
    }

    /// Captures one painted frame. Each idle view encodes against its own acknowledged frame
    /// baseline; damage seen while a view is throttled or waiting on an ACK is retained per
    /// view and encoded with the next frame. Zero views or zero views ready costs no encode.
    #[allow(clippy::too_many_arguments)]
    pub fn capture(
        &mut self,
        frame: &[u8],
        width: usize,
        height: usize,
        damage: FrameDamage,
        first: bool,
        now_ms: u64,
        keyframe_buffer: &mut [u8],
    ) -> Vec<(u32, u16, Arc<MirrorFrame>)> {
        if self.views.is_empty() {
            return Vec::new();
        }
        let config = self.effective_config();
        let due = first
            || config.max_fps == 0
            || self.last_capture_ms.is_none_or(|last| {
                now_ms.saturating_sub(last) >= 1_000 / u64::from(config.max_fps)
            });
        for view in &mut self.views {
            if first {
                view.needs_keyframe = true;
            }
            view.pending_damage = combine_damage(view.pending_damage, damage);
        }
        if !due {
            return Vec::new();
        }
        let mut groups: Vec<(bool, FrameDamage, Vec<usize>)> = Vec::new();
        for (index, view) in self.views.iter().enumerate() {
            if view.window.inflight().is_some() {
                continue;
            }
            if !view.needs_keyframe
                && !view.pending_damage.is_full()
                && view.pending_damage.rects().is_empty()
            {
                continue;
            }
            let key = (view.needs_keyframe, view.pending_damage);
            if let Some(group) = groups
                .iter_mut()
                .find(|group| group.0 == key.0 && group.1 == key.1)
            {
                group.2.push(index);
            } else {
                groups.push((key.0, key.1, alloc::vec![index]));
            }
        }
        let mut outgoing = Vec::new();
        let mut encoded_any = false;
        for (needs_keyframe, damage, indices) in groups {
            let encoded = match plan(damage, needs_keyframe) {
                MirrorPlan::Keyframe => {
                    let Some(len) =
                        encode_keyframe(frame, width, height, config.quality, keyframe_buffer)
                    else {
                        continue;
                    };
                    Arc::new(MirrorFrame {
                        kind: MirrorKind::Keyframe,
                        bytes: keyframe_buffer[..len].to_vec(),
                    })
                }
                MirrorPlan::Raw(rects) => {
                    let Some(bytes) = encode_raw(frame, width, height, &rects) else {
                        continue;
                    };
                    Arc::new(MirrorFrame {
                        kind: MirrorKind::Raw,
                        bytes,
                    })
                }
            };
            self.encoded += 1;
            encoded_any = true;
            for index in indices {
                let view = &mut self.views[index];
                let Some(seq) = view
                    .window
                    .inflight()
                    .is_none()
                    .then(|| view.window.submit(Arc::clone(&encoded)))
                    .and_then(|submitted| match submitted {
                        super::wire::Submitted::Send { seq, .. } => Some(seq),
                        super::wire::Submitted::Queued => None,
                    })
                else {
                    continue;
                };
                view.pending_damage = FrameDamage::NONE;
                view.needs_keyframe = false;
                outgoing.push((view.id, seq, Arc::clone(&encoded)));
            }
        }
        if encoded_any {
            self.last_capture_ms = Some(now_ms);
        }
        outgoing
    }

    pub fn ack(&mut self, view: u32, seq: u16) -> Option<(u16, Arc<MirrorFrame>)> {
        self.views
            .iter_mut()
            .find(|entry| entry.id == view)
            .and_then(|entry| entry.window.ack(seq))
    }

    pub fn timeout(&mut self, view: u32, seq: u16) -> Option<(u16, Arc<MirrorFrame>)> {
        self.views
            .iter_mut()
            .find(|entry| entry.id == view)
            .and_then(|entry| entry.window.timeout(seq))
    }

    pub fn flow(&self, view: u32) -> Option<&FlowWindow<Arc<MirrorFrame>>> {
        self.views
            .iter()
            .find(|entry| entry.id == view)
            .map(|entry| &entry.window)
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
        let sent = screen.capture(&pixels, width, height, FrameDamage::FULL, true, 0, &mut out);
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
        let first = screen.capture(&pixels, width, height, FrameDamage::FULL, true, 0, &mut out);
        assert_eq!(first[0].2.kind, MirrorKind::Keyframe);
        assert_eq!(screen.encoded(), 1);
        let _ = screen.ack(1, first[0].1);
        let next = screen.capture(&pixels, width, height, small, false, 0, &mut out);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].2.kind, MirrorKind::Raw);
        assert_eq!(screen.encoded(), 2);
        let _ = screen.ack(1, next[0].1);
        let large_frame = screen.capture(&pixels, width, height, large, false, 0, &mut out);
        assert_eq!(large_frame[0].2.kind, MirrorKind::Keyframe);
    }

    #[test]
    fn per_view_baselines_accumulate_damage_and_timeouts_retransmit() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 3);
        let mut screen = MirrorScreen::new(0);
        assert!(screen.add_view(1));
        assert!(screen.add_view(2));
        let mut out = [0u8; KEYFRAME_MAX_BYTES];
        let first = screen.capture(&pixels, width, height, FrameDamage::FULL, true, 0, &mut out);
        assert_eq!(first.len(), 2, "both views get the shared encoded frame");
        assert!(Arc::ptr_eq(&first[0].2, &first[1].2), "encoded once");

        // While both views wait for ACK, damage accumulates per view and costs no encode.
        let rect_a = damage(&[(4, 4, 8, 6)]);
        let rect_b = damage(&[(40, 30, 8, 6)]);
        assert!(
            screen
                .capture(&pixels, width, height, rect_a, false, 0, &mut out)
                .is_empty()
        );
        assert!(
            screen
                .capture(&pixels, width, height, rect_b, false, 0, &mut out)
                .is_empty()
        );
        assert_eq!(screen.encoded(), 1);

        // ACK view 1 only: it becomes ready; the next capture sends accumulated damage once.
        assert!(screen.ack(1, first[0].1).is_none());
        let sent = screen.capture(
            &pixels,
            width,
            height,
            FrameDamage::NONE,
            false,
            0,
            &mut out,
        );
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, 1);
        assert_eq!(sent[0].2.kind, MirrorKind::Raw);
        let mut target = vec![0u8; width * height * 2];
        apply_raw(&mut target, width, height, &sent[0].2.bytes).expect("raw");
        for rect in [DamageRect::new(4, 4, 8, 6), DamageRect::new(40, 30, 8, 6)] {
            let value = &pixels[(usize::from(rect.y) * width + usize::from(rect.x)) * 2..][..2];
            let at = (usize::from(rect.y) * width + usize::from(rect.x)) * 2;
            assert_eq!(&target[at..at + 2], value);
        }
        assert_eq!(screen.flow(2).unwrap().inflight(), Some(first[1].1));
        assert_eq!(screen.encoded(), 2);

        // Timeout retransmits the in-flight frame under a fresh sequence for view 2 only.
        let resent = screen.timeout(2, first[1].1).expect("retransmit");
        assert_eq!(resent.0, first[1].1 + 1);
        assert!(Arc::ptr_eq(&resent.1, &first[1].2), "same encoded frame");
        assert_eq!(screen.flow(2).unwrap().timed_out(), 1);
        // Pending damage stays queued behind view 2's unacknowledged keyframe.
        assert!(
            screen
                .capture(&pixels, width, height, rect_a, false, 0, &mut out)
                .is_empty()
        );
        assert!(screen.ack(2, resent.0).is_none());
        let next = screen.capture(
            &pixels,
            width,
            height,
            FrameDamage::NONE,
            false,
            0,
            &mut out,
        );
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].0, 2);
        assert_eq!(next[0].2.kind, MirrorKind::Raw);
    }

    #[test]
    fn configured_views_clamp_share_conservative_config_and_legacy_stays_unthrottled() {
        let mut screen = MirrorScreen::new(0);
        assert!(screen.add_view(1));
        assert_eq!(
            screen.effective_config(),
            MirrorConfig {
                quality: MIRROR_DEFAULT_QUALITY,
                max_fps: 0,
            }
        );
        assert!(screen.add_view_with_config(
            2,
            Some(MirrorConfig {
                quality: 200,
                max_fps: 0
            })
        ));
        assert_eq!(
            screen.effective_config(),
            MirrorConfig {
                quality: MIRROR_MAX_QUALITY,
                max_fps: 1,
            }
        );
        assert!(screen.add_view_with_config(
            3,
            Some(MirrorConfig {
                quality: 50,
                max_fps: 20
            })
        ));
        assert_eq!(
            screen.effective_config(),
            MirrorConfig {
                quality: 50,
                max_fps: 1,
            }
        );
        assert_eq!(
            screen.set_view_config(
                2,
                MirrorConfig {
                    quality: 80,
                    max_fps: 10
                }
            ),
            Some(MirrorConfig {
                quality: 50,
                max_fps: 10,
            })
        );
        assert_eq!(screen.set_view_config(1, MirrorConfig::DEFAULT), None);
        assert_eq!(screen.configurable_views(), alloc::vec![2, 3]);
        assert!(screen.remove_view(2));
        assert!(screen.remove_view(3));
        assert_eq!(
            screen.effective_config(),
            MirrorConfig {
                quality: MIRROR_DEFAULT_QUALITY,
                max_fps: 0,
            }
        );
    }

    #[test]
    fn throttled_configured_capture_accumulates_skipped_damage_until_the_next_slot() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 5);
        let mut screen = MirrorScreen::new(0);
        assert!(screen.add_view_with_config(
            1,
            Some(MirrorConfig {
                quality: 60,
                max_fps: 10,
            })
        ));
        let mut out = [0u8; KEYFRAME_MAX_BYTES];
        let first = screen.capture(
            &pixels,
            width,
            height,
            FrameDamage::FULL,
            true,
            1_000,
            &mut out,
        );
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].2.kind, MirrorKind::Keyframe);
        assert!(!first[0].2.bytes.is_empty());
        assert!(screen.ack(1, first[0].1).is_none());
        assert_eq!(screen.flow(1).unwrap().inflight(), None);

        let first_rect = damage(&[(12, 20, 8, 4)]);
        let second_rect = damage(&[(100, 80, 8, 4)]);
        assert!(
            screen
                .capture(&pixels, width, height, first_rect, false, 1_050, &mut out)
                .is_empty(),
            "50 ms is inside the 100 ms interval"
        );
        assert!(screen.flow(1).unwrap().pending() == 0);
        assert_eq!(screen.encoded(), 1);
        assert!(
            screen
                .capture(&pixels, width, height, second_rect, false, 1_099, &mut out)
                .is_empty()
        );
        let sent = screen.capture(&pixels, width, height, second_rect, false, 1_100, &mut out);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].2.kind, MirrorKind::Raw);
        let mut target = vec![0u8; width * height * 2];
        apply_raw(&mut target, width, height, &sent[0].2.bytes).expect("raw patch");
        let check = |x: usize, y: usize| {
            for dy in 0..4 {
                for dx in 0..8 {
                    let at = ((y + dy) * width + x + dx) * 2;
                    assert_eq!(&target[at..at + 2], &pixels[at..at + 2]);
                }
            }
        };
        check(12, 20);
        check(100, 80);
        assert_eq!(screen.encoded(), 2);
    }

    #[test]
    fn keyframe_quality_honours_requested_quality_and_the_byte_ceiling() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 6);
        let mut low = vec![0u8; KEYFRAME_MAX_BYTES];
        let mut high = vec![0u8; KEYFRAME_MAX_BYTES];
        let low_len = encode_keyframe(&pixels, width, height, 20, &mut low).expect("low");
        let high_len = encode_keyframe(&pixels, width, height, 90, &mut high).expect("high");
        assert!(high_len > low_len, "quality raises keyframe bytes");
        assert!(high_len <= KEYFRAME_MAX_BYTES);
        assert_eq!(&high[..2], &[0xff, 0xd8]);
    }

    #[test]
    fn no_view_means_no_encode_and_removing_the_last_view_stops_capture() {
        let (width, height) = (320usize, 240usize);
        let pixels = frame(width, height, 4);
        let mut screen = MirrorScreen::new(0);
        let mut out = [0u8; KEYFRAME_MAX_BYTES];
        assert!(
            screen
                .capture(&pixels, width, height, FrameDamage::FULL, true, 0, &mut out)
                .is_empty()
        );
        assert_eq!(screen.encoded(), 0);
        assert!(screen.add_view(7));
        assert!(screen.has_demand());
        assert_eq!(
            screen
                .capture(&pixels, width, height, FrameDamage::FULL, true, 0, &mut out)
                .len(),
            1
        );
        assert_eq!(screen.encoded(), 1);
        assert!(screen.remove_view(7));
        assert!(!screen.has_demand());
        assert!(
            screen
                .capture(&pixels, width, height, FrameDamage::FULL, true, 0, &mut out)
                .is_empty()
        );
        assert_eq!(screen.encoded(), 1);
    }
}
