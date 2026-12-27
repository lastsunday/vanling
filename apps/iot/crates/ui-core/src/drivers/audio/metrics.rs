/// The codec's frame rate: one I2S frame per this many nanoseconds, which is what the
/// capture driver clocks the peripheral at and what a frame's worth of samples is counted
/// against.
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// 16-bit slots one I2S frame carries on the wire. Both rings run `Channels::MONO`, whose
/// inactive slot is not in the DMA buffer at all: the transmit unit repeats the active slot
/// into it, so a frame still spans two slots while a buffer moves one.
pub const SLOTS_PER_FRAME: u32 = 2;

/// Bytes one 16-bit sample occupies, little-endian like the wire.
pub const BYTES_PER_SAMPLE: u16 = 2;

/// Bytes one frame occupies in a DMA buffer: the one active slot. Writing both slots, as the
/// transmit ring once did, has the peripheral read the second half as frames of their own —
/// half speed, an octave down, and a ring that then overruns (`@/records/iot/playback.md`).
pub const BYTES_PER_FRAME: usize = BYTES_PER_SAMPLE as usize;

/// Capture cadence: how often the input loop polls the capture, and so how much audio can
/// be waiting when it gets there.
pub const CAPTURE_MS: u64 = 20;

/// Envelope columns one poll closes.
pub const COLUMNS_PER_POLL: u16 = 2;

/// Time one envelope column spans.
pub const COLUMN_MS: u64 = CAPTURE_MS / COLUMNS_PER_POLL as u64;

/// Samples one envelope column spans, counted in receive samples rather than transmit
/// slots. `[实测]` counting slots doubles the window and halves the sweep's speed.
pub const SAMPLES_PER_COLUMN: u16 = (SAMPLE_RATE_HZ as u64 * COLUMN_MS / 1_000) as u16;

/// Audio one capture poll hands over, in bytes.
pub const BYTES_PER_POLL: usize =
    SAMPLE_RATE_HZ as usize * BYTES_PER_FRAME * CAPTURE_MS as usize / 1_000;

/// Envelope columns kept, sized to the pixel columns the panel's sweep is given, so one
/// column is one pixel column and nothing has to be decimated to draw it.
pub const ENVELOPE_COLUMNS: usize = 200;

const FULL_SCALE_LOG2_16: i32 = 16 * 15;

/// The same full scale as a peak magnitude, for comparisons that are about amplitude rather
/// than about a bar's position on the band.
pub const FULL_SCALE_LSB: u16 = 1 << 15;

const SCOPE_FLOOR_LOG2_16: i32 = 0;

const SCOPE_SPAN_LOG2_16: i32 = FULL_SCALE_LOG2_16 - SCOPE_FLOOR_LOG2_16;

/// The window's floor in decibels, which [`dbfs`] bottoms out at.
pub const SCOPE_FLOOR_DECIBELS: i32 = 90;

const LOG2_16_PER_OCTAVE: i32 = 16;

const MILLIDECIBELS_PER_OCTAVE: i64 = 6021;

const MILLIDECIBELS_PER_LOG2_16_UNIT: i64 = MILLIDECIBELS_PER_OCTAVE / 16;

const MANTISSA_BITS: u32 = 4;

const LOG2_16_CHORD_ERROR: [i8; 1 << MANTISSA_BITS] =
    [0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0];

fn log2_16(value: u16) -> i32 {
    if value == 0 {
        return 0;
    }
    let value = u32::from(value);
    let octave = 31 - value.leading_zeros();
    let normalised = value << (31 - octave);
    let mantissa = ((normalised >> (31 - MANTISSA_BITS)) & ((1 << MANTISSA_BITS) - 1)) as usize;
    LOG2_16_PER_OCTAVE * octave as i32 + mantissa as i32 + LOG2_16_CHORD_ERROR[mantissa] as i32
}

/// A peak in LSB as a `0..=255` bar height, from `SCOPE_FLOOR_LOG2_16` to full scale. Here
/// rather than beside the panel so it stays checkable: a bar height stuck at zero looks
/// exactly like silence.
pub fn scope_height(peak_lsb: u16) -> u8 {
    let height =
        (log2_16(peak_lsb) - SCOPE_FLOOR_LOG2_16) * i32::from(u8::MAX) / SCOPE_SPAN_LOG2_16;
    height.clamp(0, i32::from(u8::MAX)) as u8
}

/// A peak in LSB as a linear fraction of full scale in `0..=255`, rounded up so any
/// non-silent column keeps at least one pixel on the footer wave.
pub fn wave_level(peak_lsb: u16) -> u8 {
    let full_scale = u32::from(FULL_SCALE_LSB);
    let scaled = u32::from(peak_lsb) * 255;
    scaled.div_ceil(full_scale).min(u32::from(u8::MAX)) as u8
}

/// A peak in LSB as decibels below full scale, to the nearest decibel, never reading below
/// the window's [`SCOPE_FLOOR_DECIBELS`] and never above 0 — the numeric half of what a
/// meter shows, since 3000 LSB is not a level anyone can judge and −21 dBFS is.
pub fn dbfs(peak_lsb: u16) -> i16 {
    let below_rail = FULL_SCALE_LOG2_16 - log2_16(peak_lsb);
    let milli = i64::from(below_rail.max(0)) * MILLIDECIBELS_PER_LOG2_16_UNIT;
    let decibels = -(((milli + 500) / 1_000) as i32);
    decibels.clamp(-SCOPE_FLOOR_DECIBELS, 0) as i16
}

/// A [`dbfs`] reading as a sound pressure level: the same decibel count with the
/// microphone's own reference added back on, so 0 dBFS reads as whatever the hardware calls
/// full scale instead of as a number only this code can judge.
pub fn spl(dbfs: i16, offset_decibels: i16) -> i16 {
    dbfs + offset_decibels
}

/// How much of its height a bar may lose per column, as a shift: 1/16 is 0.561 dB per column, 56 dB/s
/// at [`COLUMN_MS`]. A needle-slow release would leave every transient 30 dB above the floor for the
/// whole sweep; 1/16 crosses [`SCOPE_FLOOR_DECIBELS`] in four-fifths of [`ENVELOPE_COLUMNS`].
pub const RELEASE_SHIFT: u32 = 4;

/// The peak a bar is drawn at this column: its own, or the one before it after one step of
/// the release ballistics, whichever is higher.
pub fn released_peak(measured: u16, previous: u16) -> u16 {
    let floor = previous.saturating_sub((previous >> RELEASE_SHIFT).max(1));
    measured.max(floor)
}
