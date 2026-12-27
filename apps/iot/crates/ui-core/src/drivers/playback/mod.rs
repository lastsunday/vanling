//! Playback: the sounds a device can make, the sample sources behind them, and the surface
//! a board hands the app to make them on.

use crate::drivers::audio::BYTES_PER_FRAME;

mod output;
mod score;
mod synth;

pub use output::{
    FEED_MS, PlayStreamWatchdog, Recovery, SilentOutput, Speaker, SpeakerFault, SpeakerOp,
    UnwiredSpeaker,
};
#[cfg(test)]
pub use output::{ring_play_ms, still_sounding};
pub use score::{Note, RAMP_MAX_MS, from_midi, ramp_of};
#[cfg(test)]
pub use synth::{
    CHIRP_PEAK_LSB, CHIRP_TURN, GAIN_ONE, PHASE_BITS, PHASE_MASK, PLAIN, Q16_BITS, Q16_ONE, TIMBRE,
    TONE_PEAK_LSB, WAVE, WAVE_ENTRIES, WAVE_TURN, samples_of_ms,
};
pub use synth::{Chirp, Tone};

/// Playback phase the Speaker page drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackPhase {
    #[default]
    Idle,
    Playing,
}

/// What the speaker is asked to play; every variant but [`Self::Sweep`] names a MIDI catalogue
/// entry, and a sweep is handed in as a [`SampleSource`] by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sound {
    #[default]
    Tap,
    Notice,
    Warn,
    Error,
    Rise,
    Sweep,
}

impl Sound {
    /// The five prompt tones the Speaker page offers and the web API can play; a sweep
    /// stays on the bench.
    pub const CYCLE: [Self; 5] = [Self::Tap, Self::Notice, Self::Warn, Self::Error, Self::Rise];

    /// The wire name of a playable prompt tone, refusing anything outside [`Self::CYCLE`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "tap" => Some(Self::Tap),
            "notice" => Some(Self::Notice),
            "warn" => Some(Self::Warn),
            "error" => Some(Self::Error),
            "rise" => Some(Self::Rise),
            _ => None,
        }
    }
}

pub trait SampleSource: Send {
    fn fill(&mut self, out: &mut [i16]) -> usize;

    fn done(&self) -> bool;

    /// Whether the driver keeps this source attached after it reports [`Self::done`].
    fn persistent(&self) -> bool {
        false
    }
}

/// Packs mono samples into an I2S buffer, one active slot per frame: the peripheral repeats
/// that slot into the idle one on the wire.
pub fn pack_mono(samples: &[i16], out: &mut [u8]) -> usize {
    let mut written = 0;
    for (&sample, frame) in samples.iter().zip(out.as_chunks_mut::<BYTES_PER_FRAME>().0) {
        frame.copy_from_slice(&sample.to_le_bytes());
        written += BYTES_PER_FRAME;
    }
    written
}

#[cfg(test)]
mod tests;
