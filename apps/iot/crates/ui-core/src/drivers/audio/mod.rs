//! Capture, envelope and level metering for the microphone path.

pub mod decimator;
pub(crate) mod weighting;

mod capture;
mod corner;
mod envelope;
mod metrics;
mod stream;

#[cfg(test)]
use crate::drivers::input::InputSource;

pub use capture::{
    Armed, AudioInput, AudioSample, AudioSource, CaptureBacklog, CaptureSink, CaptureWatchdog,
    Chain,
};
pub use corner::{CORNER_SETTLE_MS, CornerStep, CornerSweep};
pub use decimator::{DECIMATION, Decimator};
pub use envelope::AudioEnvelope;
pub use metrics::{
    BYTES_PER_FRAME, BYTES_PER_POLL, BYTES_PER_SAMPLE, CAPTURE_MS, COLUMN_MS, COLUMNS_PER_POLL,
    ENVELOPE_COLUMNS, FULL_SCALE_LSB, RELEASE_SHIFT, SAMPLE_RATE_HZ, SAMPLES_PER_COLUMN,
    SCOPE_FLOOR_DECIBELS, SLOTS_PER_FRAME, dbfs, released_peak, scope_height, spl, wave_level,
};
pub use stream::SampleStream;

/// Capture phase the Audio page drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioPhase {
    #[default]
    Idle,
    Recording,
    Stopped,
}

#[cfg(test)]
mod corner_sweep_tests;
#[cfg(test)]
mod tests;
