use alloc::vec::Vec;

use super::SampleSource;
use super::score::Note;
use crate::drivers::audio::SAMPLE_RATE_HZ;

pub const TONE_PEAK_LSB: f32 = 23_000.0;

pub const fn samples_of_ms(ms: u16) -> u32 {
    ms as u32 * SAMPLE_RATE_HZ / 1_000
}

// Power of two so phase masks instead of dividing; dense enough that the highest note
// skips only ~7 entries.
pub const WAVE_ENTRIES: usize = 1024;

const WAVE_END: usize = WAVE_ENTRIES + 1;

pub const PHASE_BITS: u32 = 8;

pub const PHASE_MASK: u32 = (1 << PHASE_BITS) - 1;

pub const WAVE_TURN: u32 = (WAVE_ENTRIES as u32) << PHASE_BITS;

pub const Q16_BITS: u32 = 16;
pub const Q16_ONE: i32 = 1 << Q16_BITS;

const GAIN_BITS: u32 = 8;

#[cfg(test)]
pub const GAIN_ONE: u16 = 1 << GAIN_BITS;

const MAX_PARTIALS: usize = 4;

pub const TIMBRE: [(u16, u16); 2] = [(100, 180), (276, 76)];

/// Single-partial timbre for the test that holds the additive path to the old oscillator.
#[cfg(test)]
pub const PLAIN: [(u16, u16); 1] = [(100, GAIN_ONE)];

// One turn of a sine, sampled at [`WAVE_ENTRIES`] points and scaled to the rail.
// Built at compile time (`libm::sinf` is not `const fn`) and kept `i16` because the
// read side runs in an interrupt, where an FPU instruction is fatal.
pub static WAVE: [i16; WAVE_END] = {
    let mut wave = [0_i16; WAVE_END];
    let mut i = 0;
    while i < WAVE_END {
        let turns = i as f32 / WAVE_ENTRIES as f32;
        let phase = core::f32::consts::TAU * turns;
        wave[i] = rounded(sine(phase) * TONE_PEAK_LSB);
        i += 1;
    }
    wave[WAVE_ENTRIES] = wave[0];
    wave
};

const fn rounded(scaled: f32) -> i16 {
    let biased = if scaled >= 0.0 {
        scaled + 0.5
    } else {
        scaled - 0.5
    };
    biased as i16
}

const fn sine(x: f32) -> f32 {
    let pi = core::f32::consts::PI;
    let (half, negative) = if x > pi { (x - pi, true) } else { (x, false) };
    let quarter = if half > pi / 2.0 { pi - half } else { half };
    let squared = quarter * quarter;
    let series = 1.0
        - squared
            * (1.0 / 6.0
                - squared
                    * (1.0 / 120.0
                        - squared
                            * (1.0 / 5040.0
                                - squared * (1.0 / 362880.0 - squared * (1.0 / 39_916_800.0)))));
    let value = quarter * series;
    if negative { -value } else { value }
}

/// A generated sound: one oscillator per partial walking a note table.
#[derive(Debug, Clone)]
pub struct Tone {
    score: Vec<Note>,
    timbre: &'static [(u16, u16)],
    note: usize,
    pub(super) phase: [u32; MAX_PARTIALS],
    phase_step: [u32; MAX_PARTIALS],
    samples: u32,
    ramp: u32,
    into_note: u32,
    inv_ramp: u32,
}

impl Tone {
    /// A voice sounding `score` on the family `TIMBRE`.
    pub fn playing(score: Vec<Note>) -> Self {
        Self::on(score, &TIMBRE)
    }

    /// A voice sounding `score` on `timbre`.
    ///
    /// # Panics
    ///
    /// On an empty timbre or one longer than `MAX_PARTIALS`: a silent voice, or one quietly
    /// missing partials.
    pub fn on(score: Vec<Note>, timbre: &'static [(u16, u16)]) -> Self {
        assert!(
            !timbre.is_empty() && timbre.len() <= MAX_PARTIALS,
            "a voice needs one to four partials, not {}",
            timbre.len(),
        );
        let mut tone = Self {
            score,
            timbre,
            note: 0,
            phase: [0; MAX_PARTIALS],
            phase_step: [0; MAX_PARTIALS],
            samples: 0,
            ramp: 0,
            into_note: 0,
            inv_ramp: 0,
        };
        tone.enter(0);
        tone
    }

    fn enter(&mut self, index: usize) {
        self.note = index;
        self.into_note = 0;
        self.phase = [0; MAX_PARTIALS];
        let Some(note) = self.score.get(index) else {
            self.samples = 0;
            self.ramp = 0;
            self.phase_step = [0; MAX_PARTIALS];
            self.inv_ramp = 0;
            return;
        };
        self.samples = samples_of_ms(note.ms);
        self.ramp = samples_of_ms(note.ramp_ms);
        // Phase units, not radians, so the sample path wraps by comparison rather than
        // dividing; widened because the multiply overflows `u32` below Nyquist.
        for (partial, &(ratio, _)) in self.timbre.iter().enumerate() {
            self.phase_step[partial] =
                (u64::from(WAVE_TURN) * u64::from(note.hz) * u64::from(ratio)
                    / (100 * u64::from(SAMPLE_RATE_HZ))) as u32;
            debug_assert!(
                self.phase_step[partial] < WAVE_TURN,
                "a note cannot turn a sample"
            );
        }
        self.inv_ramp = if self.ramp == 0 {
            0
        } else {
            (u64::from(Q16_ONE as u32) * u64::from(Q16_ONE as u32) / u64::from(self.ramp)) as u32
        };
    }

    fn envelope(&self) -> i32 {
        if self.ramp == 0 {
            return Q16_ONE;
        }
        let peak = self
            .into_note
            .min(self.samples - self.into_note)
            .min(self.ramp);
        ((u64::from(peak) * u64::from(self.inv_ramp)) >> 16) as i32
    }

    // Integer end to end: this runs in the feed interrupt, where an FPU instruction raises
    // `Cp0Disabled` and stops the board with no handler. Gains are shifted off before the envelope:
    // `peak × 256` times a 16-bit envelope overflows `i32`.
    fn next_sample(&mut self) -> i16 {
        let envelope = self.envelope();
        let mut sum = 0i32;
        for (partial, &(_, gain)) in self.timbre.iter().enumerate() {
            let at = self.phase[partial];
            let whole = (at >> PHASE_BITS) as usize;
            let fraction = (at & PHASE_MASK) as i32;
            let (low, high) = (WAVE[whole] as i32, WAVE[whole + 1] as i32);
            let interpolated =
                low + (((high - low) * fraction + (1 << (PHASE_BITS - 1))) >> PHASE_BITS);
            sum += interpolated * i32::from(gain);
            self.phase[partial] = at + self.phase_step[partial];
            if self.phase[partial] >= WAVE_TURN {
                self.phase[partial] -= WAVE_TURN;
            }
        }
        let sample = ((sum >> GAIN_BITS) * envelope + (1 << (Q16_BITS - 1))) >> Q16_BITS;
        self.into_note += 1;
        sample as i16
    }
}

/// A linear chirp: the excitation a room is measured with. Its inverse is itself up to a scale, and
/// the sweep rate — not the length — sets how far apart two reflections can be told apart. Phase lives
/// in a [`u64`] because the step is far below one table entry per sample.
pub struct Chirp {
    phase: u64,
    pub(super) step: u64,
    pub(super) step_delta: u64,
    index: u32,
    length: u32,
    from_step: u64,
    step_delta_base: u64,
}

const CHIRP_BITS: u32 = Q16_BITS;

pub const CHIRP_TURN: u64 = (WAVE_TURN as u64) << CHIRP_BITS;

// `[实测]` the ADC clipped at half rail (32 767 peak); a fifth leaves headroom for a
// louder room than the sweep.
pub const CHIRP_PEAK_LSB: i32 = 2_500;

impl Chirp {
    /// A sweep from `from_hz` to `to_hz` over `milliseconds`; [`SampleSource::fill`] keeps the
    /// loop join clean.
    pub const fn new(from_hz: u32, to_hz: u32, milliseconds: u32) -> Self {
        let samples = (SAMPLE_RATE_HZ / 1_000) * milliseconds;
        let turn = WAVE_TURN as u64;
        let from_step = from_hz as u64 * turn * (1 << CHIRP_BITS) / SAMPLE_RATE_HZ as u64;
        let step_delta = ((to_hz - from_hz) as u64 * turn * (1 << CHIRP_BITS))
            / (SAMPLE_RATE_HZ as u64 * samples as u64);
        Self {
            phase: 0,
            step: from_step,
            step_delta,
            index: 0,
            length: samples,
            from_step,
            step_delta_base: step_delta,
        }
    }

    // Back to the bottom of the band, keeping the phase: `[实测]` resetting it put a
    // 10 567 LSB step at the join.
    fn rewind(&mut self) {
        self.step = self.from_step;
        self.step_delta = self.step_delta_base;
        self.index = 0;
    }

    fn next_sample(&mut self) -> i16 {
        let at = self.phase;
        self.phase += self.step;
        self.step += self.step_delta;
        if self.phase >= CHIRP_TURN {
            self.phase -= CHIRP_TURN;
        }
        self.index += 1;

        let whole = (at >> (CHIRP_BITS + PHASE_BITS)) as usize;
        let fraction = ((at >> CHIRP_BITS) & u64::from(PHASE_MASK)) as i32;
        let (low, high) = (WAVE[whole] as i32, WAVE[whole + 1] as i32);
        let interpolated =
            low + (((high - low) * fraction + (1 << (PHASE_BITS - 1))) >> PHASE_BITS);
        (interpolated * CHIRP_PEAK_LSB / 23_000) as i16
    }
}

impl SampleSource for Chirp {
    // Never runs out: re-arming mid-measurement clicks, and 300 Hz–6 kHz over 200 ms is a
    // whole number of cycles, so the loop joins itself.
    fn fill(&mut self, out: &mut [i16]) -> usize {
        for (n, slot) in out.iter_mut().enumerate() {
            if self.index >= self.length {
                if n != 0 {
                    break;
                }
                self.rewind();
            }
            *slot = self.next_sample();
        }
        out.len()
    }

    fn done(&self) -> bool {
        false
    }
}

impl SampleSource for Tone {
    fn fill(&mut self, out: &mut [i16]) -> usize {
        let mut filled = 0;
        for slot in out.iter_mut() {
            if self.done() {
                break;
            }
            *slot = self.next_sample();
            if self.into_note >= self.samples {
                self.enter(self.note + 1);
            }
            filled += 1;
        }
        filled
    }

    fn done(&self) -> bool {
        self.note >= self.score.len()
    }
}
