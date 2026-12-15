//! The live lanes: microphone, speaker and the two camera directions cross between the board's
//! tasks and the network without a lock. Each lane has one writer and one reader; a read that
//! races a write is detected by a sequence counter and dropped rather than delivered torn.

use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};

/// 192 ms of 16 kHz mono samples: a video write can hold the network loop for most of a TLS
/// round, so the lane has to outlast several 25 ms ticks. Sized against the S3's static
/// budget — these lanes are `.bss`, and the main stack is what pays for them.
pub const MIC_SAMPLES: usize = 3_072;
/// One 128 ms network tick of 16 kHz μ-law, so a tick that lands late still has a whole
/// frame to hand over while the browser's own ring absorbs the jitter either side.
pub const SPEAKER_BYTES: usize = 2_048;
/// The browser camera's picture: 80 x 60 at four bits per pixel.
pub const VIDEO_WIDTH: usize = 80;
pub const VIDEO_HEIGHT: usize = 60;
pub const VIDEO_BYTES: usize = VIDEO_WIDTH * VIDEO_HEIGHT / 2;
/// The device camera sends a colour 4:2:2 JPEG of half the panel's window, keeping every
/// [`CAMERA_STEP`]-th pixel of each row and column. `[实测]` one 320x240 gray frame is 16,822 B
/// at quality 40 and did not drain inside the socket's 2 s budget, so the link cannot carry the
/// full window at a pace worth showing (`@/records/iot/https-ws.md`).
pub const CAMERA_WIDTH: usize = 160;
pub const CAMERA_HEIGHT: usize = 120;
pub const CAMERA_STEP: usize = 2;
pub const CAMERA_QUALITY: u8 = 40;
/// The sensor's window is the panel's, and both axes divide by any step this cap allows.
pub const CAMERA_MAX_BYTES: usize = 16 * 1_024;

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

    /// Total items ever pushed: the cursor a reader starts from to skip everything.
    pub fn head(&self) -> u32 {
        self.head.load(Ordering::Acquire)
    }

    pub fn dropped(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// One whole picture, replaced whole: the reader either gets the frame it saw or none. The
/// storage is heap-backed because a camera JPEG is far larger than the main stack's static
/// budget allows (the S3's whole stack wall is 65,328 B).
pub struct Frame {
    buf: UnsafeCell<Vec<u8>>,
    cap: usize,
    seq: AtomicU32,
    len: AtomicUsize,
    generation: AtomicU32,
    /// The generation the reader has handed to the socket. Encoding the next picture while
    /// the last one is still queued costs 89 ms of the only executor for a frame nobody can
    /// send, so the producer waits instead.
    delivered: AtomicU32,
}

// SAFETY: one writer and one reader, and both sides use `seq` to detect a torn copy.
unsafe impl Sync for Frame {}

impl Frame {
    pub const fn new(cap: usize) -> Self {
        Self {
            buf: UnsafeCell::new(Vec::new()),
            cap,
            seq: AtomicU32::new(0),
            len: AtomicUsize::new(0),
            generation: AtomicU32::new(0),
            delivered: AtomicU32::new(0),
        }
    }

    pub fn publish(&self, bytes: &[u8]) {
        let len = bytes.len().min(self.cap);
        self.seq.fetch_add(1, Ordering::Acquire);
        // SAFETY: the odd `seq` keeps readers out for the duration of the copy.
        let buf = unsafe { &mut *self.buf.get() };
        buf.resize(len, 0);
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
        if buf.len() != self.cap {
            buf.resize(self.cap, 0);
        }
        let len = fill(&mut buf[..self.cap]).unwrap_or(0).min(self.cap);
        self.len.store(len, Ordering::Relaxed);
        self.seq.fetch_add(1, Ordering::Release);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn generation(&self) -> u32 {
        self.generation.load(Ordering::Acquire)
    }

    /// Says the newest frame reached the socket, so the producer may encode again.
    pub fn delivered(&self) {
        self.delivered
            .store(self.generation.load(Ordering::Acquire), Ordering::Release);
    }

    /// Whether a published frame has not been handed over yet.
    pub fn waiting(&self) -> bool {
        self.generation.load(Ordering::Acquire) != self.delivered.load(Ordering::Acquire)
    }
}

static MIC: Lane<i16, MIC_SAMPLES> = Lane::new(0);
static SPEAKER: Lane<u8, SPEAKER_BYTES> = Lane::new(0);
static CAMERA: Frame = Frame::new(CAMERA_MAX_BYTES);
static REMOTE: Frame = Frame::new(VIDEO_BYTES);
/// What the page asked the board to stream, and at what pace.
static WANTED: AtomicU8 = AtomicU8::new(0);
static FRAME_MS: AtomicU32 = AtomicU32::new(250);
/// A pause, a seek or a stop: whatever the browser sent and does not want played any more.
/// The lane's cursor belongs to the speaker's reader, so this is how the network side asks it
/// to let go — without it a seek plays out the old position for its whole 128 ms backlog.
static SPEAKER_FLUSH: AtomicBool = AtomicBool::new(false);
/// The head at the moment of that request: bytes pushed afterwards are the new position.
static SPEAKER_CUT: AtomicU32 = AtomicU32::new(0);
/// μ-law bytes the speaker's reader has decoded since boot. Divided by the seconds it took,
/// this is the playback rate: the wire is 16 kHz and each byte is worth 62.5 µs, so a rate of
/// 8,000 B/s means every byte is being played twice.
static SPEAKER_TAKEN: AtomicU32 = AtomicU32::new(0);

pub const WANT_MIC: u8 = 1;
pub const WANT_VIDEO: u8 = 2;
pub const WANT_REMOTE: u8 = 4;

pub fn mic() -> &'static Lane<i16, MIC_SAMPLES> {
    &MIC
}

pub fn speaker() -> &'static Lane<u8, SPEAKER_BYTES> {
    &SPEAKER
}

/// Drops whatever the browser already handed over: a pause, a seek, a stop.
pub fn flush_speaker() {
    SPEAKER_CUT.store(SPEAKER.head(), Ordering::Relaxed);
    SPEAKER_FLUSH.store(true, Ordering::Release);
}

/// The reader's new cursor when a flush was asked for since the last call: everything pushed
/// up to then is skipped, and anything pushed after is the browser's new position.
pub fn take_speaker_flush() -> Option<u32> {
    if !SPEAKER_FLUSH.swap(false, Ordering::AcqRel) {
        return None;
    }
    Some(SPEAKER_CUT.load(Ordering::Acquire))
}

/// Counts bytes the speaker's reader has decoded; see [`SPEAKER_TAKEN`].
pub fn note_speaker_taken(count: u32) {
    SPEAKER_TAKEN.fetch_add(count, Ordering::Relaxed);
}

/// Total μ-law bytes decoded on the speaker lane: sample it twice to read the playback rate.
pub fn speaker_taken() -> u32 {
    SPEAKER_TAKEN.load(Ordering::Relaxed)
}

pub fn camera() -> &'static Frame {
    &CAMERA
}

pub fn remote() -> &'static Frame {
    &REMOTE
}

pub fn wanted() -> u8 {
    WANTED.load(Ordering::Relaxed)
}

pub fn want(bits: u8) {
    WANTED.store(bits, Ordering::Relaxed);
    // A lane nobody drains any more must not hold the producer back: the next session's first
    // frame is owed an encode, not a wait for the one the old one left behind.
    if bits & WANT_VIDEO == 0 {
        CAMERA.delivered();
    }
}

pub fn frame_ms() -> u32 {
    FRAME_MS.load(Ordering::Relaxed)
}

pub fn set_frame_ms(ms: u32) {
    FRAME_MS.store(ms.clamp(100, 2_000), Ordering::Relaxed);
}

/// The stream's own floor: a capture holds the sensor clock on for ~200 ms, so a faster
/// request would leave the radio no idle gap and put the link back where it started
/// (`@/records/iot/camera.md`).
pub const CAMERA_MIN_MS: u32 = 500;

pub fn camera_ms() -> u32 {
    frame_ms().max(CAMERA_MIN_MS)
}

/// Whether the stream owes a picture at `now_ms`: the first one, or one [`camera_ms`] after
/// the last. Both the board's capture and the test bench ask this, so the pace is one rule.
pub fn camera_due(last_ms: Option<u64>, now_ms: u64) -> bool {
    last_ms.is_none_or(|last| now_ms.saturating_sub(last) >= u64::from(camera_ms()))
}

/// Widens one RGB565 pixel to eight bits per channel.
///
/// The sensor's DVP bus hands over the high byte first (GC2145 datasheet, RGB565 output), the
/// same order the panel takes, so a little-endian read scrambles R and B into chroma noise
/// while the brightness survives — a picture that is "there" but all wrong colours.
fn rgb565(src: &[u8], offset: usize) -> (u8, u8, u8) {
    let pixel = u16::from_be_bytes([src[offset], src[offset + 1]]);
    let r = ((pixel >> 11) & 0x1f) as u32;
    let g = ((pixel >> 5) & 0x3f) as u32;
    let b = (pixel & 0x1f) as u32;
    (
        ((r << 3) | (r >> 2)) as u8,
        ((g << 2) | (g >> 4)) as u8,
        ((b << 3) | (b >> 2)) as u8,
    )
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
            let (r8, g8, b8) = rgb565(src, offset);
            let gray = ((u32::from(r8) * 77 + u32::from(g8) * 150 + u32::from(b8) * 29) >> 8) as u8;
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

/// Encodes an RGB565 picture as a baseline colour JPEG for the browser lane, taking every
/// `step`-th pixel of both axes.
pub fn encode_jpeg565(
    src: &[u8],
    src_width: usize,
    src_height: usize,
    step: usize,
    quality: u8,
    out: &mut [u8],
) -> Option<usize> {
    if step == 0 || src.len() < src_width * src_height * 2 {
        return None;
    }
    super::jpeg::encode(src_width / step, src_height / step, quality, out, |x, y| {
        rgb565(src, ((y * step) * src_width + x * step) * 2)
    })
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
            // The panel and the sensor both take the high byte first ([`rgb565`]); a
            // little-endian write here put every browser picture on the glass as a colour block.
            dst[offset..offset + 2].copy_from_slice(&(pixel as u16).to_be_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_never_outruns_its_share_of_the_link() {
        set_frame_ms(100);
        assert_eq!(camera_ms(), 500);
        set_frame_ms(500);
        assert_eq!(camera_ms(), 500);
        set_frame_ms(800);
        assert_eq!(camera_ms(), 800);
        set_frame_ms(250);
    }

    #[test]
    fn a_picture_is_due_on_the_first_pass_and_not_again_inside_the_floor() {
        set_frame_ms(100);
        assert!(camera_due(None, 0), "the first picture is always due");
        assert!(!camera_due(Some(0), 499));
        assert!(camera_due(Some(0), 500));
        assert!(
            !camera_due(Some(10_000), 5_000),
            "a stamp ahead of now is not a reason to encode"
        );
    }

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
        let frame = Frame::new(8);
        let mut out = [0u8; 8];
        assert!(frame.copy(&mut out).is_none());
        frame.publish(&[1, 2, 3]);
        assert_eq!(frame.copy(&mut out), Some(3));
        assert_eq!(&out[..3], &[1, 2, 3]);
    }

    #[test]
    fn a_frame_still_waiting_for_the_socket_holds_the_next_encode_back() {
        let frame = Frame::new(8);
        assert!(!frame.waiting(), "nothing published, nothing to wait for");
        frame.publish(&[1, 2, 3]);
        assert!(frame.waiting());
        frame.delivered();
        assert!(!frame.waiting());
        frame.publish(&[4, 5]);
        assert!(frame.waiting(), "a new picture owes its own hand-over");
    }

    #[test]
    fn dropping_the_video_lane_releases_a_frame_left_waiting() {
        let frame = camera();
        frame.publish(&[1]);
        assert!(frame.waiting());
        want(0);
        assert!(
            !frame.waiting(),
            "the next session must not inherit the wait"
        );
        assert!(frame.copy(&mut [0u8; 4]).is_some());
    }

    #[test]
    fn the_browser_picture_halves_the_sensor_window() {
        let src = [0u8; 32 * 16 * 2];
        let mut out = [0u8; 1_024];
        let len = encode_jpeg565(&src, 32, 16, 2, 40, &mut out).expect("fits");
        let sof = out[..len]
            .windows(2)
            .position(|pair| pair == [0xff, 0xc0])
            .expect("a baseline header");
        // SOF0: marker, length, precision, height, width, components.
        assert_eq!(
            &out[sof + 5..sof + 10],
            &[0, 8, 0, 16, 3],
            "16x8 colour out of a 32x16 step-2 read"
        );
        assert_eq!(encode_jpeg565(&src, 32, 16, 0, 40, &mut out), None);
    }

    #[test]
    fn a_five_six_five_picture_decodes_to_the_colour_it_carried() {
        let (width, height) = (32usize, 16usize);
        let mut src = alloc::vec![0u8; width * height * 2];
        for y in 0..height {
            for x in 0..width {
                // Red on the left, blue on the right, high byte first as the sensor's DVP bus
                // sends it.
                let pixel: u16 = if x < width / 2 { 0xf800 } else { 0x001f };
                src[(y * width + x) * 2..][..2].copy_from_slice(&pixel.to_be_bytes());
            }
        }
        let mut out = alloc::vec![0u8; 8 * 1_024];
        let len = encode_jpeg565(&src, width, height, 2, 85, &mut out).expect("fits");
        let mut decoder = zune_jpeg::JpegDecoder::new(
            zune_jpeg::zune_core::bytestream::ZCursor::new(&out[..len]),
        );
        let pixels = decoder.decode().expect("decodes");
        let (out_width, out_height) = (width / 2, height / 2);
        let info = decoder.info().expect("headers");
        assert_eq!(
            (usize::from(info.width), usize::from(info.height)),
            (out_width, out_height)
        );
        let at = |x: usize, y: usize| {
            let offset = (y * out_width + x) * 3;
            (pixels[offset], pixels[offset + 1], pixels[offset + 2])
        };
        let (r, _, b) = at(out_width / 4, out_height / 2);
        assert!(r > 120 && r > b + 60, "the red half decoded {r}..{b}");
        let (r, _, b) = at(out_width * 3 / 4, out_height / 2);
        assert!(b > 120 && b > r + 60, "the blue half decoded {r}..{b}");
    }

    #[test]
    fn a_black_picture_packs_to_zero_nibbles() {
        let src = [0u8; 8 * 4 * 2];
        let mut out = [0xffu8; 8];
        let bytes = pack_gray565(&src, 8, 4, 2, &mut out).expect("fits");
        assert_eq!(bytes, 2 * 2 / 2 * 2);
        assert!(out[..bytes].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn the_sensors_high_byte_is_the_red_half() {
        // The DVP bus sends 0xf8 first for pure red. Read the other way round the same two
        // bytes are a dark blue-green, which is what turned every picture into chroma noise.
        assert_eq!(rgb565(&[0xf8, 0x00], 0), (255, 0, 0));
        assert_eq!(rgb565(&[0x00, 0x1f], 0), (0, 0, 255));
    }

    #[test]
    fn the_browser_picture_reaches_the_glass_in_the_panels_byte_order() {
        // One nibble repeated is symmetric under a byte swap; 0x11 in both halves is not.
        let mut packed = [0u8; VIDEO_BYTES];
        packed[0] = 0x11;
        let mut frame = [0u8; 2 * 2 * 2];
        blit_gray565(&packed, &mut frame, 2, 2);
        assert_eq!(
            &frame[..2],
            &[0x10, 0x82],
            "a 0x11 nibble widened to RGB565"
        );
        assert_ne!(
            &frame[..2],
            &[0x82, 0x10],
            "the panel takes the high byte first"
        );
    }

    #[test]
    fn a_flush_skips_the_old_position_but_keeps_what_came_after() {
        let lane = speaker();
        let mut out = [0u8; 8];
        let mut last = lane.head();
        assert_eq!(
            take_speaker_flush(),
            None,
            "nothing asked before the first pause"
        );
        lane.push(&[1, 2, 3, 4]);
        assert_eq!(lane.take(&mut out, &mut last), 4);
        lane.push(&[5, 6]);
        flush_speaker();
        lane.push(&[7, 8]);
        last = take_speaker_flush().expect("a pause is answered once");
        assert_eq!(take_speaker_flush(), None, "one pause answers one flush");
        assert_eq!(lane.take(&mut out, &mut last), 2);
        assert_eq!(
            &out[..2],
            &[7, 8],
            "the queued tail of the old position is gone"
        );
    }
}
