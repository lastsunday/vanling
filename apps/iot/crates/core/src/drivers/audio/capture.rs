use super::envelope::AudioEnvelope;
use super::metrics::{BYTES_PER_POLL, CAPTURE_MS};
use crate::drivers::input::{InputEvent, InputSource};

pub(super) const fn ring_fill_ms(ring_bytes: usize) -> u64 {
    ring_bytes as u64 * CAPTURE_MS / BYTES_PER_POLL as u64
}

/// Notices a capture whose DMA has stopped, by the clock rather than the DMA: the
/// peripheral's own flag reports *its* completion, not the descriptor chain running dry, so
/// time is the only signal that holds either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureWatchdog {
    last_progress_ms: Option<u64>,
    pub(super) silence_limit_ms: u64,
}

impl CaptureWatchdog {
    /// Watches a capture whose ring is `ring_bytes` long.
    pub const fn new(ring_bytes: usize) -> Self {
        Self {
            last_progress_ms: None,
            silence_limit_ms: ring_fill_ms(ring_bytes) + CAPTURE_MS,
        }
    }

    /// Whether the capture has gone quiet for too long, given what the last poll found
    /// waiting.
    pub fn stalled(&mut self, now_ms: u64, produced_bytes: usize) -> bool {
        if produced_bytes > 0 {
            self.last_progress_ms = Some(now_ms);
            return false;
        }
        let last = *self.last_progress_ms.get_or_insert(now_ms);
        now_ms.saturating_sub(last) > self.silence_limit_ms
    }

    /// Pushes the deadline out without a capture to show for it, for a capture that has
    /// just been re-armed and has not been polled since.
    pub fn note_progress(&mut self, now_ms: u64) {
        self.last_progress_ms = Some(now_ms);
    }
}

/// A capture chain that can be taken off the wire and put back.
pub trait Armed: Sized {
    type Parked;

    fn stop(self) -> Self::Parked;

    fn read(parked: Self::Parked) -> Result<Self, Self::Parked>;
}

/// Where a capture's chain is. Nothing stops a running chain except
/// [`Self::take_to_arm`], because losing it is unrecoverable and silent: the source keeps
/// answering, with silence.
#[derive(Debug)]
pub struct Chain<A: Armed> {
    running: Option<A>,
    parked: Option<A::Parked>,
}

impl<A: Armed> Chain<A> {
    pub const fn new(running: A) -> Self {
        Self {
            running: Some(running),
            parked: None,
        }
    }

    /// Takes the chain off the wire, because the demand stopped wanting it.
    pub fn park(&mut self) -> bool {
        match self.running.take() {
            Some(running) => {
                self.parked = Some(running.stop());
                true
            }
            None => false,
        }
    }

    /// The chain to put back on the wire.
    pub fn take_to_arm(&mut self) -> Option<A::Parked> {
        match self.parked.take() {
            Some(parked) => Some(parked),
            None => self.running.take().map(Armed::stop),
        }
    }

    pub fn put(&mut self, armed: A) {
        self.running = Some(armed);
    }

    #[cfg(test)]
    pub fn running(&self) -> Option<&A> {
        self.running.as_ref()
    }

    pub fn running_mut(&mut self) -> Option<&mut A> {
        self.running.as_mut()
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    #[cfg(test)]
    pub fn is_parked(&self) -> bool {
        self.parked.is_some()
    }

    /// Neither running nor parked: unrecoverable, and terminal.
    pub fn is_lost(&self) -> bool {
        self.running.is_none() && self.parked.is_none()
    }
}

/// Notices a capture whose input loop is not keeping up with the codec, by how deep the
/// ring is rather than by whether anything was lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureBacklog {
    warn_bytes: usize,
    clear_bytes: usize,
    backlogged: bool,
}

impl CaptureBacklog {
    /// Judges a capture whose ring is `ring_bytes` long.
    pub const fn new(ring_bytes: usize) -> Self {
        // A ring that cannot hold the levels is not one this can judge, and the
        // assert says so at compile time rather than warning about a backlog the
        // ring has no room to have.
        assert!(
            ring_bytes >= BYTES_PER_POLL * 5 / 2,
            "a ring has to hold a backlog's warn level and a poll of room"
        );
        Self {
            warn_bytes: BYTES_PER_POLL * 5 / 2,
            clear_bytes: BYTES_PER_POLL * 2,
            backlogged: false,
        }
    }

    /// The depth that opens a backlog, for a driver that has to describe it.
    #[cfg(test)]
    pub const fn warn_bytes(&self) -> usize {
        self.warn_bytes
    }

    /// The depth that closes one.
    #[cfg(test)]
    pub const fn clear_bytes(&self) -> usize {
        self.clear_bytes
    }

    /// Reports the depth a poll found, and gives back the depth only on the poll that opens
    /// a backlog — a driver logs the one, not the state.
    pub fn report(&mut self, produced_bytes: usize) -> Option<usize> {
        if produced_bytes < self.warn_bytes {
            if produced_bytes <= self.clear_bytes {
                self.backlogged = false;
            }
            return None;
        }
        if self.backlogged {
            return None;
        }
        self.backlogged = true;
        Some(produced_bytes)
    }

    #[cfg(test)]
    pub const fn backlogged(&self) -> bool {
        self.backlogged
    }
}

/// One capture poll: the peak envelope every consumer may read, plus how long the capture
/// has been running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AudioSample {
    pub envelope: AudioEnvelope,
    /// Capture wall time (ms) the source has been running, saturating; the panel reads it
    /// as elapsed time while a recording runs.
    pub elapsed_ms: u32,
    /// How many times the capture has had to be re-armed because its DMA stopped.
    pub restarts: u16,
    /// The A-weighted level of the same capture, as an RMS in LSB.
    pub dba_lsb: u16,
    /// Why this poll carries no capture, when the part is not answering. `None` means the
    /// samples are live.
    pub fault: Option<&'static str>,
}

impl AudioSample {
    /// A blank poll: the envelope the page draws before a capture runs.
    pub const ZERO: Self = Self {
        envelope: AudioEnvelope::ZERO,
        elapsed_ms: 0,
        restarts: 0,
        dba_lsb: 0,
        fault: None,
    };
}

pub trait AudioSource {
    fn sample(&mut self, now_ms: u64) -> AudioSample;

    fn set_collecting(&mut self, _now_ms: u64, _collecting: bool) {}

    fn accepts_slower_poll(&self) -> bool {
        true
    }
}

pub trait CaptureSink: Send + Sync {
    fn publish(&self, sample: AudioSample);
}

pub struct AudioInput<S> {
    pub(super) source: S,
    sink: &'static dyn CaptureSink,
}

impl<S> AudioInput<S> {
    pub const fn new(source: S, sink: &'static dyn CaptureSink) -> Self {
        Self { source, sink }
    }
}

impl<S: AudioSource> InputSource for AudioInput<S> {
    fn name(&self) -> &'static str {
        "capture"
    }

    fn poll(&mut self, now_ms: u64) -> Option<InputEvent> {
        self.sink.publish(self.source.sample(now_ms));
        None
    }

    fn set_demand_collecting(&mut self, now_ms: u64, collecting: bool) {
        self.source.set_collecting(now_ms, collecting);
    }

    fn accepts_slower_poll(&self) -> bool {
        self.source.accepts_slower_poll()
    }
}
