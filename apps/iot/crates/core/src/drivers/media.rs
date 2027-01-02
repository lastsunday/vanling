//! The live lanes: microphone and both camera directions cross between the board's tasks and the
//! network without a lock. Each lane has one writer and one reader; a read that races a write is
//! detected by a sequence counter and dropped rather than delivered torn.

use super::jpeg;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicU32, AtomicUsize, Ordering};

/// 512 ms of 16 kHz mono samples: outlasts one camera encode or browser decode on the executor.
/// `.bss`: every sample rides here.
pub const MIC_SAMPLES: usize = 8_192;
/// Default device-stream JPEG geometry; the sensor frame is 160x120 and is scaled up for it.
pub const CAMERA_WIDTH: usize = 320;
pub const CAMERA_HEIGHT: usize = 240;
/// Browser camera JPEG geometry; decoded 1:1 onto the 320x240 panel.
pub const REMOTE_WIDTH: usize = CAMERA_WIDTH;
pub const REMOTE_HEIGHT: usize = CAMERA_HEIGHT;
/// Decoded RGB565, high byte first like the panel.
pub const REMOTE_BYTES: usize = REMOTE_WIDTH * REMOTE_HEIGHT * 2;
/// The decoder's RGB888 output workspace, reused frame to frame.
pub const REMOTE_RGB_BYTES: usize = REMOTE_WIDTH * REMOTE_HEIGHT * 3;
/// Largest JPEG either camera lane accepts; 256 KiB holds a worst-case 320x240 quality 100
/// colour frame.
pub const REMOTE_JPEG_MAX: usize = 256 * 1_024;
pub const CAMERA_STEP: usize = 1;
/// The resource budget paces the stream; quality 100 needs the same 256 KiB frame cap.
pub const CAMERA_QUALITY_DEFAULT: u8 = 80;
pub const CAMERA_QUALITY_MIN: u8 = 30;
pub const CAMERA_QUALITY_MAX: u8 = 100;
/// Selectable JPEG output geometries, shared by both camera directions. Side ratios stay 4:3.
pub const VIDEO_GEOMETRIES: [(usize, usize); 3] = [(160, 120), (256, 192), (320, 240)];

/// Geometry, quality and colour plane for one JPEG output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegSettings {
    pub width: usize,
    pub height: usize,
    pub quality: u8,
    pub gray: bool,
}
/// Device-stream frame ceiling; the worst-case 320x240 quality 100 colour frame fits with margin.
pub const CAMERA_MAX_BYTES: usize = 256 * 1_024;

/// A client-selected ceiling on what one stream may spend; it promises no frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceTier {
    Low,
    Medium,
    High,
    Unlimited,
}

impl ResourceTier {
    pub const DEFAULT: Self = Self::Medium;
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Unlimited];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Unlimited => "unlimited",
        }
    }

    pub const fn index(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
            Self::Unlimited => 3,
        }
    }

    pub fn from_index(index: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|tier| tier.index() == index)
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tier| tier.id() == id)
    }
}

/// Per-second spend ceilings; a zero axis is unconstrained. Actual rate follows frame size and work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamBudget {
    pub bytes_per_second: u32,
    pub work_ms_per_second: u32,
}

impl StreamBudget {
    pub const UNLIMITED: Self = Self {
        bytes_per_second: 0,
        work_ms_per_second: 0,
    };

    pub const fn is_unlimited(self) -> bool {
        self.bytes_per_second == 0 && self.work_ms_per_second == 0
    }
}

/// A board's calibration for the three finite tiers; `Unlimited` has no entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetTable {
    pub low: StreamBudget,
    pub medium: StreamBudget,
    pub high: StreamBudget,
}

impl BudgetTable {
    pub const fn of(self, tier: ResourceTier) -> StreamBudget {
        match tier {
            ResourceTier::Low => self.low,
            ResourceTier::Medium => self.medium,
            ResourceTier::High => self.high,
            ResourceTier::Unlimited => StreamBudget::UNLIMITED,
        }
    }
}

/// Each board calibrates the device stream and browser upload lanes independently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaBudgets {
    pub device: BudgetTable,
    pub upload: BudgetTable,
}

/// Board-neutral conservative fallback until a board calls [`set_budgets`] during bring-up.
pub const DEFAULT_BUDGETS: MediaBudgets = MediaBudgets {
    device: BudgetTable {
        low: StreamBudget {
            bytes_per_second: 5_000,
            work_ms_per_second: 60,
        },
        medium: StreamBudget {
            bytes_per_second: 10_000,
            work_ms_per_second: 120,
        },
        high: StreamBudget {
            bytes_per_second: 18_000,
            work_ms_per_second: 200,
        },
    },
    upload: BudgetTable {
        low: StreamBudget {
            bytes_per_second: 4_000,
            work_ms_per_second: 50,
        },
        medium: StreamBudget {
            bytes_per_second: 8_000,
            work_ms_per_second: 100,
        },
        high: StreamBudget {
            bytes_per_second: 16_000,
            work_ms_per_second: 200,
        },
    },
};

static VIDEO_TIER: AtomicU8 = AtomicU8::new(ResourceTier::DEFAULT.index());
static REMOTE_TIER: AtomicU8 = AtomicU8::new(ResourceTier::DEFAULT.index());
static DEVICE_BYTES: [AtomicU32; 3] = [
    AtomicU32::new(DEFAULT_BUDGETS.device.low.bytes_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.device.medium.bytes_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.device.high.bytes_per_second),
];
static DEVICE_WORK: [AtomicU32; 3] = [
    AtomicU32::new(DEFAULT_BUDGETS.device.low.work_ms_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.device.medium.work_ms_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.device.high.work_ms_per_second),
];
static UPLOAD_BYTES: [AtomicU32; 3] = [
    AtomicU32::new(DEFAULT_BUDGETS.upload.low.bytes_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.upload.medium.bytes_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.upload.high.bytes_per_second),
];
static UPLOAD_WORK: [AtomicU32; 3] = [
    AtomicU32::new(DEFAULT_BUDGETS.upload.low.work_ms_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.upload.medium.work_ms_per_second),
    AtomicU32::new(DEFAULT_BUDGETS.upload.high.work_ms_per_second),
];

/// Installs a board's calibration before any lane starts; later calls simply replace it.
pub fn set_budgets(budgets: MediaBudgets) {
    let tables = [
        (&DEVICE_BYTES, &DEVICE_WORK, budgets.device),
        (&UPLOAD_BYTES, &UPLOAD_WORK, budgets.upload),
    ];
    for (bytes, work, table) in tables {
        let entries = [
            (table.low.bytes_per_second, table.low.work_ms_per_second),
            (
                table.medium.bytes_per_second,
                table.medium.work_ms_per_second,
            ),
            (table.high.bytes_per_second, table.high.work_ms_per_second),
        ];
        for (index, (byte_rate, work_rate)) in entries.into_iter().enumerate() {
            bytes[index].store(byte_rate, Ordering::Relaxed);
            work[index].store(work_rate, Ordering::Relaxed);
        }
    }
}

fn budget_at(bytes: &[AtomicU32; 3], work: &[AtomicU32; 3], tier: ResourceTier) -> StreamBudget {
    if tier == ResourceTier::Unlimited {
        return StreamBudget::UNLIMITED;
    }
    let index = tier.index() as usize;
    StreamBudget {
        bytes_per_second: bytes[index].load(Ordering::Relaxed),
        work_ms_per_second: work[index].load(Ordering::Relaxed),
    }
}

pub fn device_budget(tier: ResourceTier) -> StreamBudget {
    budget_at(&DEVICE_BYTES, &DEVICE_WORK, tier)
}

pub fn upload_budget(tier: ResourceTier) -> StreamBudget {
    budget_at(&UPLOAD_BYTES, &UPLOAD_WORK, tier)
}

pub fn video_tier() -> ResourceTier {
    ResourceTier::from_index(VIDEO_TIER.load(Ordering::Relaxed)).unwrap_or(ResourceTier::DEFAULT)
}

pub fn set_video_tier(tier: ResourceTier) {
    VIDEO_TIER.store(tier.index(), Ordering::Relaxed);
}

pub fn remote_tier() -> ResourceTier {
    ResourceTier::from_index(REMOTE_TIER.load(Ordering::Relaxed)).unwrap_or(ResourceTier::DEFAULT)
}

pub fn set_remote_tier(tier: ResourceTier) {
    REMOTE_TIER.store(tier.index(), Ordering::Relaxed);
}

/// Integer credit ledger for one lane: budget accrues per elapsed millisecond, and a finished
/// frame charges its actual JPEG bytes and work time. The next frame waits until both debts clear.
#[derive(Clone, Copy, Debug, Default)]
pub struct StreamLedger {
    bytes: i64,
    work_ms: i64,
    at_ms: Option<u64>,
    charged: bool,
}

impl StreamLedger {
    pub const fn new() -> Self {
        Self {
            bytes: 0,
            work_ms: 0,
            at_ms: None,
            charged: false,
        }
    }

    fn accrue(&mut self, budget: StreamBudget, now_ms: u64) {
        let Some(last) = self.at_ms else {
            self.at_ms = Some(now_ms);
            return;
        };
        if now_ms <= last {
            return;
        }
        let elapsed = i64::try_from(now_ms - last).unwrap_or(i64::MAX);
        self.at_ms = Some(now_ms);
        self.bytes = accrue_axis(self.bytes, budget.bytes_per_second, elapsed);
        self.work_ms = accrue_axis(self.work_ms, budget.work_ms_per_second, elapsed);
    }

    /// Whether the lane may start a frame at `now_ms`; the very first frame is always allowed.
    pub fn admit(&mut self, budget: StreamBudget, now_ms: u64) -> bool {
        self.accrue(budget, now_ms);
        if !self.charged {
            return true;
        }
        let bytes_ok = budget.bytes_per_second == 0 || self.bytes >= 0;
        let work_ok = budget.work_ms_per_second == 0 || self.work_ms >= 0;
        bytes_ok && work_ok
    }

    /// Charges a completed frame's actual JPEG bytes and work time.
    pub fn charge(&mut self, budget: StreamBudget, bytes: u32, work_ms: u32, now_ms: u64) {
        self.accrue(budget, now_ms);
        if budget.bytes_per_second != 0 {
            self.bytes = self
                .bytes
                .saturating_sub(i64::from(bytes).saturating_mul(1_000));
        }
        if budget.work_ms_per_second != 0 {
            self.work_ms = self
                .work_ms
                .saturating_sub(i64::from(work_ms).saturating_mul(1_000));
        }
        self.charged = true;
    }
}

fn accrue_axis(balance: i64, rate_per_second: u32, elapsed_ms: i64) -> i64 {
    if rate_per_second == 0 {
        return 0;
    }
    let cap = i64::from(rate_per_second).saturating_mul(1_000);
    let credit = i64::from(rate_per_second).saturating_mul(elapsed_ms);
    balance.saturating_add(credit).min(cap)
}

/// A single-producer, single-consumer lane of fixed-size items.
pub struct Lane<T: Copy, const N: usize> {
    buf: UnsafeCell<[T; N]>,
    /// Total items ever pushed; the reader keeps its own cursor. Wrapping is intentional:
    /// at 16 kHz a `u32` turns over in days, and every comparison below is modulo 2^32.
    head: AtomicU32,
    /// Reader cursor, published so a producer can see free room without a lock.
    read: AtomicU32,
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
            read: AtomicU32::new(0),
            seq: AtomicU32::new(0),
            dropped: AtomicU32::new(0),
        }
    }

    /// Zero-filled lane directly on the heap, avoiding a stack-sized temporary.
    ///
    /// # Safety
    /// All-zero bytes must be the intended initial value of `T`.
    pub unsafe fn alloc_zeroed() -> *mut Self {
        let layout = core::alloc::Layout::new::<Self>();
        // SAFETY: caller warrants zero is a valid value of `T`; Lane adds only atomics.
        let raw = unsafe { alloc::alloc::alloc_zeroed(layout) }.cast::<Self>();
        if raw.is_null() {
            alloc::alloc::handle_alloc_error(layout);
        }
        raw
    }

    /// Writes without checking room: an unread item is overwritten and later skipped.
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

    /// Enqueues only what fits; a full lane rejects the whole call instead of overwriting.
    pub fn try_push(&self, items: &[T]) -> bool {
        if items.is_empty() {
            return true;
        }
        if self.pending().saturating_add(items.len()) > N {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        self.push(items);
        true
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
        self.read.store(head, Ordering::Release);
        count
    }

    /// Copies the oldest unread items in order for a producer that never overwrites unread
    /// items (`try_push` or a room-checked append). Unlike [`take_next`](Self::take_next), a
    /// concurrent append does not make the whole read return zero.
    pub fn take_next_committed(&self, out: &mut [T], last: &mut u32) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let behind = head.wrapping_sub(*last);
        if behind == 0 {
            return 0;
        }
        let count = behind.min(out.len() as u32) as usize;
        let start = *last;
        // SAFETY: the producer only appends and publishes `head` after the copy; items in
        // `[*last, head)` are immutable until the reader advances past them.
        let buf = unsafe { &*self.buf.get() };
        for (index, item) in out[..count].iter_mut().enumerate() {
            *item = buf[start.wrapping_add(index as u32) as usize % N];
        }
        let next = start.wrapping_add(count as u32);
        *last = next;
        self.read.store(next, Ordering::Release);
        count
    }

    /// Copies the oldest unread items in order, advancing the cursor; items overwritten
    /// while the reader fell behind are skipped.
    pub fn take_next(&self, out: &mut [T], last: &mut u32) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let behind = head.wrapping_sub(*last);
        if behind == 0 {
            return 0;
        }
        let skipped = behind.saturating_sub(N as u32);
        let start = last.wrapping_add(skipped);
        let count = (behind - skipped).min(out.len() as u32) as usize;
        if count == 0 {
            return 0;
        }
        if skipped > 0 {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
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
        let next = start.wrapping_add(count as u32);
        *last = next;
        self.read.store(next, Ordering::Release);
        count
    }

    pub fn behind(&self, last: u32) -> usize {
        self.head.load(Ordering::Acquire).wrapping_sub(last) as usize
    }

    /// Items pushed but not yet taken.
    pub fn pending(&self) -> usize {
        self.head
            .load(Ordering::Acquire)
            .wrapping_sub(self.read.load(Ordering::Acquire)) as usize
    }

    /// Items pushed since `floor` or the reader cursor, whichever is newer; a flush sets
    /// `floor` to its cut point without writing the reader's cursor.
    pub fn pending_since(&self, floor: u32) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let read = self.read.load(Ordering::Acquire);
        let base = if (floor.wrapping_sub(read) as i32) > 0 {
            floor
        } else {
            read
        };
        head.wrapping_sub(base) as usize
    }

    pub fn room(&self) -> usize {
        N.saturating_sub(self.pending())
    }

    /// Moves the consumer cursor to `last` without copying; used when a lane is flushed.
    pub fn advance(&self, last: u32) {
        self.read.store(last, Ordering::Release);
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
    /// Packed `width << 16 | height` of the picture in `buf`, published with it.
    meta: AtomicU32,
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
            meta: AtomicU32::new(0),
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
        self.meta.store(0, Ordering::Relaxed);
        self.len.store(len, Ordering::Relaxed);
        self.seq.fetch_add(1, Ordering::Release);
        self.generation.fetch_add(1, Ordering::Release);
    }

    /// Copies the newest frame whole; `None` while a publish races the copy or before any.
    pub fn copy(&self, out: &mut [u8]) -> Option<usize> {
        self.copy_with_meta(out).map(|(len, _)| len)
    }

    /// Copies the newest frame and its packed geometry atomically with the bytes.
    pub fn copy_with_meta(&self, out: &mut [u8]) -> Option<(usize, u32)> {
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
        let meta = self.meta.load(Ordering::Relaxed);
        (self.seq.load(Ordering::Acquire) == seq).then_some((len, meta))
    }

    /// Fills the buffer under the same guard as `publish`; `fill` writes the frame itself.
    pub fn publish_with(&self, fill: impl FnOnce(&mut [u8]) -> Option<usize>) {
        self.publish_with_meta(0, fill);
    }

    /// Like [`Self::publish_with`], carrying the geometry of the picture just written.
    pub fn publish_with_meta(&self, meta: u32, fill: impl FnOnce(&mut [u8]) -> Option<usize>) {
        self.seq.fetch_add(1, Ordering::Acquire);
        // SAFETY: the odd `seq` keeps readers out for the duration of the fill.
        let buf = unsafe { &mut *self.buf.get() };
        if buf.len() != self.cap {
            buf.resize(self.cap, 0);
        }
        let len = fill(&mut buf[..self.cap]).unwrap_or(0).min(self.cap);
        self.meta.store(meta, Ordering::Relaxed);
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
static CAMERA: Frame = Frame::new(CAMERA_MAX_BYTES);
/// The browser's picture is allocated on first use: in `.bss` its 150 KiB would land beside
/// the camera's DMA arena, where the main stack pays for both.
static REMOTE: AtomicPtr<Frame> = AtomicPtr::new(core::ptr::null_mut());
/// What the page asked the board to stream or capture, and at what pace.
static WANTED: AtomicU8 = AtomicU8::new(0);
static CAMERA_OUT_WIDTH: AtomicUsize = AtomicUsize::new(CAMERA_WIDTH);
static CAMERA_OUT_HEIGHT: AtomicUsize = AtomicUsize::new(CAMERA_HEIGHT);
static CAMERA_QUALITY: AtomicU8 = AtomicU8::new(CAMERA_QUALITY_DEFAULT);
static CAMERA_GRAY: AtomicU8 = AtomicU8::new(0);

pub const WANT_MIC: u8 = 1;
pub const WANT_VIDEO: u8 = 2;
pub const WANT_REMOTE: u8 = 4;
/// A saved recording is being taken; the microphone capture stays on for it too.
pub const WANT_RECORDING: u8 = 8;
/// A mirror view wants the panel's pixels; distinct from the camera's `WANT_REMOTE`.
pub const WANT_MIRROR: u8 = 16;

/// What one camera paint should do for the bits the browser asked for. The mode is decided
/// from the lane bits, never from the product's current page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPaint {
    /// Local Camera page preview: sensor frames, no browser overlay.
    Preview,
    /// The browser streams the sensor; `remote` also overlays its own picture.
    Stream { remote: bool },
    /// Only the browser's own picture is drawn; the sensor is left untouched.
    RemoteOnly,
}

impl CameraPaint {
    pub fn of(wanted: u8) -> Self {
        if wanted & WANT_VIDEO != 0 {
            Self::Stream {
                remote: wanted & WANT_REMOTE != 0,
            }
        } else if wanted & WANT_REMOTE != 0 {
            Self::RemoteOnly
        } else {
            Self::Preview
        }
    }

    /// Whether the path resumes or advances the sensor.
    pub fn touches_sensor(self) -> bool {
        !matches!(self, Self::RemoteOnly)
    }

    /// Whether the browser picture is blitted into the frame before painting.
    pub fn overlays_remote(self) -> bool {
        matches!(self, Self::RemoteOnly | Self::Stream { remote: true })
    }
}

pub fn mic() -> &'static Lane<i16, MIC_SAMPLES> {
    &MIC
}

pub fn camera() -> &'static Frame {
    &CAMERA
}

pub fn remote() -> Option<&'static Frame> {
    let pointer = REMOTE.load(Ordering::Acquire);
    // SAFETY: a non-null pointer is a leaked allocation that is never freed.
    (!pointer.is_null()).then(|| unsafe { &*pointer })
}

/// The newest browser picture's packed RGB565 bytes. Callers must read or copy it before the
/// next await: a concurrent publish can tear a slice that is kept across one.
pub fn remote_pixels() -> Option<&'static [u8]> {
    let remote = remote()?;
    let seq = remote.seq.load(Ordering::Acquire);
    if seq & 1 == 1 || remote.len.load(Ordering::Acquire) < REMOTE_BYTES {
        return None;
    }
    // SAFETY: a publish holds the odd `seq`, so an even read above is stable until an await.
    let src = unsafe { &*remote.buf.get() };
    Some(&src[..REMOTE_BYTES])
}

/// Allocates the browser's picture on first use, so a board that never opens the camera page
/// never pays for it.
pub fn remote_frame() -> &'static Frame {
    let mut pointer = REMOTE.load(Ordering::Acquire);
    if pointer.is_null() {
        let fresh = Box::into_raw(Box::new(Frame::new(REMOTE_BYTES)));
        pointer = match REMOTE.compare_exchange(
            core::ptr::null_mut(),
            fresh,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => fresh,
            Err(existing) => {
                // SAFETY: the loser was never published, so only this branch can hold it.
                drop(unsafe { Box::from_raw(fresh) });
                existing
            }
        };
    }
    // SAFETY: a non-null pointer is a leaked allocation that is never freed.
    unsafe { &*pointer }
}

pub fn wanted() -> u8 {
    WANTED.load(Ordering::Relaxed)
}

/// Asks for what one session streams; the two lanes own different bits.
pub fn demand(bits: u8) {
    WANTED.fetch_or(bits, Ordering::Relaxed);
}

/// Lets go of the bits a closing session owned.
pub fn release(bits: u8) {
    WANTED.fetch_and(!bits, Ordering::Relaxed);
    // A lane nobody drains any more must not hold the producer back: the next session's first
    // frame is owed an encode, not a wait for the one the old one left behind.
    if bits & WANT_VIDEO != 0 {
        CAMERA.delivered();
        CAMERA_OUT_WIDTH.store(CAMERA_WIDTH, Ordering::Relaxed);
        CAMERA_OUT_HEIGHT.store(CAMERA_HEIGHT, Ordering::Relaxed);
        CAMERA_QUALITY.store(CAMERA_QUALITY_DEFAULT, Ordering::Relaxed);
        CAMERA_GRAY.store(0, Ordering::Relaxed);
    }
}

/// Local video frame geometry: the panel's one accepted format.
pub const LOCAL_VIDEO_WIDTH: usize = REMOTE_WIDTH;
pub const LOCAL_VIDEO_HEIGHT: usize = REMOTE_HEIGHT;
pub const LOCAL_VIDEO_BYTES: usize = REMOTE_BYTES;
pub const LOCAL_VIDEO_RGB_BYTES: usize = REMOTE_RGB_BYTES;
/// Two RGB565 pictures so the decoder writes the back buffer while the panel reads the front.
pub const LOCAL_VIDEO_SLOTS: usize = 2;

struct VideoStore {
    data: UnsafeCell<Box<[u8]>>,
    front: AtomicU8,
    generation: AtomicU32,
    pinned: AtomicBool,
    pinned_slot: AtomicU8,
    close_pending: AtomicBool,
}

// SAFETY: the producer writes only the slot the reader does not hold pinned; the reader sees
// the front slot only after the publish swaps it.
unsafe impl Sync for VideoStore {}

static LOCAL_VIDEO: AtomicPtr<VideoStore> = AtomicPtr::new(core::ptr::null_mut());

/// Allocates the two local-video frame buffers on first playback.
pub fn video_open() -> bool {
    if !LOCAL_VIDEO.load(Ordering::Acquire).is_null() {
        return true;
    }
    let store = Box::into_raw(Box::new(VideoStore {
        data: UnsafeCell::new(
            alloc::vec![0u8; LOCAL_VIDEO_SLOTS * LOCAL_VIDEO_BYTES].into_boxed_slice(),
        ),
        front: AtomicU8::new(0),
        generation: AtomicU32::new(0),
        pinned: AtomicBool::new(false),
        pinned_slot: AtomicU8::new(0),
        close_pending: AtomicBool::new(false),
    }));
    match LOCAL_VIDEO.compare_exchange(
        core::ptr::null_mut(),
        store,
        Ordering::AcqRel,
        Ordering::Acquire,
    ) {
        Ok(_) => true,
        Err(existing) => {
            // SAFETY: the loser was never published, so only this branch holds it.
            drop(unsafe { Box::from_raw(store) });
            !existing.is_null()
        }
    }
}

/// Frees the local-video frame buffers once the painter is done with the pinned frame.
pub fn video_close() {
    let store = LOCAL_VIDEO.load(Ordering::Acquire);
    if store.is_null() {
        return;
    }
    // SAFETY: a non-null store is a leaked allocation until this close swaps it out.
    let store_ref = unsafe { &*store };
    if store_ref.pinned.load(Ordering::Acquire) {
        store_ref.close_pending.store(true, Ordering::Release);
        return;
    }
    let taken = LOCAL_VIDEO.swap(core::ptr::null_mut(), Ordering::AcqRel);
    if !taken.is_null() {
        // SAFETY: the swap gave this call sole ownership.
        drop(unsafe { Box::from_raw(taken) });
    }
}

/// Whether two local-video frame buffers are allocated.
pub fn video_is_open() -> bool {
    !LOCAL_VIDEO.load(Ordering::Acquire).is_null()
}

/// The newest local-video frame generation; zero until a frame was published.
pub fn video_generation() -> u32 {
    let store = LOCAL_VIDEO.load(Ordering::Acquire);
    if store.is_null() {
        return 0;
    }
    // SAFETY: the store outlives this read while it is published.
    unsafe { &*store }.generation.load(Ordering::Acquire)
}

/// Pins the current front frame so the producer cannot overwrite it during one panel paint.
pub fn video_pin() -> Option<VideoPin> {
    let store = LOCAL_VIDEO.load(Ordering::Acquire);
    if store.is_null() {
        return None;
    }
    // SAFETY: the store is live while published; the pin keeps close from freeing it.
    let store_ref = unsafe { &*store };
    if store_ref
        .pinned
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return None;
    }
    let slot = store_ref.front.load(Ordering::Acquire);
    store_ref.pinned_slot.store(slot, Ordering::Release);
    Some(VideoPin { slot })
}

/// A held read of one local-video frame; the publisher skips frames while it is held.
pub struct VideoPin {
    slot: u8,
}

impl VideoPin {
    pub fn pixels(&self) -> &[u8] {
        let store = LOCAL_VIDEO.load(Ordering::Acquire);
        debug_assert!(!store.is_null());
        if store.is_null() {
            return &[];
        }
        // SAFETY: the pin was acknowledged by the producer and close is deferred until drop.
        let data = unsafe { &*store }.data.get();
        let start = usize::from(self.slot) * LOCAL_VIDEO_BYTES;
        // SAFETY: `start..start+len` is inside the fixed two-slot allocation.
        unsafe { &(&*data)[start..start + LOCAL_VIDEO_BYTES] }
    }
}

impl Drop for VideoPin {
    fn drop(&mut self) {
        let store = LOCAL_VIDEO.load(Ordering::Acquire);
        if store.is_null() {
            return;
        }
        // SAFETY: the pin was acquired from this live store.
        let store_ref = unsafe { &*store };
        store_ref.pinned.store(false, Ordering::Release);
        if store_ref.close_pending.swap(false, Ordering::AcqRel) {
            let taken = LOCAL_VIDEO.swap(core::ptr::null_mut(), Ordering::AcqRel);
            if !taken.is_null() {
                // SAFETY: the swap gave this drop sole ownership.
                drop(unsafe { Box::from_raw(taken) });
            }
        }
    }
}

/// Converts packed RGB888 into the panel's RGB565 byte order.
pub fn rgb888_to_rgb565(rgb: &[u8], out: &mut [u8]) -> bool {
    if rgb.len() < LOCAL_VIDEO_RGB_BYTES || out.len() < LOCAL_VIDEO_BYTES {
        return false;
    }
    let (pixels, _) = rgb[..LOCAL_VIDEO_RGB_BYTES].as_chunks::<3>();
    let (pairs, _) = out[..LOCAL_VIDEO_BYTES].as_chunks_mut::<2>();
    for (dst, pixel) in pairs.iter_mut().zip(pixels) {
        store_rgb565(dst, pixel[0], pixel[1], pixel[2]);
    }
    true
}

/// Whether the local-video slot can accept a published frame right now. A pinned front frame
/// leaves its back slot free, but the next publish would have to overwrite that pin.
pub fn video_ready() -> bool {
    let store = LOCAL_VIDEO.load(Ordering::Acquire);
    if store.is_null() {
        return false;
    }
    // SAFETY: the store is live while published.
    let store_ref = unsafe { &*store };
    let front = store_ref.front.load(Ordering::Acquire);
    let pinned = store_ref.pinned.load(Ordering::Acquire);
    let pinned_slot = store_ref.pinned_slot.load(Ordering::Acquire);
    !(pinned && pinned_slot != front)
}

/// Publishes one decoded local-video frame into the free back buffer and swaps it forward.
/// Answers false when no buffers are open or the painter still holds the only free slot.
pub fn video_publish_rgb888(rgb: &[u8]) -> bool {
    if rgb.len() < LOCAL_VIDEO_RGB_BYTES || !video_ready() {
        return false;
    }
    let store = LOCAL_VIDEO.load(Ordering::Acquire);
    // SAFETY: this is the single producer and the pin excludes the reader's slot.
    let store_ref = unsafe { &*store };
    let front = store_ref.front.load(Ordering::Acquire);
    let back = front ^ 1;
    let data = store_ref.data.get();
    let start = usize::from(back) * LOCAL_VIDEO_BYTES;
    // SAFETY: `back` is never the pinned front slot in the branch above.
    let target = unsafe { &mut (&mut *data)[start..start + LOCAL_VIDEO_BYTES] };
    if !rgb888_to_rgb565(rgb, target) {
        return false;
    }
    store_ref.front.store(back, Ordering::Release);
    store_ref.generation.fetch_add(1, Ordering::Release);
    true
}
pub fn valid_video_geometry(width: usize, height: usize) -> bool {
    VIDEO_GEOMETRIES.contains(&(width, height))
}

/// The device stream's selected JPEG width.
pub fn camera_output_width() -> usize {
    CAMERA_OUT_WIDTH.load(Ordering::Relaxed)
}

/// The device stream's selected JPEG height.
pub fn camera_output_height() -> usize {
    CAMERA_OUT_HEIGHT.load(Ordering::Relaxed)
}

/// The device stream's selected JPEG quality.
pub fn camera_quality() -> u8 {
    CAMERA_QUALITY.load(Ordering::Relaxed)
}

/// Whether the device stream encodes one luminance plane instead of 4:2:2 colour.
pub fn camera_gray() -> bool {
    CAMERA_GRAY.load(Ordering::Relaxed) != 0
}

/// The device stream's current JPEG output choice.
pub fn camera_output() -> JpegSettings {
    JpegSettings {
        width: camera_output_width(),
        height: camera_output_height(),
        quality: camera_quality(),
        gray: camera_gray(),
    }
}

/// Selects a preset geometry; refuses anything outside [`VIDEO_GEOMETRIES`].
pub fn set_camera_geometry(width: usize, height: usize) -> bool {
    if !valid_video_geometry(width, height) {
        return false;
    }
    CAMERA_OUT_WIDTH.store(width, Ordering::Relaxed);
    CAMERA_OUT_HEIGHT.store(height, Ordering::Relaxed);
    true
}

/// Clamps and stores the device stream's JPEG quality.
pub fn set_camera_quality(quality: u8) {
    CAMERA_QUALITY.store(
        quality.clamp(CAMERA_QUALITY_MIN, CAMERA_QUALITY_MAX),
        Ordering::Relaxed,
    );
}

/// Chooses colour or grey for the device stream.
pub fn set_camera_gray(gray: bool) {
    CAMERA_GRAY.store(u8::from(gray), Ordering::Relaxed);
}

/// Widens one RGB565 pixel to eight bits per channel. The sensor's DVP bus hands over the high byte
/// first — the same order the panel takes — so a little-endian read scrambles R and B into chroma
/// noise while the brightness survives.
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

/// Encodes an RGB565 picture as a baseline JPEG at `settings`' geometry and quality.
pub fn encode_jpeg565_scaled(
    src: &[u8],
    src_width: usize,
    src_height: usize,
    settings: JpegSettings,
    out: &mut [u8],
) -> Option<usize> {
    let JpegSettings {
        width: out_width,
        height: out_height,
        quality,
        gray,
    } = settings;
    if src_width == 0
        || src_height == 0
        || out_width == 0
        || out_height == 0
        || src.len() < src_width * src_height * 2
    {
        return None;
    }
    jpeg::encode_with(out_width, out_height, quality, gray, out, |x, y| {
        let sx = (x * src_width / out_width).min(src_width - 1);
        let sy = (y * src_height / out_height).min(src_height - 1);
        rgb565(src, (sy * src_width + sx) * 2)
    })
}

/// Colour JPEG wrapper taking every `step`-th pixel of both axes.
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
    encode_jpeg565_scaled(
        src,
        src_width,
        src_height,
        JpegSettings {
            width: src_width / step,
            height: src_height / step,
            quality,
            gray: false,
        },
        out,
    )
}

/// Decodes one JPEG at an exact geometry into packed RGB888; false on geometry or decode error.
pub fn decode_jpeg_rgb(jpeg: &[u8], width: usize, height: usize, rgb: &mut [u8]) -> bool {
    let Some(bytes) = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(3))
    else {
        return false;
    };
    if width == 0 || height == 0 || rgb.len() < bytes {
        return false;
    }
    let mut decoder = Box::new(zune_jpeg::JpegDecoder::new(
        zune_jpeg::zune_core::bytestream::ZCursor::new(jpeg),
    ));
    if decoder.decode_headers().is_err() {
        return false;
    }
    let Some(info) = decoder.info() else {
        return false;
    };
    if usize::from(info.width) != width || usize::from(info.height) != height {
        return false;
    }
    decoder.decode_into(&mut rgb[..bytes]).is_ok()
}

/// Decodes one browser JPEG into the shared remote picture; false on geometry or decode errors.
/// `rgb` is reused frame to frame and holds the decoder's output at the source geometry.
pub fn publish_remote_jpeg(jpeg: &[u8], width: usize, height: usize, rgb: &mut [u8]) -> bool {
    if !valid_video_geometry(width, height)
        || width > REMOTE_WIDTH
        || height > REMOTE_HEIGHT
        || rgb.len() < REMOTE_RGB_BYTES
    {
        return false;
    }
    // Heap tables keep this network frame inside the stack that already encodes the camera.
    let mut decoder = Box::new(zune_jpeg::JpegDecoder::new(
        zune_jpeg::zune_core::bytestream::ZCursor::new(jpeg),
    ));
    if decoder.decode_headers().is_err() {
        return false;
    }
    let Some(info) = decoder.info() else {
        return false;
    };
    if usize::from(info.width) != width || usize::from(info.height) != height {
        return false;
    }
    let source_bytes = width * height * 3;
    if decoder.decode_into(&mut rgb[..source_bytes]).is_err() {
        return false;
    }
    remote_frame().publish_with(|out| {
        if width == REMOTE_WIDTH && height == REMOTE_HEIGHT {
            let (pixels, _) = rgb[..source_bytes].as_chunks::<3>();
            let (pairs, _) = out[..REMOTE_BYTES].as_chunks_mut::<2>();
            for (dst, pixel) in pairs.iter_mut().zip(pixels) {
                store_rgb565(dst, pixel[0], pixel[1], pixel[2]);
            }
        } else {
            for y in 0..REMOTE_HEIGHT {
                let source_y = y * height / REMOTE_HEIGHT;
                for x in 0..REMOTE_WIDTH {
                    let source_x = x * width / REMOTE_WIDTH;
                    let at = (source_y * width + source_x) * 3;
                    let pixel = &rgb[at..at + 3];
                    let dst = &mut out[(y * REMOTE_WIDTH + x) * 2..][..2];
                    store_rgb565(dst, pixel[0], pixel[1], pixel[2]);
                }
            }
        }
        Some(REMOTE_BYTES)
    });
    true
}

fn store_rgb565(dst: &mut [u8], r: u8, g: u8, b: u8) {
    let rgb565 = ((u16::from(r) >> 3) << 11) | ((u16::from(g) >> 2) << 5) | (u16::from(b) >> 3);
    dst[0] = (rgb565 >> 8) as u8;
    dst[1] = rgb565 as u8;
}

/// Paints the browser's picture into a panel frame; `false` while a publish races the read.
pub fn blit_remote(dst: &mut [u8], dst_width: usize, dst_height: usize) -> bool {
    let Some(remote) = remote() else {
        return false;
    };
    let seq = remote.seq.load(Ordering::Acquire);
    if seq & 1 == 1 || remote.len.load(Ordering::Acquire) < REMOTE_BYTES {
        return false;
    }
    // SAFETY: the copy is checked against `seq` afterwards; a racing publish can only tear
    // this frame, which the next one replaces.
    let src = unsafe { &*remote.buf.get() };
    blit_rgb565(src, dst, dst_width, dst_height);
    remote.seq.load(Ordering::Acquire) == seq
}

/// Scales an RGB565 picture into one full-width band of a `dst_height`-row screen, nearest
/// neighbour. `dst` holds only the rows starting at `band_top`.
pub fn scale_rgb565_into_band(
    src: &[u8],
    src_width: usize,
    src_height: usize,
    dst: &mut [u8],
    dst_width: usize,
    dst_height: usize,
    band_top: usize,
) -> bool {
    if src_width == 0
        || src_height == 0
        || src.len() < src_width * src_height * 2
        || dst_width == 0
        || dst_height == 0
        || !dst.len().is_multiple_of(dst_width * 2)
    {
        return false;
    }
    let band_rows = dst.len() / (dst_width * 2);
    if band_rows == 0 || band_top + band_rows > dst_height {
        return false;
    }
    let src_stride = src_width * 2;
    let dst_stride = dst_width * 2;
    if src_width == dst_width && src_height == dst_height {
        for row in 0..band_rows {
            let from = (band_top + row) * src_stride;
            let to = row * dst_stride;
            dst[to..to + dst_stride].copy_from_slice(&src[from..from + src_stride]);
        }
        return true;
    }
    if dst_width == src_width * 2 && dst_height == src_height * 2 {
        for row in 0..band_rows {
            let src_row = (band_top + row) / 2;
            let from = src_row * src_stride;
            let to = row * dst_stride;
            for x in 0..src_width {
                let pixel = &src[from + x * 2..from + x * 2 + 2];
                let at = to + x * 4;
                dst[at..at + 2].copy_from_slice(pixel);
                dst[at + 2..at + 4].copy_from_slice(pixel);
            }
        }
        return true;
    }
    for row in 0..band_rows {
        let source_y = ((band_top + row) * src_height / dst_height).min(src_height - 1);
        let from_row = source_y * src_stride;
        let to_row = row * dst_stride;
        for x in 0..dst_width {
            let source_x = (x * src_width / dst_width).min(src_width - 1);
            let from = from_row + source_x * 2;
            let to = to_row + x * 2;
            dst[to..to + 2].copy_from_slice(&src[from..from + 2]);
        }
    }
    true
}

/// Copies the panel picture into an RGB565 frame, 1:1 on the panel and nearest neighbour
/// otherwise. Both sides carry the high byte first ([`rgb565`]), so the two bytes travel as
/// they are.
fn blit_rgb565(src: &[u8], dst: &mut [u8], dst_width: usize, dst_height: usize) {
    if src.len() < REMOTE_BYTES || dst.len() < dst_width * dst_height * 2 {
        return;
    }
    if dst_width == REMOTE_WIDTH && dst_height == REMOTE_HEIGHT {
        dst[..REMOTE_BYTES].copy_from_slice(&src[..REMOTE_BYTES]);
        return;
    }
    for y in 0..dst_height {
        let src_row = y * REMOTE_HEIGHT / dst_height;
        for x in 0..dst_width {
            let src_column = x * REMOTE_WIDTH / dst_width;
            let from = (src_row * REMOTE_WIDTH + src_column) * 2;
            let at = (y * dst_width + x) * 2;
            dst[at..at + 2].copy_from_slice(&src[from..from + 2]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The browser-picture tests publish to the shared remote frame, so they must not overlap.
    static REMOTE_FRAME_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn a_lane_publishes_room_and_refuses_a_full_push_whole() {
        let lane = Lane::<u16, 4>::new(0);
        assert_eq!(lane.room(), 4);
        assert!(lane.try_push(&[1, 2, 3]));
        assert_eq!(lane.pending(), 3);
        assert_eq!(lane.room(), 1);
        assert!(!lane.try_push(&[4, 5]), "a batch that does not fit entered");
        assert_eq!(lane.pending(), 3, "the refused batch partly entered");
        assert_eq!(lane.dropped(), 1);
        let mut out = [0u16; 2];
        let mut last = 0;
        assert_eq!(lane.take_next(&mut out, &mut last), 2);
        assert_eq!(out, [1, 2]);
        assert_eq!(lane.room(), 3);
        assert!(lane.try_push(&[4, 5, 6]));
        let head = lane.head();
        lane.advance(head);
        assert_eq!(lane.pending(), 0);
        assert_eq!(lane.pending_since(2), 0);
    }

    #[test]
    fn tiers_round_trip_their_ids_and_the_unlimited_tier_has_no_ceilings() {
        for tier in ResourceTier::ALL {
            assert_eq!(ResourceTier::from_id(tier.id()), Some(tier));
            assert_eq!(ResourceTier::from_index(tier.index()), Some(tier));
            if tier == ResourceTier::Unlimited {
                assert!(BudgetTable::of(DEFAULT_BUDGETS.device, tier).is_unlimited());
                assert!(BudgetTable::of(DEFAULT_BUDGETS.upload, tier).is_unlimited());
            }
        }
        assert_eq!(ResourceTier::from_id("fast"), None);
        assert_eq!(ResourceTier::from_index(9), None);
        assert_eq!(ResourceTier::DEFAULT, ResourceTier::Medium);
    }

    #[test]
    fn the_first_frame_is_allowed_and_a_later_one_waits_for_its_debt() {
        let budget = StreamBudget {
            bytes_per_second: 10_000,
            work_ms_per_second: 100,
        };
        let mut ledger = StreamLedger::new();
        assert!(ledger.admit(budget, 0), "the first frame is always allowed");
        ledger.charge(budget, 10_000, 100, 0);
        assert!(!ledger.admit(budget, 999));
        assert!(ledger.admit(budget, 1_000));
        assert!(
            ledger.admit(budget, 2_000),
            "the cleared balance stays ready"
        );
    }

    #[test]
    fn both_budget_axes_gate_and_unconstrained_axes_are_ignored() {
        let bytes_only = StreamBudget {
            bytes_per_second: 10_000,
            work_ms_per_second: 0,
        };
        let mut ledger = StreamLedger::new();
        assert!(ledger.admit(bytes_only, 0));
        ledger.charge(bytes_only, 5_000, 999, 0);
        assert!(!ledger.admit(bytes_only, 499));
        assert!(ledger.admit(bytes_only, 500));

        let work_only = StreamBudget {
            bytes_per_second: 0,
            work_ms_per_second: 100,
        };
        let mut ledger = StreamLedger::new();
        assert!(ledger.admit(work_only, 0));
        ledger.charge(work_only, 48_000, 100, 0);
        assert!(!ledger.admit(work_only, 999));
        assert!(ledger.admit(work_only, 1_000));

        let both = StreamBudget {
            bytes_per_second: 10_000,
            work_ms_per_second: 100,
        };
        let mut ledger = StreamLedger::new();
        assert!(ledger.admit(both, 0));
        ledger.charge(both, 5_000, 100, 0);
        assert!(
            !ledger.admit(both, 500),
            "bytes cleared but work is still owed"
        );
        assert!(ledger.admit(both, 1_000));
    }

    #[test]
    fn unused_credit_is_capped_at_one_second_and_cannot_bank_idle_time() {
        let budget = StreamBudget {
            bytes_per_second: 10_000,
            work_ms_per_second: 0,
        };
        let mut ledger = StreamLedger::new();
        assert!(ledger.admit(budget, 0));
        ledger.charge(budget, 5_000, 0, 0);
        assert!(ledger.admit(budget, 500), "five hundred bytes still owed");
        assert!(ledger.admit(budget, 10_000));
        ledger.charge(budget, 20_000, 0, 10_000);
        assert!(
            !ledger.admit(budget, 10_999),
            "idle time earns at most one second of credit"
        );
        assert!(ledger.admit(budget, 11_000));
    }

    #[test]
    fn a_zero_charge_still_waits_for_the_measured_work_axis() {
        let budget = StreamBudget {
            bytes_per_second: 0,
            work_ms_per_second: 100,
        };
        let mut ledger = StreamLedger::new();
        assert!(ledger.admit(budget, 0));
        ledger.charge(budget, 0, 25, 0);
        assert!(!ledger.admit(budget, 249));
        assert!(ledger.admit(budget, 250));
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
    fn a_fifo_take_reads_in_order_and_skips_overwritten_items() {
        let lane: Lane<u8, 8> = Lane::new(0);
        lane.push(&[1, 2, 3, 4, 5, 6]);
        let mut out = [0u8; 3];
        let mut last = 0;
        assert_eq!(lane.take_next(&mut out, &mut last), 3);
        assert_eq!(&out[..3], &[1, 2, 3]);
        assert_eq!(lane.take_next(&mut out, &mut last), 3);
        assert_eq!(&out[..3], &[4, 5, 6]);
        assert_eq!(lane.take_next(&mut out, &mut last), 0);
        lane.push(&[7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17]);
        assert_eq!(lane.take_next(&mut out, &mut last), 3);
        assert_eq!(&out[..3], &[10, 11, 12], "oldest overwritten items skipped");
        assert!(lane.dropped() > 0);
    }

    #[test]
    fn a_committed_fifo_take_reads_checked_appends_in_order() {
        let lane: Lane<u8, 8> = Lane::new(0);
        assert!(lane.try_push(&[1, 2, 3]));
        let mut out = [0u8; 2];
        let mut last = 0;
        assert_eq!(lane.take_next_committed(&mut out, &mut last), 2);
        assert_eq!(&out, &[1, 2]);
        assert!(lane.try_push(&[4, 5]));
        assert_eq!(lane.take_next_committed(&mut out, &mut last), 2);
        assert_eq!(&out, &[3, 4]);
        assert_eq!(lane.take_next_committed(&mut out, &mut last), 1);
        assert_eq!(out[0], 5);
        assert_eq!(lane.pending(), 0);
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
        release(WANT_VIDEO);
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
    fn the_sensors_high_byte_is_the_red_half() {
        // The DVP bus sends 0xf8 first for pure red. Read the other way round the same two
        // bytes are a dark blue-green, which is what turned every picture into chroma noise.
        assert_eq!(rgb565(&[0xf8, 0x00], 0), (255, 0, 0));
        assert_eq!(rgb565(&[0x00, 0x1f], 0), (0, 0, 255));
    }

    #[test]
    fn the_remote_only_lane_leaves_the_sensor_untouched() {
        assert_eq!(CameraPaint::of(WANT_REMOTE), CameraPaint::RemoteOnly);
        assert!(!CameraPaint::of(WANT_REMOTE).touches_sensor());
        assert!(CameraPaint::of(WANT_REMOTE).overlays_remote());
        assert!(CameraPaint::of(WANT_VIDEO).touches_sensor());
        assert!(!CameraPaint::of(WANT_VIDEO).overlays_remote());
        assert_eq!(
            CameraPaint::of(WANT_VIDEO | WANT_REMOTE),
            CameraPaint::Stream { remote: true }
        );
        assert!(CameraPaint::of(WANT_VIDEO | WANT_REMOTE).overlays_remote());
        assert_eq!(CameraPaint::of(0), CameraPaint::Preview);
        assert!(CameraPaint::of(WANT_MIC).touches_sensor());
    }

    #[test]
    fn the_browser_picture_reaches_the_glass_in_the_panels_byte_order() {
        // A grey pixel repeated is symmetric under a byte swap; 0x1082 is not.
        let mut src = alloc::vec![0u8; REMOTE_BYTES];
        src[..2].copy_from_slice(&[0x10, 0x82]);
        let mut frame = alloc::vec![0u8; REMOTE_BYTES];
        blit_rgb565(&src, &mut frame, REMOTE_WIDTH, REMOTE_HEIGHT);
        assert_eq!(&frame[..2], &[0x10, 0x82], "the picture reaches the glass");
        assert_ne!(
            &frame[..2],
            &[0x82, 0x10],
            "the panel takes the high byte first"
        );
        let mut half = [0u8; 2 * 2 * 2];
        blit_rgb565(&src, &mut half, 2, 2);
        assert_eq!(&half[..2], &[0x10, 0x82], "a smaller panel scales the same");
    }

    #[test]
    fn the_device_picture_scales_to_a_preset_geometry() {
        let src = [0u8; 32 * 16 * 2];
        let mut out = [0u8; 2_048];
        let len = encode_jpeg565_scaled(
            &src,
            32,
            16,
            JpegSettings {
                width: 16,
                height: 8,
                quality: 60,
                gray: false,
            },
            &mut out,
        )
        .expect("fits");
        let sof = out[..len]
            .windows(2)
            .position(|pair| pair == [0xff, 0xc0])
            .expect("a baseline header");
        assert_eq!(&out[sof + 5..sof + 10], &[0, 8, 0, 16, 3]);
    }

    #[test]
    fn camera_settings_accept_only_presets_and_clamp_quality() {
        assert!(valid_video_geometry(160, 120));
        assert!(!valid_video_geometry(200, 150));
        assert!(!set_camera_geometry(200, 150));
        assert_eq!(
            (camera_output_width(), camera_output_height()),
            (CAMERA_WIDTH, CAMERA_HEIGHT)
        );
        set_camera_quality(100);
        assert_eq!(camera_quality(), 100);
        set_camera_quality(101);
        assert_eq!(camera_quality(), CAMERA_QUALITY_MAX);
        set_camera_quality(1);
        assert_eq!(camera_quality(), CAMERA_QUALITY_MIN);
        set_camera_gray(true);
        assert!(camera_gray());
        set_camera_gray(false);
        assert!(!camera_gray());
        set_camera_quality(CAMERA_QUALITY_DEFAULT);
    }

    #[test]
    fn a_full_size_quality_100_frame_fits_the_camera_cap() {
        let (width, height) = (CAMERA_WIDTH, CAMERA_HEIGHT);
        let mut src = alloc::vec![0u8; width * height * 2];
        let mut seed = 1u32;
        for pixel in src.as_chunks_mut::<2>().0 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *pixel = ((seed >> 16) as u16).to_be_bytes();
        }
        let mut out = alloc::vec![0u8; CAMERA_MAX_BYTES];
        let len = encode_jpeg565_scaled(
            &src,
            width,
            height,
            JpegSettings {
                width,
                height,
                quality: CAMERA_QUALITY_MAX,
                gray: false,
            },
            &mut out,
        )
        .expect("quality 100 fits the camera frame cap");
        assert!(
            len > 128 * 1_024 && len <= CAMERA_MAX_BYTES,
            "worst-case quality 100 frame len {len}"
        );
    }

    #[test]
    fn a_smaller_browser_jpeg_scales_onto_the_panel() {
        let _serial = REMOTE_FRAME_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (width, height) = (160, 120);
        let mut rgb = alloc::vec![0u8; width * height * 2];
        for y in 0..height {
            for x in 0..width {
                let pixel: u16 = if y < height / 2 { 0x07e0 } else { 0x001f };
                let at = (y * width + x) * 2;
                rgb[at..at + 2].copy_from_slice(&pixel.to_be_bytes());
            }
        }
        let mut jpeg = alloc::vec![0u8; REMOTE_JPEG_MAX];
        let len = encode_jpeg565_scaled(
            &rgb,
            width,
            height,
            JpegSettings {
                width,
                height,
                quality: 60,
                gray: false,
            },
            &mut jpeg,
        )
        .expect("fits the lane cap");
        let mut decoded = alloc::vec![0u8; REMOTE_RGB_BYTES];
        assert!(publish_remote_jpeg(
            &jpeg[..len],
            width,
            height,
            &mut decoded
        ));
        let mut out = alloc::vec![0u8; REMOTE_BYTES];
        assert_eq!(remote_frame().copy(&mut out), Some(REMOTE_BYTES));
        let top = &out[REMOTE_WIDTH * 4..][..2];
        let bottom = &out[REMOTE_WIDTH * 2 * (REMOTE_HEIGHT - 4)..][..2];
        assert!(
            top[0] < 8 && top[1] > 24,
            "the upper half stayed green: {top:?}"
        );
        assert!(
            bottom[0] < 8 && bottom[1] & 0x1f > 24,
            "the lower half stayed blue: {bottom:?}"
        );
    }

    #[test]
    fn a_grey_browser_jpeg_decodes_into_the_remote_frame() {
        let _serial = REMOTE_FRAME_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (width, height) = (160, 120);
        let rgb = alloc::vec![0u8; width * height * 2];
        let mut jpeg = alloc::vec![0u8; REMOTE_JPEG_MAX];
        let len = encode_jpeg565_scaled(
            &rgb,
            width,
            height,
            JpegSettings {
                width,
                height,
                quality: 60,
                gray: true,
            },
            &mut jpeg,
        )
        .expect("fits");
        let mut decoded = alloc::vec![0u8; REMOTE_RGB_BYTES];
        assert!(publish_remote_jpeg(
            &jpeg[..len],
            width,
            height,
            &mut decoded
        ));
    }

    #[test]
    fn a_browser_jpeg_decodes_into_the_remote_frame() {
        let _serial = REMOTE_FRAME_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut rgb = alloc::vec![0u8; REMOTE_WIDTH * REMOTE_HEIGHT * 2];
        for y in 0..REMOTE_HEIGHT {
            for x in 0..REMOTE_WIDTH {
                let pixel: u16 = if x < REMOTE_WIDTH / 2 { 0xf800 } else { 0x001f };
                let at = (y * REMOTE_WIDTH + x) * 2;
                rgb[at..at + 2].copy_from_slice(&pixel.to_be_bytes());
            }
        }
        let mut jpeg = alloc::vec![0u8; REMOTE_JPEG_MAX];
        let len = encode_jpeg565(&rgb, REMOTE_WIDTH, REMOTE_HEIGHT, 1, 60, &mut jpeg)
            .expect("fits the lane cap");
        let mut decoded = alloc::vec![0u8; REMOTE_RGB_BYTES];
        assert!(publish_remote_jpeg(
            &jpeg[..len],
            REMOTE_WIDTH,
            REMOTE_HEIGHT,
            &mut decoded
        ));
        let mut out = alloc::vec![0u8; REMOTE_BYTES];
        assert_eq!(remote_frame().copy(&mut out), Some(REMOTE_BYTES));
        let left = &out[(REMOTE_HEIGHT / 2 * REMOTE_WIDTH + REMOTE_WIDTH / 4) * 2..][..2];
        let right = &out[(REMOTE_HEIGHT / 2 * REMOTE_WIDTH + REMOTE_WIDTH * 3 / 4) * 2..][..2];
        let (lr, lb) = (left[0] >> 3, left[1] & 0x1f);
        let (rr, rb) = (right[0] >> 3, right[1] & 0x1f);
        assert!(lr > 28 && lb < 3, "the left half decoded red: {left:?}");
        assert!(rr < 3 && rb > 28, "the right half decoded blue: {right:?}");
        assert!(
            !publish_remote_jpeg(b"not a jpeg", REMOTE_WIDTH, REMOTE_HEIGHT, &mut decoded),
            "bytes that do not decode are refused"
        );
        let mut tiny = alloc::vec![0u8; 16 * 16 * 2];
        for pixel in tiny.as_chunks_mut::<2>().0 {
            pixel.copy_from_slice(&0xf800u16.to_be_bytes());
        }
        let mut wrong = alloc::vec![0u8; REMOTE_JPEG_MAX];
        let len = encode_jpeg565(&tiny, 16, 16, 1, 60, &mut wrong).expect("fits");
        assert!(
            !publish_remote_jpeg(&wrong[..len], REMOTE_WIDTH, REMOTE_HEIGHT, &mut decoded),
            "a picture that is not the browser's geometry is refused"
        );
    }

    #[test]
    fn a_sensor_frame_scales_two_for_two_into_a_panel_band() {
        let (src_width, src_height) = (160usize, 120usize);
        let mut src = alloc::vec![0u8; src_width * src_height * 2];
        for y in 0..src_height {
            for x in 0..src_width {
                let value = ((y * src_width + x) as u16).to_be_bytes();
                let at = (y * src_width + x) * 2;
                src[at..at + 2].copy_from_slice(&value);
            }
        }
        let top = 48usize;
        let mut band = alloc::vec![0u8; 320 * 24 * 2];
        assert!(scale_rgb565_into_band(
            &src, src_width, src_height, &mut band, 320, 240, top
        ));
        for row in 0..24 {
            let source_y = (top + row) / 2;
            for x in 0..320 {
                let source_x = x / 2;
                let expected = (source_y * src_width + source_x) as u16;
                let at = (row * 320 + x) * 2;
                let got = u16::from_be_bytes([band[at], band[at + 1]]);
                assert_eq!(got, expected, "row {row} column {x}");
            }
        }
        assert!(!scale_rgb565_into_band(
            &src,
            src_width,
            src_height,
            &mut band[..321 * 2],
            320,
            240,
            0
        ));
    }

    #[test]
    fn a_same_size_picture_copies_each_band_unchanged() {
        let (width, height) = (REMOTE_WIDTH, REMOTE_HEIGHT);
        let src: alloc::vec::Vec<u8> = (0..width * height * 2)
            .map(|index| (index % 251) as u8)
            .collect();
        let top = 216usize;
        let mut band = alloc::vec![0u8; width * 24 * 2];
        assert!(scale_rgb565_into_band(
            &src, width, height, &mut band, width, height, top
        ));
        let from = top * width * 2;
        assert_eq!(&band[..], &src[from..from + width * 24 * 2]);
    }
}
