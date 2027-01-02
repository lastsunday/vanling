//! Streaming linear resampling from a decoder's native rate to the mixer's 16 kHz mono input.

/// Output rate of every local music stream.
pub const OUTPUT_RATE: u32 = 16_000;

const ONE: u64 = 1 << 32;

/// One channel at a time; the phase is Q32 so 44.1 kHz keeps its exact ratio over a long file.
pub struct Resampler {
    rate: u32,
    step: u64,
    pos: u64,
    prev: i16,
    has_prev: bool,
    frames: u64,
    emitted: u64,
    finish_total: Option<u64>,
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        let step = ((rate as u64) << 32) / OUTPUT_RATE as u64;
        Self {
            rate,
            step,
            pos: step,
            prev: 0,
            has_prev: false,
            frames: 0,
            emitted: 0,
            finish_total: None,
        }
    }

    /// Feeds one input sample; returns how many output samples were written to `out`.
    ///
    /// Rates at or above 8 kHz produce at most two samples per call, so four slots cover every
    /// supported input.
    pub fn push(&mut self, sample: i16, out: &mut [i16; 4]) -> usize {
        if !self.has_prev {
            self.prev = sample;
            self.has_prev = true;
            self.frames = 1;
            self.emitted = 1;
            self.pos = self.step;
            out[0] = sample;
            return 1;
        }
        let mut written = 0;
        while self.pos < ONE && written < out.len() {
            out[written] = lerp(self.prev, sample, self.pos);
            written += 1;
            self.emitted += 1;
            self.pos += self.step;
        }
        self.pos -= ONE;
        self.prev = sample;
        self.frames += 1;
        written
    }

    /// Pads the last interval out to the rounded duration after the input ends.
    pub fn finish(&mut self, out: &mut [i16]) -> (usize, bool) {
        let total = *self.finish_total.get_or_insert_with(|| {
            if self.frames == 0 {
                return 0;
            }
            let scaled = self.frames * OUTPUT_RATE as u64;
            ((scaled + self.rate as u64 / 2) / self.rate as u64).max(1)
        });
        let mut written = 0;
        while written < out.len() && self.emitted < total {
            out[written] = self.prev;
            written += 1;
            self.emitted += 1;
        }
        (written, self.emitted >= total)
    }

    /// Output sample count the finished stream will have emitted.
    pub fn output_frames(&self) -> u64 {
        self.emitted
    }
}

fn lerp(a: i16, b: i16, pos: u64) -> i16 {
    let left = i64::from(a);
    let right = i64::from(b);
    let value = left + (((right - left) * pos as i64) >> 32);
    value as i16
}
