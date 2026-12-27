/// How long a corner change is given to settle before the envelope covering it is read.
pub const CORNER_SETTLE_MS: u64 = 3_000;

/// What a corner walk wants the capture to do on this poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerStep {
    Settling,
    Write(u8),
    Read(u8),
    Done,
}

/// A one-shot walk of a filter's corner codes, so a board can report what each corner reads
/// on the real room rather than which of them it expected to.
#[derive(Debug, Clone, Copy)]
pub struct CornerSweep {
    codes: u8,
    next: u8,
    reading: Option<u8>,
    written_at_ms: u64,
}

impl CornerSweep {
    /// A walk of `codes` corner codes, numbered from zero.
    pub const fn new(codes: u8) -> Self {
        Self {
            codes,
            next: 0,
            reading: None,
            written_at_ms: 0,
        }
    }

    /// Advances the walk by one poll and says what to do.
    pub fn step(&mut self, now_ms: u64) -> CornerStep {
        if let Some(code) = self.reading {
            if now_ms.saturating_sub(self.written_at_ms) < CORNER_SETTLE_MS {
                return CornerStep::Settling;
            }
            self.reading = None;
            return CornerStep::Read(code);
        }
        if self.next >= self.codes {
            return CornerStep::Done;
        }
        let code = self.next;
        self.next += 1;
        self.reading = Some(code);
        self.written_at_ms = now_ms;
        CornerStep::Write(code)
    }
}
