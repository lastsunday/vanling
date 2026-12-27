use super::envelope::AudioEnvelope;

const DECODE_BATCH: usize = 64;

/// Folds a captured byte stream into an envelope: a capture arrives as raw little-endian
/// 16-bit samples, and a transfer boundary can fall between the two bytes of one sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleStream {
    envelope: AudioEnvelope,
    pending: Option<u8>,
}

impl SampleStream {
    pub const fn new() -> Self {
        Self {
            envelope: AudioEnvelope::ZERO,
            pending: None,
        }
    }

    /// Drops what the stream holds, so a poll taken while the codec was silent cannot show
    /// through once it answers again.
    pub fn clear(&mut self) {
        self.envelope = AudioEnvelope::ZERO;
        self.pending = None;
    }

    /// Folds a run of little-endian 16-bit samples in, holding a trailing odd byte until
    /// the next call: a transfer hands out whatever its descriptor boundary happened to be,
    /// and that is rarely a sample boundary.
    pub fn push_bytes(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        if let Some(hi) = self.pending.take() {
            let Some((&lo, tail)) = rest.split_first() else {
                self.pending = Some(hi);
                return;
            };
            let sample = i16::from_le_bytes([hi, lo]);
            self.envelope.push(&[sample]);
            rest = tail;
        }
        let mut samples = [0_i16; DECODE_BATCH];
        let mut filled = 0;
        for pair in rest.as_chunks::<2>().0 {
            let sample = i16::from_le_bytes([pair[0], pair[1]]);
            samples[filled] = sample;
            filled += 1;
            if filled == DECODE_BATCH {
                self.envelope.push(&samples);
                filled = 0;
            }
        }
        if filled > 0 {
            self.envelope.push(&samples[..filled]);
        }
        if rest.len() % 2 == 1 {
            self.pending = Some(rest[rest.len() - 1]);
        }
    }

    /// The envelope as folded so far — the panel's scope sweep.
    pub const fn envelope(&self) -> AudioEnvelope {
        self.envelope
    }

    /// The A-weighted level as an RMS in LSB.
    pub const fn dba_lsb(&self) -> u16 {
        self.envelope.dba_lsb()
    }
}
impl Default for SampleStream {
    fn default() -> Self {
        Self::new()
    }
}
