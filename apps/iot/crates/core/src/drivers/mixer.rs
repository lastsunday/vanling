//! A fixed-point mixer: independent PCM streams, one-shot sources, and one 48 kHz output.
//! Everything the feed path runs is integer, allocation-free and bounded by a small frame.

use alloc::alloc::{Layout, alloc_zeroed, handle_alloc_error};
use alloc::boxed::Box;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::drivers::audio::wave_level;
use crate::drivers::media::Lane;
use crate::drivers::playback::SampleSource;

/// Two seconds at 16 kHz: a full file prefill.
pub const STREAM_RING_SAMPLES: usize = 32_768;
/// A fixed pool of independent PCM streams.
pub const MAX_STREAMS: usize = 8;
/// Peak columns the output keeps for the footer's playback waveform.
pub use iot_ui_core::drivers::mixer::PLAYBACK_PEAK_COLUMNS;
/// One-shot sources may sound over streams and each other.
pub const MAX_SOURCES: usize = 4;
/// One feed slice at 48 kHz.
pub const MIX_FRAME: usize = 240;
/// The power amp clips before the DAC reaches unity; this is the existing headroom.
pub const DEFAULT_PEAK: i32 = 23_000;
/// Ten milliseconds at 48 kHz: the shortest fade that hides a step without sounding slow.
const RAMP_SAMPLES: u32 = 480;
/// Three seconds of an empty stream releases its gain ramp.
const SILENCE_RELEASE_SAMPLES: u32 = 48_000;
const UNITY: i32 = 1 << 16;
const STEP: u32 = 3;

/// The loudest sample the bus may carry and the gain/fade length in output samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MixLimits {
    pub peak: i32,
    pub ramp_samples: u32,
}

impl MixLimits {
    pub const DEFAULT: Self = Self {
        peak: DEFAULT_PEAK,
        ramp_samples: RAMP_SAMPLES,
    };
}

impl Default for MixLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One stream's heap ring and the cut counter the control side publishes.
struct StreamRing {
    lane: Lane<i16, STREAM_RING_SAMPLES>,
    flush: AtomicU32,
    cut: AtomicU32,
    rejected: AtomicU32,
    flushes: AtomicU32,
    underruns: AtomicU32,
    underrun_samples: AtomicU32,
}

impl StreamRing {
    /// # Safety
    /// All-zero bytes are the intended initial value of the ring and its counters.
    unsafe fn alloc_zeroed() -> &'static Self {
        let layout = Layout::new::<Self>();
        // SAFETY: the caller warrants zero is valid for this type.
        let raw = unsafe { alloc_zeroed(layout) }.cast::<Self>();
        if raw.is_null() {
            handle_alloc_error(layout);
        }
        // SAFETY: the allocation is leaked and bounded by `MAX_STREAMS`; zero is a valid ring.
        unsafe { &*raw }
    }

    fn pending(&self) -> usize {
        // Flushed items still occupy the ring until the feed advances its read cursor on the
        // next fill, so the producer never overwrites a slice the feed may still be copying.
        self.lane.pending()
    }

    fn room(&self) -> usize {
        STREAM_RING_SAMPLES.saturating_sub(self.pending())
    }

    fn push(&self, samples: &[i16]) -> bool {
        if samples.len() > self.room() {
            self.rejected.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        self.lane.push(samples);
        true
    }

    /// Cuts everything queued without counting as a caller-requested flush.
    fn reset(&self) {
        let head = self.lane.head();
        self.cut.store(head, Ordering::Release);
        self.lane.advance(head);
    }

    fn flush(&self) {
        self.cut.store(self.lane.head(), Ordering::Release);
        self.flush.fetch_add(1, Ordering::Release);
        self.flushes.fetch_add(1, Ordering::Relaxed);
    }

    fn generation(&self) -> u32 {
        self.flush.load(Ordering::Acquire)
    }

    fn cut(&self) -> u32 {
        self.cut.load(Ordering::Acquire)
    }

    fn behind(&self, last: u32) -> usize {
        self.lane.behind(last)
    }

    fn advance(&self, cursor: u32) {
        self.lane.advance(cursor);
    }

    fn take(&self, out: &mut [i16], last: &mut u32) -> usize {
        self.lane.take_next_committed(out, last)
    }

    fn underrun(&self, samples: u32) {
        self.underruns.fetch_add(1, Ordering::Relaxed);
        self.underrun_samples.fetch_add(samples, Ordering::Relaxed);
    }
}

/// A producer's handle on one stream: push PCM and cut what was already queued.
#[derive(Clone, Copy)]
pub struct MixHandle {
    slot: usize,
    ring: &'static StreamRing,
}

impl MixHandle {
    /// Samples still accepted without dropping or overwriting queued audio.
    pub fn room(&self) -> usize {
        self.ring.room()
    }

    /// Samples queued and not yet consumed by the feed.
    pub fn pending(&self) -> usize {
        self.ring.pending()
    }

    /// Refuses a write that would overtake unread samples; returns whether it was queued.
    pub fn push(&self, samples: &[i16]) -> bool {
        self.ring.push(samples)
    }

    pub fn flush(&self) {
        self.ring.flush();
    }
}

/// A gain ramp in Q16; a change takes `ramp_samples` output samples.
#[derive(Clone, Copy)]
struct Gain {
    current: i32,
    target: i32,
    step: i32,
    left: u32,
}

impl Gain {
    const SILENT: Self = Self {
        current: 0,
        target: UNITY,
        step: 0,
        left: 0,
    };

    fn set(&mut self, target: i32, ramp_samples: u32) {
        self.target = target;
        if ramp_samples == 0 {
            self.current = target;
            self.left = 0;
            self.step = 0;
        } else {
            self.left = ramp_samples;
            self.step = (target - self.current) / ramp_samples as i32;
        }
    }

    fn start(&mut self, target: i32, ramp_samples: u32) {
        self.current = 0;
        self.set(target, ramp_samples);
    }

    fn next(&mut self) -> i32 {
        if self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.current = self.target;
            } else {
                self.current += self.step;
            }
        }
        self.current
    }
}

/// Enough input samples for one output chunk at 3x.
const CHANNEL_SCRATCH: usize = MIX_FRAME.div_ceil(3);

#[derive(Clone, Copy)]
struct StreamChannel {
    ring: Option<&'static StreamRing>,
    ramp: u32,
    stopping: bool,
    flowing: bool,
    releasing: bool,
    flushing: bool,
    silent: u32,
    last: u32,
    at: usize,
    len: usize,
    phase: u32,
    previous: i16,
    current: i16,
    seen_flush: u32,
    level: i32,
    gain: Gain,
    /// Samples that must be queued before this channel starts consuming; zero starts at once.
    start_pending: u32,
    scratch: [i16; CHANNEL_SCRATCH],
}

impl StreamChannel {
    const fn new() -> Self {
        Self {
            ring: None,
            ramp: 0,
            stopping: false,
            flowing: false,
            releasing: false,
            flushing: false,
            silent: 0,
            last: 0,
            at: 0,
            len: 0,
            phase: 0,
            previous: 0,
            current: 0,
            seen_flush: 0,
            level: UNITY,
            gain: Gain::SILENT,
            start_pending: 0,
            scratch: [0; CHANNEL_SCRATCH],
        }
    }

    fn attach(&mut self, ring: &'static StreamRing, ramp: u32) {
        *self = Self::new();
        self.ring = Some(ring);
        self.ramp = ramp;
        self.last = ring.cut();
        self.seen_flush = ring.generation();
    }

    fn detach(&mut self) -> Option<&'static StreamRing> {
        let ring = self.ring.take();
        *self = Self::new();
        ring
    }

    fn stop(&mut self) {
        self.stopping = true;
        self.gain.set(0, self.ramp);
    }

    fn stopped(&self) -> bool {
        self.stopping && self.gain.left == 0
    }

    fn idle(&self) -> bool {
        match self.ring {
            None => true,
            Some(ring) => {
                !self.stopping
                    && !self.flowing
                    && !self.releasing
                    && !self.flushing
                    && self.at == self.len
                    && ring.behind(self.last) == 0
                    && self.current == 0
                    && self.previous == 0
            }
        }
    }

    fn fill(&mut self, out: &mut [i16]) -> u32 {
        let Some(ring) = self.ring else {
            out.fill(0);
            return 0;
        };
        let generation = ring.generation();
        if generation != self.seen_flush {
            self.seen_flush = generation;
            self.last = ring.cut();
            ring.advance(self.last);
            self.at = 0;
            self.len = 0;
            self.phase = 0;
            if self.stopping {
                self.flushing = false;
            } else if self.ramp > 0 && self.flowing && (self.current != 0 || self.previous != 0) {
                // Fade the held sample out before letting the new position fade in.
                self.previous = self.current;
                self.releasing = false;
                self.silent = 0;
                self.flushing = true;
                self.gain.set(0, self.ramp);
            } else {
                self.flowing = false;
                self.releasing = false;
                self.flushing = false;
                self.silent = 0;
                self.previous = 0;
                self.current = 0;
                self.gain = Gain::SILENT;
            }
        }
        let mut consumed = 0u32;
        for slot in out.iter_mut() {
            if self.flushing {
                let gain = self.gain.next();
                *slot = ((i32::from(self.current) * gain) >> 16) as i16;
                if self.gain.left == 0 {
                    self.flushing = false;
                    self.flowing = false;
                    self.releasing = false;
                    self.silent = 0;
                    self.previous = 0;
                    self.current = 0;
                    self.gain = Gain::SILENT;
                }
                continue;
            }
            if self.phase == 0 {
                if self.at == self.len {
                    self.at = 0;
                    // A buffered stream waits for its prefill target before consuming; the
                    // gate is checked against unread samples so a short file can clear it.
                    if !self.flowing
                        && self.start_pending > 0
                        && ring.behind(self.last) < self.start_pending as usize
                    {
                        self.len = 0;
                    } else {
                        if self.start_pending > 0 && !self.flowing {
                            self.start_pending = 0;
                        }
                        self.len = ring.take(&mut self.scratch, &mut self.last);
                    }
                }
                if self.at < self.len {
                    if !self.flowing {
                        self.start_pending = 0;
                        self.flowing = true;
                        self.silent = 0;
                        self.gain.start(self.level, self.ramp);
                    } else if self.releasing {
                        self.releasing = false;
                        self.silent = 0;
                        self.gain.set(self.level, self.ramp);
                    } else {
                        if self.silent > 0 {
                            ring.underrun(self.silent);
                            self.silent = 0;
                        }
                    }
                    self.previous = self.current;
                    self.current = self.scratch[self.at];
                    self.at += 1;
                    consumed += 1;
                } else {
                    // A gap holds the last sample; a step to zero is an audible click.
                    self.previous = self.current;
                    if !self.stopping && self.flowing && !self.releasing && !self.flushing {
                        self.silent = self.silent.saturating_add(1);
                        if self.silent > SILENCE_RELEASE_SAMPLES {
                            if self.ramp == 0 {
                                self.flowing = false;
                                self.gain = Gain::SILENT;
                                self.previous = 0;
                                self.current = 0;
                            } else {
                                self.releasing = true;
                                self.gain.set(0, self.ramp);
                            }
                        }
                    }
                }
            }
            let delta = i32::from(self.current) - i32::from(self.previous);
            let value = i32::from(self.previous) + delta * self.phase as i32 / STEP as i32;
            let gain = if self.flowing || self.stopping {
                self.gain.next()
            } else {
                0
            };
            *slot = ((value * gain) >> 16).clamp(-32_768, 32_767) as i16;
            if self.releasing && self.gain.left == 0 {
                self.flowing = false;
                self.releasing = false;
                self.gain = Gain::SILENT;
                self.previous = 0;
                self.current = 0;
            }
            self.phase = (self.phase + 1) % STEP;
        }
        consumed
    }
}

fn release(spare: &mut [Option<&'static StreamRing>; MAX_STREAMS], ring: &'static StreamRing) {
    if let Some(slot) = spare.iter_mut().find(|slot| slot.is_none()) {
        *slot = Some(ring);
    }
}

struct MixerState {
    channels: [StreamChannel; MAX_STREAMS],
    spare: [Option<&'static StreamRing>; MAX_STREAMS],
    sources: [Option<Box<dyn SampleSource>>; MAX_SOURCES],
    limits: MixLimits,
    sum: [i32; MIX_FRAME],
    scratch: [i16; MIX_FRAME],
    taken: u32,
    peaks: [u8; PLAYBACK_PEAK_COLUMNS],
    peak_cursor: u8,
    peaks_filled: u8,
}

impl MixerState {
    const fn new(limits: MixLimits) -> Self {
        Self {
            channels: [StreamChannel::new(); MAX_STREAMS],
            spare: [None; MAX_STREAMS],
            sources: [const { None }; MAX_SOURCES],
            limits,
            sum: [0; MIX_FRAME],
            scratch: [0; MIX_FRAME],
            taken: 0,
            peaks: [0; PLAYBACK_PEAK_COLUMNS],
            peak_cursor: 0,
            peaks_filled: 0,
        }
    }

    fn fill(&mut self, out: &mut [i16]) -> bool {
        if self.done() {
            out.fill(0);
            return false;
        }
        let Self {
            channels,
            spare,
            sources,
            limits,
            sum,
            scratch,
            taken,
            peaks,
            peak_cursor,
            peaks_filled,
        } = self;
        for chunk in out.chunks_mut(MIX_FRAME) {
            let len = chunk.len();
            sum[..len].fill(0);
            for channel in channels.iter_mut() {
                let consumed = channel.fill(&mut scratch[..len]);
                *taken = taken.wrapping_add(consumed);
                if channel.stopped()
                    && let Some(ring) = channel.detach()
                {
                    release(spare, ring);
                }
                for (acc, &sample) in sum[..len].iter_mut().zip(&scratch[..len]) {
                    *acc = acc.saturating_add(i32::from(sample));
                }
            }
            for slot in sources.iter_mut() {
                let Some(source) = slot.as_mut() else {
                    continue;
                };
                let filled = source.fill(&mut scratch[..len]).min(len);
                for (acc, &sample) in sum[..filled].iter_mut().zip(&scratch[..filled]) {
                    *acc = acc.saturating_add(i32::from(sample));
                }
                if source.done() {
                    *slot = None;
                }
            }
            let peak = limits.peak.clamp(0, i32::from(i16::MAX));
            let mut loudest = 0u16;
            for (slot, &sample) in chunk.iter_mut().zip(&sum[..len]) {
                let limited = sample.clamp(-peak, peak) as i16;
                *slot = limited;
                loudest = loudest.max(limited.unsigned_abs());
            }
            peaks[*peak_cursor as usize] = wave_level(loudest);
            *peak_cursor = ((usize::from(*peak_cursor) + 1) % PLAYBACK_PEAK_COLUMNS) as u8;
            *peaks_filled = (*peaks_filled + 1).min(PLAYBACK_PEAK_COLUMNS as u8);
        }
        true
    }

    fn done(&self) -> bool {
        self.sources.iter().all(Option::is_none) && self.channels.iter().all(StreamChannel::idle)
    }
}

/// The bus the speaker sees. Every entry is serialized by the shared output lock.
pub struct Mixer {
    state: UnsafeCell<MixerState>,
}

// SAFETY: the output lock is the only entry; feed and control never touch the state together.
unsafe impl Sync for Mixer {}

impl Mixer {
    pub const fn new() -> Self {
        Self::with_limits(MixLimits::DEFAULT)
    }

    pub const fn with_limits(limits: MixLimits) -> Self {
        Self {
            state: UnsafeCell::new(MixerState::new(limits)),
        }
    }

    fn state_ptr(&self) -> *mut MixerState {
        self.state.get()
    }

    /// Claims a stream channel; `None` when all are in use.
    pub fn open(&self) -> Option<MixHandle> {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &mut *self.state_ptr() };
        let slot = state
            .channels
            .iter()
            .position(|channel| channel.ring.is_none())
            .or_else(|| {
                state
                    .channels
                    .iter()
                    .position(|channel| channel.stopping && channel.ring.is_some())
            })?;
        if let Some(ring) = state.channels[slot].detach() {
            release(&mut state.spare, ring);
        }
        let ring = state
            .spare
            .iter_mut()
            .find_map(|slot| slot.take())
            .unwrap_or_else(|| {
                // SAFETY: zero is a silent sample and the ring's counters start at zero.
                unsafe { StreamRing::alloc_zeroed() }
            });
        ring.reset();
        state.channels[slot].attach(ring, state.limits.ramp_samples);
        Some(MixHandle { slot, ring })
    }

    pub fn close(&self, handle: MixHandle) {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &mut *self.state_ptr() };
        let ramp = state.limits.ramp_samples;
        let mut released = None;
        if let Some(channel) = state.channels.get_mut(handle.slot)
            && !channel.stopping
            && channel
                .ring
                .is_some_and(|ring| core::ptr::eq(ring, handle.ring))
        {
            if ramp == 0 {
                released = channel.detach();
            } else {
                channel.stop();
            }
        }
        if let Some(ring) = released {
            release(&mut state.spare, ring);
        }
    }

    /// Adds a one-shot source; `None` when every slot is sounding.
    pub fn add_source(&self, source: Box<dyn SampleSource>) -> Option<usize> {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &mut *self.state_ptr() };
        let (index, slot) = state
            .sources
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.is_none())?;
        *slot = Some(source);
        Some(index)
    }

    /// Whether any one-shot source still occupies a slot.
    pub fn has_sources(&self) -> bool {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &*self.state_ptr() };
        state.sources.iter().any(Option::is_some)
    }

    pub fn remove_source(&self, index: usize) {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &mut *self.state_ptr() };
        if let Some(slot) = state.sources.get_mut(index) {
            *slot = None;
        }
    }

    /// Requires at least `samples` unread input before a channel starts playing; zero clears
    /// the gate, including for a file shorter than its prefill target.
    pub fn set_start_pending(&self, handle: MixHandle, samples: usize) {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &mut *self.state_ptr() };
        if let Some(channel) = state.channels.get_mut(handle.slot)
            && !channel.stopping
            && channel
                .ring
                .is_some_and(|ring| core::ptr::eq(ring, handle.ring))
        {
            channel.start_pending = samples.min(STREAM_RING_SAMPLES) as u32;
        }
    }

    /// Sets a channel's gain in Q16; the ramp is in output samples.
    pub fn set_gain(&self, handle: MixHandle, gain_q16: i32, ramp_samples: u32) {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &mut *self.state_ptr() };
        if let Some(channel) = state.channels.get_mut(handle.slot)
            && !channel.stopping
            && channel
                .ring
                .is_some_and(|ring| core::ptr::eq(ring, handle.ring))
        {
            channel.level = gain_q16;
            if channel.flowing && !channel.releasing {
                channel.gain.set(gain_q16, ramp_samples);
            }
        }
    }

    /// Fills `out`; returns its length while any channel or source was active.
    pub fn fill(&self, out: &mut [i16]) -> usize {
        // SAFETY: the output lock serializes every access.
        if unsafe { &mut *self.state_ptr() }.fill(out) {
            out.len()
        } else {
            0
        }
    }

    pub fn done(&self) -> bool {
        // SAFETY: the output lock serializes every access.
        unsafe { &*self.state_ptr() }.done()
    }

    /// Input samples consumed across every stream, for the wire-rate query.
    pub fn taken(&self) -> u32 {
        // SAFETY: the output lock serializes every access.
        unsafe { &*self.state_ptr() }.taken
    }

    /// The newest output peaks, oldest first, as linear peak fractions for the footer wave.
    pub fn peaks(&self) -> [u8; PLAYBACK_PEAK_COLUMNS] {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &*self.state_ptr() };
        let mut out = [0u8; PLAYBACK_PEAK_COLUMNS];
        let filled = usize::from(state.peaks_filled);
        let oldest = if filled == PLAYBACK_PEAK_COLUMNS {
            usize::from(state.peak_cursor)
        } else {
            0
        };
        for (index, slot) in out.iter_mut().enumerate() {
            if index >= filled {
                break;
            }
            *slot = state.peaks[(oldest + index) % PLAYBACK_PEAK_COLUMNS];
        }
        out
    }

    /// PCM pushes refused because a stream ring was full.
    pub fn rejected(&self) -> u32 {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &*self.state_ptr() };
        state
            .channels
            .iter()
            .filter_map(|channel| channel.ring)
            .chain(state.spare.iter().flatten().copied())
            .map(|ring| ring.rejected.load(Ordering::Relaxed))
            .sum()
    }

    /// Caller-requested flushes across every stream.
    pub fn flushes(&self) -> u32 {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &*self.state_ptr() };
        state
            .channels
            .iter()
            .filter_map(|channel| channel.ring)
            .chain(state.spare.iter().flatten().copied())
            .map(|ring| ring.flushes.load(Ordering::Relaxed))
            .sum()
    }

    /// Mid-stream gaps that resumed before the release timeout, across every stream.
    pub fn underruns(&self) -> u32 {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &*self.state_ptr() };
        state
            .channels
            .iter()
            .filter_map(|channel| channel.ring)
            .chain(state.spare.iter().flatten().copied())
            .map(|ring| ring.underruns.load(Ordering::Relaxed))
            .sum()
    }

    /// Missing 16 kHz input samples across those mid-stream gaps.
    pub fn underrun_samples(&self) -> u32 {
        // SAFETY: the output lock serializes every access.
        let state = unsafe { &*self.state_ptr() };
        state
            .channels
            .iter()
            .filter_map(|channel| channel.ring)
            .chain(state.spare.iter().flatten().copied())
            .map(|ring| ring.underrun_samples.load(Ordering::Relaxed))
            .sum()
    }
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    struct Flat {
        value: i16,
        left: u32,
    }

    impl SampleSource for Flat {
        fn fill(&mut self, out: &mut [i16]) -> usize {
            if self.left == 0 {
                return 0;
            }
            let count = out.len().min(self.left as usize);
            out[..count].fill(self.value);
            self.left -= count as u32;
            count
        }

        fn done(&self) -> bool {
            self.left == 0
        }
    }

    const NO_RAMP: MixLimits = MixLimits {
        peak: DEFAULT_PEAK,
        ramp_samples: 0,
    };

    #[test]
    fn output_peaks_keep_the_newest_columns_oldest_first() {
        let mixer = Mixer::with_limits(NO_RAMP);
        assert_eq!(mixer.peaks(), [0u8; PLAYBACK_PEAK_COLUMNS]);
        assert!(
            mixer
                .add_source(Box::new(Flat {
                    value: 20_000,
                    left: (MIX_FRAME * (PLAYBACK_PEAK_COLUMNS + 4)) as u32,
                }))
                .is_some()
        );
        let mut out = vec![0i16; MIX_FRAME];
        for _ in 0..PLAYBACK_PEAK_COLUMNS + 4 {
            assert_eq!(mixer.fill(&mut out), MIX_FRAME);
        }
        let peaks = mixer.peaks();
        let expected = wave_level(20_000);
        assert!(expected > 0);
        assert!(
            peaks.iter().all(|&peak| peak == expected),
            "the ring wrapped out of order: {peaks:?}"
        );
        assert!(mixer.done());
    }

    #[test]
    fn two_sources_sum_and_the_bus_holds_its_headroom() {
        let mixer = Mixer::with_limits(MixLimits {
            peak: 23_000,
            ..NO_RAMP
        });
        assert!(
            mixer
                .add_source(Box::new(Flat {
                    value: 18_000,
                    left: 8,
                }))
                .is_some()
        );
        assert!(
            mixer
                .add_source(Box::new(Flat {
                    value: 18_000,
                    left: 8,
                }))
                .is_some()
        );
        let mut out = [0i16; 8];
        assert_eq!(mixer.fill(&mut out), 8);
        assert_eq!(out, [23_000; 8]);
        assert!(mixer.done(), "the sources ran out exactly at the slice");
        assert_eq!(mixer.fill(&mut out), 0, "an idle bus produced sound");
        assert_eq!(out, [0; 8]);
    }

    #[test]
    fn a_stream_is_interpolated_three_to_one() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        handle.push(&[3_000, 6_000]);
        let mut out = [0i16; 6];
        assert_eq!(mixer.fill(&mut out), 6);
        assert_eq!(out[0], 0);
        assert_eq!(out[3], 3_000);
        assert_eq!(out[4], 4_000);
        assert_eq!(out[5], 5_000);
        assert_eq!(mixer.taken(), 2);
    }

    #[test]
    fn a_flush_cuts_one_stream_and_leaves_the_other_alone() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let first = mixer.open().expect("first");
        let second = mixer.open().expect("second");
        first.push(&[1_000; 8]);
        second.push(&[2_000; 8]);
        let mut out = [0i16; 6];
        mixer.fill(&mut out);
        first.flush();
        first.push(&[7_000; 8]);
        second.push(&[2_000; 8]);
        mixer.fill(&mut out);
        assert!(
            out[3..].iter().all(|&sample| sample == 9_000),
            "one stream's cut took the other with it: {out:?}"
        );
        assert!(
            out[..3].iter().all(|&sample| sample < 9_000),
            "the cut stream did not restart its interpolation: {out:?}"
        );
    }

    #[test]
    fn a_flushed_stream_fades_out_then_in_at_its_new_position() {
        let mixer = Mixer::with_limits(MixLimits {
            peak: DEFAULT_PEAK,
            ramp_samples: 6,
        });
        let handle = mixer.open().expect("a channel");
        handle.push(&[10_000; 16]);
        let mut out = [0i16; 6];
        mixer.fill(&mut out);
        assert_eq!(out[5], 10_000);
        handle.flush();
        handle.push(&[10_000; 16]);
        mixer.fill(&mut out);
        assert!(
            out[0] > 0 && out[0] < 10_000,
            "the old sample jumped: {out:?}"
        );
        assert!(out.windows(2).all(|pair| pair[0] >= pair[1]));
        assert_eq!(out[5], 0, "the old position did not fade to silence");
        mixer.fill(&mut out);
        assert_eq!(out[0], 0);
        assert!(out[3] < 10_000, "the new position started at full level");
        assert_eq!(out[5], 10_000, "the fade never reached a whole sample");
        assert_eq!(mixer.flushes(), 1);
    }

    #[test]
    fn a_mid_stream_gap_counts_when_data_resumes_and_a_tail_does_not() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        handle.push(&[1_000]);
        let mut out = [0i16; 3];
        mixer.fill(&mut out);
        mixer.fill(&mut out);
        assert_eq!(out, [1_000; 3], "a gap did not hold the last sample");
        assert_eq!(mixer.underruns(), 0, "a gap counted before it resumed");

        handle.push(&[2_000]);
        mixer.fill(&mut out);
        assert_eq!(
            out[0], 1_000,
            "the held sample stepped without interpolating"
        );
        assert_eq!(mixer.underruns(), 1);
        assert_eq!(mixer.underrun_samples(), 1);

        let mut tail = [0i16; 240];
        for _ in 0..602 {
            mixer.fill(&mut tail);
        }
        assert_eq!(
            mixer.underruns(),
            1,
            "the tail release counted as an underrun"
        );
        assert_eq!(mixer.underrun_samples(), 1);
    }

    #[test]
    fn a_flush_discards_a_gap_without_counting_it() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        let mut out = [0i16; 3];
        handle.push(&[1_000]);
        mixer.fill(&mut out);
        mixer.fill(&mut out);
        handle.flush();
        mixer.fill(&mut out);
        handle.push(&[2_000]);
        mixer.fill(&mut out);
        assert_eq!(mixer.underruns(), 0);
        assert_eq!(mixer.underrun_samples(), 0);
    }

    #[test]
    fn a_stream_waits_for_its_start_threshold_and_a_short_file_can_clear_it() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        mixer.set_start_pending(handle, 4);
        assert!(handle.push(&[1_000, 2_000]));
        let mut out = [9i16; 8];
        assert_eq!(
            mixer.fill(&mut out),
            8,
            "a gated channel keeps the bus active"
        );
        assert!(
            out.iter().all(|&sample| sample == 0),
            "nothing played before prefill"
        );
        assert_eq!(handle.pending(), 2, "the gate consumed nothing");
        assert_eq!(
            mixer.underruns(),
            0,
            "waiting for prefill is not an underrun"
        );

        assert!(handle.push(&[3_000, 4_000]));
        let mut out = [0i16; 8];
        mixer.fill(&mut out);
        assert!(out.iter().any(|&sample| sample != 0), "the prefill played");
        assert!(handle.pending() < 4, "the gate opened and consumed samples");

        let short = Mixer::with_limits(NO_RAMP);
        let handle = short.open().expect("a channel");
        short.set_start_pending(handle, 4);
        assert!(handle.push(&[5_000, 6_000]));
        let mut out = [9i16; 8];
        short.fill(&mut out);
        assert!(out.iter().all(|&sample| sample == 0));
        short.set_start_pending(handle, 0);
        let mut out = [0i16; 8];
        short.fill(&mut out);
        assert!(
            out.iter().any(|&sample| sample != 0),
            "clearing the gate plays a short file"
        );
        assert_eq!(short.underruns(), 0);
    }

    #[test]
    fn a_full_ring_refuses_pushes_and_counts_them() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        let full = vec![1_000i16; STREAM_RING_SAMPLES];
        assert!(handle.push(&full));
        assert_eq!(handle.room(), 0);
        assert!(!handle.push(&[2_000]), "a full ring accepted a push");
        assert_eq!(mixer.rejected(), 1);
        handle.flush();
        // The flushed samples stay reserved until the feed observes the cut, so a producer
        // cannot overwrite a slice the feed interrupt may still be copying.
        assert_eq!(handle.room(), 0);
        let mut out = [0i16; 6];
        mixer.fill(&mut out);
        assert_eq!(handle.room(), STREAM_RING_SAMPLES);
        assert_eq!(mixer.flushes(), 1);
        assert!(handle.push(&[2_000]));
    }

    #[test]
    fn sources_stack_and_a_full_pool_refuses_without_dropping_the_rest() {
        let mixer = Mixer::with_limits(NO_RAMP);
        for _ in 0..MAX_SOURCES {
            assert!(
                mixer
                    .add_source(Box::new(Flat {
                        value: 100,
                        left: 4,
                    }))
                    .is_some()
            );
        }
        assert!(
            mixer
                .add_source(Box::new(Flat {
                    value: 100,
                    left: 4,
                }))
                .is_none(),
            "the pool accepted a source it cannot mix"
        );
        assert!(mixer.has_sources());
        let mut out = [0i16; 4];
        mixer.fill(&mut out);
        assert_eq!(out, [400; 4]);
        assert!(!mixer.has_sources());
    }

    #[test]
    fn a_closed_channel_can_be_reused_without_hearing_the_old_cut() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        handle.push(&[5_000; 16]);
        let mut out = [0i16; 3];
        mixer.fill(&mut out);
        mixer.close(handle);
        let fresh = mixer.open().expect("the channel is reusable");
        fresh.push(&[9_000; 16]);
        let mut out = vec![0i16; 48];
        mixer.fill(&mut out);
        assert!(
            out[3..].iter().all(|&sample| sample == 9_000),
            "the closed stream's tail played after reuse: {out:?}"
        );
    }

    #[test]
    fn gain_ramps_to_the_requested_level() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        handle.push(&[10_000; 8]);
        let mut warmup = [0i16; 3];
        mixer.fill(&mut warmup);
        mixer.set_gain(handle, 0, 3);
        let mut out = [0i16; 6];
        mixer.fill(&mut out);
        assert_eq!(out, [6_666, 3_333, 0, 0, 0, 0]);
    }

    #[test]
    fn a_stream_fades_in_on_start_and_fades_out_on_close() {
        let mixer = Mixer::with_limits(MixLimits {
            peak: DEFAULT_PEAK,
            ramp_samples: 3,
        });
        let handle = mixer.open().expect("a channel");
        handle.push(&[10_000; 16]);
        let mut out = [0i16; 6];
        mixer.fill(&mut out);
        assert_eq!(out[5], 10_000, "the fade did not reach unity");
        assert!(
            out[0] < out[3],
            "the stream started without a ramp: {out:?}"
        );
        mixer.close(handle);
        let mut tail = [0i16; 6];
        mixer.fill(&mut tail);
        assert!(
            tail[..3].iter().all(|&sample| sample < 10_000),
            "closing did not fade the stream: {tail:?}"
        );
        assert_eq!(tail[3..], [0; 3]);
    }

    #[test]
    fn a_gap_holds_the_last_sample_until_three_seconds_pass() {
        let mixer = Mixer::with_limits(NO_RAMP);
        let handle = mixer.open().expect("a channel");
        handle.push(&[7_000]);
        let mut warmup = [0i16; 6];
        mixer.fill(&mut warmup);
        assert_eq!(warmup[3..], [7_000; 3], "the sample did not reach unity");
        let mut gap = [0i16; 6];
        mixer.fill(&mut gap);
        assert_eq!(gap, [7_000; 6], "a short gap dropped to zero: {gap:?}");
        assert!(!mixer.done(), "the stream was released inside its gap");
        handle.push(&[9_000]);
        mixer.fill(&mut gap);
        assert_eq!(gap[0], 7_000, "the resume stepped instead of holding");
        assert!(gap[3..].iter().all(|&sample| sample > 7_000));

        let mut out = [0i16; 240];
        for _ in 0..601 {
            mixer.fill(&mut out);
        }
        assert!(mixer.done(), "three seconds of silence did not release");
        assert!(out.iter().all(|&sample| sample == 0));
        handle.push(&[10_000; 8]);
        mixer.fill(&mut out);
        assert_eq!(out[0], 0, "the restart did not interpolate from silence");
        assert_eq!(out[3], 10_000, "a later packet did not restart the stream");
    }
}
