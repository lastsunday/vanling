use super::metrics::{
    ENVELOPE_COLUMNS, FULL_SCALE_LSB, SAMPLES_PER_COLUMN, released_peak, wave_level,
};
use super::weighting::{AWeight, DbaMeter};

/// Peak envelope of a capture: one column per [`SAMPLES_PER_COLUMN`] samples, each the
/// loudest absolute sample in its window, wrapping once full.
#[derive(Debug, Clone, Copy)]
pub struct AudioEnvelope {
    pub(crate) columns: [u16; ENVELOPE_COLUMNS],
    pub(crate) weighted_columns: [u16; ENVELOPE_COLUMNS],
    pub(crate) rms: [u16; ENVELOPE_COLUMNS],
    pub(crate) weighted_rms: [u16; ENVELOPE_COLUMNS],
    pub(crate) cursor: u16,
    pub(crate) committed: u8,
    pub(crate) peak: u16,
    pub(crate) weighted_peak: u16,
    pub(crate) sum_squares: u64,
    pub(crate) weighted_sum_squares: u64,
    pub(crate) weight: AWeight,
    pub(crate) dba: DbaMeter,
    pub(crate) filled: u16,
    pub(crate) clipped: bool,
    pub(crate) columns_since_clip: Option<u16>,
}

impl Default for AudioEnvelope {
    fn default() -> Self {
        Self::ZERO
    }
}

impl PartialEq for AudioEnvelope {
    fn eq(&self, other: &Self) -> bool {
        self.columns == other.columns
            && self.weighted_columns == other.weighted_columns
            && self.rms == other.rms
            && self.weighted_rms == other.weighted_rms
            && self.committed == other.committed
            && self.clipped == other.clipped
            && self.columns_since_clip == other.columns_since_clip
    }
}

impl Eq for AudioEnvelope {}

impl AudioEnvelope {
    /// A blank envelope: nothing committed, every column zero.
    pub const ZERO: Self = Self {
        columns: [0; ENVELOPE_COLUMNS],
        weighted_columns: [0; ENVELOPE_COLUMNS],
        rms: [0; ENVELOPE_COLUMNS],
        weighted_rms: [0; ENVELOPE_COLUMNS],
        cursor: 0,
        committed: 0,
        peak: 0,
        weighted_peak: 0,
        sum_squares: 0,
        weighted_sum_squares: 0,
        weight: AWeight::new(),
        dba: DbaMeter::new(),
        filled: 0,
        clipped: false,
        columns_since_clip: None,
    };

    /// Folds samples in, closing and advancing a column every [`SAMPLES_PER_COLUMN`].
    pub fn push(&mut self, samples: &[i16]) {
        for &sample in samples {
            // `unsigned_abs` rather than `abs`, which overflows on `i16::MIN`:
            // that sample is the one true full-scale peak and must survive.
            let square = u32::from(sample.unsigned_abs());
            self.peak = self.peak.max(square as u16);
            self.sum_squares += u64::from(square * square);
            let weighted = self.weight.filter(sample);
            self.dba.update(weighted);
            let wsquare = u32::from(weighted.unsigned_abs());
            self.weighted_peak = self.weighted_peak.max(wsquare as u16);
            self.weighted_sum_squares += u64::from(wsquare * wsquare);
            self.filled += 1;
            if self.filled >= SAMPLES_PER_COLUMN {
                self.close_column();
            }
        }
    }

    fn close_column(&mut self) {
        let cursor = self.cursor as usize;
        self.columns[cursor] = self.peak;
        self.rms[cursor] = (self.sum_squares / u64::from(self.filled)).isqrt() as u16;
        self.weighted_columns[cursor] = self.weighted_peak;
        self.weighted_rms[cursor] =
            (self.weighted_sum_squares / u64::from(self.filled)).isqrt() as u16;
        if self.peak >= FULL_SCALE_LSB {
            self.clipped = true;
            self.columns_since_clip = Some(0);
        } else if let Some(age) = self.columns_since_clip {
            self.columns_since_clip = (age + 1 < ENVELOPE_COLUMNS as u16).then_some(age + 1);
        }
        self.cursor += 1;
        if self.cursor as usize == ENVELOPE_COLUMNS {
            self.cursor = 0;
        }
        self.committed = (self.committed + 1).min(ENVELOPE_COLUMNS as u8);
        self.peak = 0;
        self.sum_squares = 0;
        self.weighted_peak = 0;
        self.weighted_sum_squares = 0;
        self.filled = 0;
    }

    /// The A-weighted level as an RMS in LSB, saturating after the sample the meter last
    /// folded.
    pub const fn dba_lsb(&self) -> u16 {
        self.dba.level_lsb()
    }

    /// The whole window, oldest column first.
    #[cfg(test)]
    pub fn columns(&self) -> &[u16; ENVELOPE_COLUMNS] {
        &self.columns
    }

    /// The whole A-weighted window, raw peaks through the filter, same layout as
    /// [`columns`](Self::columns).
    #[cfg(test)]
    pub fn weighted_columns(&self) -> &[u16; ENVELOPE_COLUMNS] {
        &self.weighted_columns
    }

    fn column_by_age_from(&self, source: &[u16; ENVELOPE_COLUMNS], age: usize) -> u16 {
        if age >= usize::from(self.committed) {
            return 0;
        }
        let oldest = if usize::from(self.committed) == ENVELOPE_COLUMNS {
            self.cursor as usize
        } else {
            0
        };
        source[(oldest + age) % ENVELOPE_COLUMNS]
    }

    /// The unweighted columns, oldest first, with the release ballistics of `released_peak`
    /// threaded through in time order.
    #[cfg(test)]
    pub fn released_peaks(&self) -> [u16; ENVELOPE_COLUMNS] {
        self.released_from(&self.columns)
    }

    /// The same release ballistics over the A-weighted columns.
    pub fn weighted_released_peaks(&self) -> [u16; ENVELOPE_COLUMNS] {
        self.released_from(&self.weighted_columns)
    }

    /// The newest `N` weighted columns as linear peak fractions in `0..=255`, oldest first.
    /// The release window before them still runs, so a transient falls off the footer as it
    /// does the sweep.
    pub fn recent_scope<const N: usize>(&self) -> [u8; N] {
        let mut out = [0u8; N];
        let committed = usize::from(self.committed).min(ENVELOPE_COLUMNS);
        let skip = committed.saturating_sub(N);
        let mut previous = 0u16;
        for age in 0..committed {
            previous = released_peak(
                self.column_by_age_from(&self.weighted_columns, age),
                previous,
            );
            if age >= skip {
                out[age - skip] = wave_level(previous);
            }
        }
        out
    }

    fn released_from(&self, source: &[u16; ENVELOPE_COLUMNS]) -> [u16; ENVELOPE_COLUMNS] {
        let mut out = [0_u16; ENVELOPE_COLUMNS];
        let mut previous = 0;
        for (age, bar) in out.iter_mut().enumerate() {
            previous = released_peak(self.column_by_age_from(source, age), previous);
            *bar = previous;
        }
        out
    }

    /// Each column's RMS in LSB, oldest first, for the inner bar that tells a sustained
    /// level from a lone transient.
    pub fn rms_columns(&self) -> [u16; ENVELOPE_COLUMNS] {
        self.rms_by_age_from(&self.rms)
    }

    /// [`rms_columns`](Self::rms_columns) over the A-weighted RMS.
    pub fn weighted_rms_columns(&self) -> [u16; ENVELOPE_COLUMNS] {
        self.rms_by_age_from(&self.weighted_rms)
    }

    fn rms_by_age_from(&self, source: &[u16; ENVELOPE_COLUMNS]) -> [u16; ENVELOPE_COLUMNS] {
        let mut out = [0_u16; ENVELOPE_COLUMNS];
        for (age, level) in out.iter_mut().enumerate() {
            if age >= usize::from(self.committed) {
                break;
            }
            let oldest = if usize::from(self.committed) == ENVELOPE_COLUMNS {
                self.cursor as usize
            } else {
                0
            };
            *level = source[(oldest + age) % ENVELOPE_COLUMNS];
        }
        out
    }

    /// The window's loudest peak in LSB, the peak-hold a readout shows; zero until the
    /// first column commits.
    pub fn loudest(&self) -> u16 {
        self.columns[..usize::from(self.committed)]
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
    }

    /// The window's loudest RMS column, in LSB — the sustained level a panel reads as
    /// loudness.
    pub fn loudest_rms(&self) -> u16 {
        self.rms_columns()[..usize::from(self.committed)]
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
    }

    /// The window's median RMS column, in LSB — a floor rather than a peak.
    pub fn floor_rms(&self) -> u16 {
        let committed = usize::from(self.committed);
        if committed == 0 {
            return 0;
        }
        let mut window = self.rms_columns();
        window[..committed].sort_unstable();
        window[committed / 2]
    }

    /// Whether any column has reached full scale since this capture started.
    pub fn clipped(&self) -> bool {
        self.clipped
    }

    /// How many columns back the last full-scale column is, while it is still in the window
    /// — where on the sweep to mark it.
    pub fn clipped_age(&self) -> Option<usize> {
        let age = usize::from(self.columns_since_clip?);
        (age < usize::from(self.committed)).then_some(age)
    }

    /// Columns of history the window holds, clamped to [`ENVELOPE_COLUMNS`].
    pub fn committed(&self) -> u8 {
        self.committed
    }

    /// True while a window is partly filled and its column is still the previous value, so
    /// a panel drawing on poll rather than on sample count shows the newest bar a poll
    /// late.
    #[cfg(test)]
    pub fn mid_window(&self) -> bool {
        self.filled > 0
    }
}
