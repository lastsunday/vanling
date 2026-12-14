//! The live lanes: microphone, speaker and the two camera directions cross between the board's
//! tasks and the network without a lock. Each lane has one writer and one reader; a read that
//! races a write is detected by a sequence counter and dropped rather than delivered torn.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};

/// 192 ms of 16 kHz mono samples: a video write can hold the network loop for most of a TLS
/// round, so the lane has to outlast several 25 ms ticks. Sized against the S3's static
/// budget — these lanes are `.bss`, and the main stack is what pays for them.
pub const MIC_SAMPLES: usize = 3_072;
/// 128 ms of 8 kHz μ-law: five network ticks, enough to bridge a Wi-Fi stall while the
/// browser's own ring absorbs the jitter either side.
pub const SPEAKER_BYTES: usize = 2_048;
/// The video lane's picture: 80 x 60 at four bits per pixel.
pub const VIDEO_WIDTH: usize = 80;
pub const VIDEO_HEIGHT: usize = 60;
pub const VIDEO_BYTES: usize = VIDEO_WIDTH * VIDEO_HEIGHT / 2;

/// A single-producer, single-consumer lane of fixed-size items.
pub struct Lane<T: Copy, const N: usize> {
    buf: UnsafeCell<[T; N]>,
    /// Total items ever pushed; the reader keeps its own cursor. Wrapping is intentional:
    /// at 16 kHz a `u32` turns over in days, and every comparison below is modulo 2^32.
    head: AtomicU32,
    /// Odd while a push is in flight.
    seq: AtomicU32,
    dropped: AtomicU32,
}

// SAFETY: one writer and one reader, and both sides use `seq` to detect a torn copy.
unsafe impl<T: Copy, const N: usize> Sync for Lane<T, N> {}

impl<T: Copy, const N: usize> Lane<T, N> {
    pub const fn new(zero: T) -> Self {
        Self {
            buf: UnsafeCell::new([zero; N]),
            head: AtomicU32::new(0),
            seq: AtomicU32::new(0),
            dropped: AtomicU32::new(0),
        }
    }

    pub fn push(&self, items: &[T]) {
        if items.is_empty() {
            return;
        }
        self.seq.fetch_add(1, Ordering::Acquire);
        let at = self.head.load(Ordering::Relaxed);
        // SAFETY: the odd `seq` keeps readers out for the duration of the copy.
        let buf = unsafe { &mut *self.buf.get() };
        for (index, item) in items.iter().enumerate() {
            buf[at.wrapping_add(index as u32) as usize % N] = *item;
        }
        self.head
            .store(at.wrapping_add(items.len() as u32), Ordering::Release);
        self.seq.fetch_add(1, Ordering::Release);
    }

    /// Copies what arrived since `last`, dropping the oldest items when the reader fell more
    /// than a lane behind.
    pub fn take(&self, out: &mut [T], last: &mut u32) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let behind = head.wrapping_sub(*last);
        let count = behind.min(out.len() as u32).min(N as u32) as usize;
        if count == 0 {
            return 0;
        }
        if behind > out.len() as u32 {
            // The reader was too slow; say so and move on from the newest items.
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        let start = head.wrapping_sub(count as u32);
        let seq = self.seq.load(Ordering::Acquire);
        if seq & 1 == 1 {
            return 0;
        }
        // SAFETY: the copy is checked against `seq` afterwards; a racing push makes it torn
        // and the copy is discarded.
        let buf = unsafe { &*self.buf.get() };
        for (index, item) in out[..count].iter_mut().enumerate() {
            *item = buf[start.wrapping_add(index as u32) as usize % N];
        }
        if self.seq.load(Ordering::Acquire) != seq {
            return 0;
        }
        *last = head;
        count
    }

    pub fn behind(&self, last: u32) -> usize {
        self.head.load(Ordering::Acquire).wrapping_sub(last) as usize
    }

    pub fn dropped(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed)
    }

    pub fn clear(&self, last: &mut u32) {
        *last = self.head.load(Ordering::Acquire);
    }
}

/// One whole picture, replaced whole: the reader either gets the frame it saw or none.
pub struct Frame<const N: usize> {
    buf: UnsafeCell<[u8; N]>,
    seq: AtomicU32,
    len: AtomicUsize,
    generation: AtomicU32,
}

// SAFETY: one writer and one reader, and both sides use `seq` to detect a torn copy.
unsafe impl<const N: usize> Sync for Frame<N> {}

impl<const N: usize> Default for Frame<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Frame<N> {
    pub const fn new() -> Self {
        Self {
            buf: UnsafeCell::new([0; N]),
            seq: AtomicU32::new(0),
            len: AtomicUsize::new(0),
            generation: AtomicU32::new(0),
        }
    }

    pub fn publish(&self, bytes: &[u8]) {
        let len = bytes.len().min(N);
        self.seq.fetch_add(1, Ordering::Acquire);
        // SAFETY: the odd `seq` keeps readers out for the duration of the copy.
        let buf = unsafe { &mut *self.buf.get() };
        buf[..len].copy_from_slice(&bytes[..len]);
        self.len.store(len, Ordering::Relaxed);
        self.seq.fetch_add(1, Ordering::Release);
        self.generation.fetch_add(1, Ordering::Release);
    }

    /// Copies the newest frame whole; `None` while a publish races the copy or before any.
    pub fn copy(&self, out: &mut [u8]) -> Option<usize> {
        let len = self.len.load(Ordering::Acquire);
        if len == 0 {
            return None;
        }
        let seq = self.seq.load(Ordering::Acquire);
        if seq & 1 == 1 {
            return None;
        }
        let len = len.min(out.len());
        // SAFETY: the copy is checked against `seq` afterwards; a racing publish makes it
        // torn and the copy is discarded.
        let buf = unsafe { &*self.buf.get() };
        out[..len].copy_from_slice(&buf[..len]);
        (self.seq.load(Ordering::Acquire) == seq).then_some(len)
    }

    /// Fills the buffer under the same guard as `publish`; `fill` writes the frame itself.
    pub fn publish_with(&self, fill: impl FnOnce(&mut [u8]) -> Option<usize>) {
        self.seq.fetch_add(1, Ordering::Acquire);
        // SAFETY: the odd `seq` keeps readers out for the duration of the fill.
        let buf = unsafe { &mut *self.buf.get() };
        let len = fill(buf).unwrap_or(0).min(N);
        self.len.store(len, Ordering::Relaxed);
        self.seq.fetch_add(1, Ordering::Release);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn generation(&self) -> u32 {
        self.generation.load(Ordering::Acquire)
    }
}

static MIC: Lane<i16, MIC_SAMPLES> = Lane::new(0);
static SPEAKER: Lane<u8, SPEAKER_BYTES> = Lane::new(0);
static CAMERA: Frame<VIDEO_BYTES> = Frame::new();
static REMOTE: Frame<VIDEO_BYTES> = Frame::new();
/// What the page asked the board to stream, and at what pace.
static WANTED: AtomicU8 = AtomicU8::new(0);
static FRAME_MS: AtomicU32 = AtomicU32::new(250);

pub const WANT_MIC: u8 = 1;
pub const WANT_VIDEO: u8 = 2;
pub const WANT_REMOTE: u8 = 4;

pub fn mic() -> &'static Lane<i16, MIC_SAMPLES> {
    &MIC
}

pub fn speaker() -> &'static Lane<u8, SPEAKER_BYTES> {
    &SPEAKER
}

pub fn camera() -> &'static Frame<VIDEO_BYTES> {
    &CAMERA
}

pub fn remote() -> &'static Frame<VIDEO_BYTES> {
    &REMOTE
}

pub fn wanted() -> u8 {
    WANTED.load(Ordering::Relaxed)
}

pub fn want(bits: u8) {
    WANTED.store(bits, Ordering::Relaxed);
}

pub fn frame_ms() -> u32 {
    FRAME_MS.load(Ordering::Relaxed)
}

pub fn set_frame_ms(ms: u32) {
    FRAME_MS.store(ms.clamp(100, 2_000), Ordering::Relaxed);
}

/// Packs an RGB565 frame down to four bits per pixel, one sample every `step` pixels.
pub fn pack_gray565(
    src: &[u8],
    width: usize,
    height: usize,
    step: usize,
    out: &mut [u8],
) -> Option<usize> {
    let step = step.max(1);
    let out_w = width / step;
    let out_h = height / step;
    let bytes = out_w.div_ceil(2) * out_h;
    if out_w == 0 || out_h == 0 || out.len() < bytes || src.len() < width * height * 2 {
        return None;
    }
    out[..bytes].fill(0);
    for row in 0..out_h {
        for column in 0..out_w {
            let offset = ((row * step) * width + column * step) * 2;
            let pixel = u16::from_le_bytes([src[offset], src[offset + 1]]);
            let r = ((pixel >> 11) & 0x1f) as u32;
            let g = ((pixel >> 5) & 0x3f) as u32;
            let b = (pixel & 0x1f) as u32;
            let r8 = (r << 3) | (r >> 2);
            let g8 = (g << 2) | (g >> 4);
            let b8 = (b << 3) | (b >> 2);
            let gray = ((r8 * 77 + g8 * 150 + b8 * 29) >> 8) as u8;
            let luma = gray >> 4;
            let index = row * out_w + column;
            let slot = &mut out[index / 2];
            *slot |= if index.is_multiple_of(2) {
                luma << 4
            } else {
                luma
            };
        }
    }
    Some(bytes)
}

/// Paints the browser's picture into a panel frame; `false` while a publish races the read.
pub fn blit_remote(dst: &mut [u8], dst_width: usize, dst_height: usize) -> bool {
    let seq = REMOTE.seq.load(Ordering::Acquire);
    if seq & 1 == 1 || REMOTE.len.load(Ordering::Acquire) < VIDEO_BYTES {
        return false;
    }
    // SAFETY: the copy is checked against `seq` afterwards; a racing publish can only tear
    // this frame, which the next one replaces.
    let packed = unsafe { &*REMOTE.buf.get() };
    blit_gray565(packed, dst, dst_width, dst_height);
    REMOTE.seq.load(Ordering::Acquire) == seq
}

/// Blits a packed four-bit picture into an RGB565 frame, pixel for pixel of the output.
fn blit_gray565(packed: &[u8], dst: &mut [u8], dst_width: usize, dst_height: usize) {
    let src_width = VIDEO_WIDTH;
    if packed.len() < VIDEO_BYTES || dst.len() < dst_width * dst_height * 2 {
        return;
    }
    for y in 0..dst_height {
        let src_row = y * VIDEO_HEIGHT / dst_height;
        for x in 0..dst_width {
            let src_column = x * src_width / dst_width;
            let index = src_row * src_width + src_column;
            let shift = if index.is_multiple_of(2) { 4 } else { 0 };
            let nibble = (packed[index / 2] >> shift) & 0x0f;
            let value = u32::from(nibble) * 0x11;
            let pixel = ((value >> 3) << 11) | ((value >> 2) << 5) | (value >> 3);
            let offset = (y * dst_width + x) * 2;
            dst[offset..offset + 2].copy_from_slice(&(pixel as u16).to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lane_hands_over_what_fits_and_drops_the_oldest() {
        let lane: Lane<u8, 8> = Lane::new(0);
        lane.push(&[1, 2, 3]);
        let mut out = [0u8; 4];
        let mut last = 0;
        assert_eq!(lane.take(&mut out, &mut last), 3);
        assert_eq!(&out[..3], &[1, 2, 3]);
        lane.push(&[4, 5, 6, 7, 8, 9, 10, 11, 12]);
        assert_eq!(lane.take(&mut out, &mut last), 4);
        assert_eq!(&out[..4], &[9, 10, 11, 12]);
        assert!(lane.dropped() > 0);
    }

    #[test]
    fn a_frame_publish_is_whole_or_absent() {
        let frame: Frame<8> = Frame::new();
        let mut out = [0u8; 8];
        assert!(frame.copy(&mut out).is_none());
        frame.publish(&[1, 2, 3]);
        assert_eq!(frame.copy(&mut out), Some(3));
        assert_eq!(&out[..3], &[1, 2, 3]);
    }

    #[test]
    fn a_black_picture_packs_to_zero_nibbles() {
        let src = [0u8; 8 * 4 * 2];
        let mut out = [0xffu8; 8];
        let bytes = pack_gray565(&src, 8, 4, 2, &mut out).expect("fits");
        assert_eq!(bytes, 2 * 2 / 2 * 2);
        assert!(out[..bytes].iter().all(|byte| *byte == 0));
    }
}
