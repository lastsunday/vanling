use alloc::boxed::Box;

use super::SampleSource;
use crate::drivers::audio::{BYTES_PER_FRAME, SAMPLE_RATE_HZ};

/// Whether a sound is still audible, from whether its source has anything left and what the
/// arm in flight is carrying.
#[cfg(test)]
pub const fn still_sounding(source_done: bool, arm_sounded: bool, arm_in_flight: bool) -> bool {
    !source_done || (arm_sounded && arm_in_flight)
}

/// How often a streaming ring is fed.
pub const FEED_MS: u32 = 5;

/// What the DMA takes out of a ring: one active slot per frame at the frame rate.
const BUFFER_BYTES_PER_SEC: usize = BYTES_PER_FRAME * SAMPLE_RATE_HZ as usize;

pub const fn ring_play_ms(ring_bytes: usize) -> u64 {
    ring_bytes as u64 * 1_000 / BUFFER_BYTES_PER_SEC as u64
}

/// Notices a transmit stream the DMA has genuinely run dry, by the clock rather than by the
/// DMA.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayStreamWatchdog {
    last_busy_ms: Option<u64>,
    idle_limit_ms: u64,
    reported: bool,
}

impl PlayStreamWatchdog {
    /// Watches a stream whose ring is `ring_bytes` long.
    pub const fn new(ring_bytes: usize) -> Self {
        Self {
            last_busy_ms: None,
            idle_limit_ms: ring_play_ms(ring_bytes) + FEED_MS as u64,
            reported: false,
        }
    }

    /// Whether the stream has been idle too long, given whether the DMA had anything to
    /// send this feed.
    pub fn drained(&mut self, now_ms: u64, tx_idle: bool) -> bool {
        if !tx_idle {
            self.last_busy_ms = Some(now_ms);
            self.reported = false;
            return false;
        }
        let last = *self.last_busy_ms.get_or_insert(now_ms);
        now_ms.saturating_sub(last) > self.idle_limit_ms
    }

    /// Reports only the first feed that finds the stream drained, so a dry stream does not log
    /// every 5 ms.
    pub fn report_drained(&mut self, now_ms: u64, tx_idle: bool) -> bool {
        if !self.drained(now_ms, tx_idle) || self.reported {
            return false;
        }
        self.reported = true;
        true
    }

    /// The whole of a stream's runway.
    pub const fn idle_limit_ms(&self) -> u64 {
        self.idle_limit_ms
    }
}

/// Which of a speaker's two fallible calls was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakerOp {
    Play,
    SetMuted,
    SetVolume,
}

impl core::fmt::Display for SpeakerOp {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Play => "play",
            Self::SetMuted => "set_muted",
            Self::SetVolume => "set_volume",
        })
    }
}

/// Why a speaker could not carry out a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeakerFault {
    /// Which command was refused.
    pub op: SpeakerOp,
    /// The board's own words for why, so a log names the real cause.
    pub reason: &'static str,
}

impl SpeakerFault {
    /// A refusal of `op`, in the board's own words.
    pub const fn new(op: SpeakerOp, reason: &'static str) -> Self {
        Self { op, reason }
    }
}

impl core::fmt::Display for SpeakerFault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} refused: {}", self.op, self.reason)
    }
}

/// What a driver had to repair after its last [`feed`](Speaker::feed) found the output
/// stream drained, handed back so the repair can be reported rather than only performed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recovery {
    /// Writable bytes left in the ring at the moment the drain was noticed.
    pub free_bytes: usize,
    /// The ring's whole writable length, `free_bytes`'s denominator.
    pub ring_bytes: usize,
    /// How long the stream may sit idle before the drain is called — the runway it overran.
    pub runway_ms: u64,
    /// Whether a sound was on the ring when it drained — what the stall cost the listener.
    pub playing: bool,
    /// Whether [`recover`](Speaker::recover) could rebuild the stream. The caller reports
    /// this; the driver itself must stay silent.
    pub repaired: bool,
    /// How many times this driver has rebuilt its stream since boot.
    pub restarts: u32,
}

pub trait Speaker: Send + 'static {
    fn play(&mut self, source: Box<dyn SampleSource>) -> Result<(), SpeakerFault>;

    fn set_muted(&mut self, muted: bool) -> Result<(), SpeakerFault>;

    /// Sets the output level, `0..=100` of the codec's usable range. A board that cannot
    /// change it answers `Ok`.
    fn set_volume(&mut self, _percent: u8) -> Result<(), SpeakerFault> {
        Ok(())
    }

    /// Whether the output is answering right now; a failed bring-up reports false and its page
    /// shows the reason.
    fn online(&self) -> bool {
        true
    }

    /// The board's words for why [`online`](Self::online) is false.
    fn fault(&self) -> Option<&'static str> {
        None
    }

    fn feed(&mut self, now_ms: u64) -> bool;

    /// Whether [`feed`](Speaker::feed) recorded a drain that still needs
    /// [`recover`](Speaker::recover).
    fn needs_recovery(&self) -> bool {
        false
    }

    /// Repairs a drain recorded by [`feed`](Speaker::feed). Runs under the lock the feed
    /// interrupt also takes, so it must not log, allocate, or wait.
    fn recover(&mut self) -> Option<Recovery>;
}

/// A speaker for a board whose product has an output surface but nothing wired to it.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnwiredSpeaker;

impl Speaker for UnwiredSpeaker {
    fn play(&mut self, _source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
        Ok(())
    }

    fn set_muted(&mut self, _muted: bool) -> Result<(), SpeakerFault> {
        Ok(())
    }

    fn online(&self) -> bool {
        false
    }

    fn fault(&self) -> Option<&'static str> {
        Some("the board wired no output part")
    }

    fn feed(&mut self, _now_ms: u64) -> bool {
        false
    }

    fn recover(&mut self) -> Option<Recovery> {
        None
    }
}

/// A wired output whose stream could not start; every attempt reports the board's words for
/// why, and nothing pretends a sound played.
#[derive(Debug, Clone, Copy)]
pub struct SilentOutput {
    pub reason: &'static str,
}

impl SilentOutput {
    pub const fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}

impl Speaker for SilentOutput {
    fn play(&mut self, _source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
        Err(SpeakerFault::new(SpeakerOp::Play, self.reason))
    }

    fn set_muted(&mut self, _muted: bool) -> Result<(), SpeakerFault> {
        Err(SpeakerFault::new(SpeakerOp::SetMuted, self.reason))
    }

    fn online(&self) -> bool {
        false
    }

    fn fault(&self) -> Option<&'static str> {
        Some(self.reason)
    }

    fn feed(&mut self, _now_ms: u64) -> bool {
        false
    }

    fn recover(&mut self) -> Option<Recovery> {
        None
    }
}
