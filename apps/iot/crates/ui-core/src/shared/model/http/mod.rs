//! The HTTP record: the gateway row, the candidates, their results, and the run in the air.
//! Requests are keyed by row and carried by a fixed set of lanes, so a check-all goes out
//! [`HTTP_LANES`] at a time rather than one after another.

use crate::drivers::http::{HttpError, Url};

/// How many addresses the test page keeps under its dropdown, the gateway row included.
pub const HTTP_CANDIDATES: usize = 6;

/// How many requests may be in the air at once. embassy-net resolves four names concurrently,
/// so a fifth would fail before it left the device.
pub const HTTP_LANES: usize = 4;

/// The row DHCP fills; it stays first and is never removed or edited by hand.
pub const GATEWAY_ROW: usize = 0;

/// What one request ended as: the status and body size, or the reason there is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchReport {
    Done { status: u16, bytes: u32 },
    Failed(HttpError),
}

/// One request's ending and the time the worker measured for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub outcome: FetchReport,
    pub ms: u32,
}

impl Answer {
    pub const fn new(outcome: FetchReport, ms: u32) -> Self {
        Self { outcome, ms }
    }
}

/// What a lane hands back: the row it was given and the answer it produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub row: u8,
    pub answer: Answer,
}

/// One bit per row, or per lane: both counts stay under eight.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bits(pub(crate) u8);

impl Bits {
    pub const NONE: Self = Self(0);
    /// Every lane a request may occupy.
    pub const LANES: Self = Self::rows(HTTP_LANES as u8);

    pub const fn one(bit: u8) -> Self {
        Self(1 << bit)
    }

    /// The bits `0..count`.
    pub const fn rows(count: u8) -> Self {
        Self(if count >= 8 {
            u8::MAX
        } else {
            (1u8 << count) - 1
        })
    }

    pub const fn has(self, bit: u8) -> bool {
        self.0 & (1 << bit) != 0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn without(self, bit: u8) -> Self {
        self.and_not(Self::one(bit))
    }

    pub const fn and_not(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn lowest(self) -> Option<u8> {
        if self.0 == 0 {
            None
        } else {
            Some(self.0.trailing_zeros() as u8)
        }
    }
}

/// How many rows a check-all has answered and how many it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    pub answered: u8,
    pub total: u8,
}

/// One request a frame may start: its row, its address and the lane that carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dispatch {
    pub lane: u8,
    pub row: u8,
    pub url: Url,
}

/// Where a run stands. The three sets make a request a row on a lane: `want` the rows it has
/// not started, `rows` the rows in the air, `lanes` the channels they hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Running {
        /// A check-all, rather than one row.
        batch: bool,
        /// What the result line counts.
        tally: Tally,
        want: Bits,
        rows: Bits,
        lanes: Bits,
        /// Set by `stop`: the coordinator broadcasts a cancel and clears it.
        cancel: bool,
    },
}

impl Phase {
    const fn is_running(self) -> bool {
        !matches!(self, Self::Idle)
    }

    fn is_batch(self) -> bool {
        matches!(self, Self::Running { batch: true, .. })
    }

    fn has_row(self, row: u8) -> bool {
        matches!(self, Self::Running { rows, .. } if rows.has(row))
    }

    const fn drained(self) -> bool {
        match self {
            Self::Running { want, lanes, .. } => want.is_empty() && lanes.is_empty(),
            Self::Idle => false,
        }
    }
}

/// The candidates, their results and the requests in flight. RAM only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HttpState {
    pub last: Option<Answer>,
    /// Row [`GATEWAY_ROW`] is empty until DHCP answers with one.
    pub candidates: [Url; HTTP_CANDIDATES],
    pub count: u8,
    pub results: [Option<Answer>; HTTP_CANDIDATES],
    pub(crate) phase: Phase,
    /// The tally of the last check-all, kept until the next run starts.
    pub(crate) last_batch: Option<Tally>,
    /// A gateway that arrived while a request was live, to be placed once it lands.
    pub(crate) queued_gateway: Option<[u8; 4]>,
}

impl HttpState {
    /// The rows a fresh device offers: an empty gateway slot and two connectivity hosts.
    pub fn seeded() -> Self {
        let mut state = Self {
            count: GATEWAY_ROW as u8 + 1,
            ..Self::default()
        };
        for text in [
            "http://detectportal.firefox.com/success.txt",
            "http://github.com/",
        ] {
            if let Some(url) = Url::parse(text) {
                state.add(url);
            }
        }
        state
    }

    pub fn is_running(&self) -> bool {
        self.phase.is_running()
    }

    pub fn is_batch(&self) -> bool {
        self.phase.is_batch()
    }

    pub fn row_in_flight(&self, row: u8) -> bool {
        self.phase.has_row(row)
    }

    /// The answered count and the row count of the last or current check-all.
    pub fn batch_result(&self) -> Option<Tally> {
        match self.phase {
            Phase::Running {
                batch: true, tally, ..
            } => Some(tally),
            _ => self.last_batch,
        }
    }

    /// The row holding `bytes`, if one does.
    pub fn row_of(&self, bytes: &[u8]) -> Option<u8> {
        if bytes.is_empty() {
            return None;
        }
        self.candidates[..usize::from(self.count)]
            .iter()
            .position(|url| !url.is_empty() && url.as_bytes() == bytes)
            .map(|index| index as u8)
    }

    /// Adds `url`, or reuses the row already holding it; a full list replaces its last row.
    pub fn add(&mut self, url: Url) -> u8 {
        if let Some(row) = self.row_of(url.as_bytes()) {
            return row;
        }
        let index = if usize::from(self.count) < HTTP_CANDIDATES {
            usize::from(self.count).max(1)
        } else {
            HTTP_CANDIDATES - 1
        };
        self.candidates[index] = url;
        self.results[index] = None;
        self.count = self.count.max(index as u8 + 1);
        index as u8
    }

    /// Drops a candidate and shifts the rows after it; the gateway row and a live run stay.
    pub fn remove(&mut self, url: Url) -> bool {
        if self.is_running() {
            return false;
        }
        let Some(row) = self.row_of(url.as_bytes()) else {
            return false;
        };
        let row = usize::from(row);
        if row == GATEWAY_ROW {
            return false;
        }
        let count = usize::from(self.count);
        for index in row..count - 1 {
            self.candidates[index] = self.candidates[index + 1];
            self.results[index] = self.results[index + 1];
        }
        self.candidates[count - 1] = Url::empty();
        self.results[count - 1] = None;
        self.count -= 1;
        true
    }

    /// Puts DHCP's gateway in the first row, waiting for a live request to land first.
    pub fn adopt_gateway(&mut self, octets: [u8; 4]) {
        let url = Url::from_ipv4(octets);
        if self.candidates[GATEWAY_ROW] == url {
            return;
        }
        if self.is_running() {
            self.queued_gateway = Some(octets);
            return;
        }
        self.place_gateway(url);
    }

    fn place_gateway(&mut self, url: Url) {
        self.remove(url);
        self.candidates[GATEWAY_ROW] = url;
        self.results[GATEWAY_ROW] = None;
        self.count = self.count.max(GATEWAY_ROW as u8 + 1);
    }

    /// Starts a run over `url`, which joins the list first: a result is drawn in a row.
    pub fn start_one(&mut self, url: Url) -> bool {
        if self.is_running() {
            return false;
        }
        let row = self.add(url);
        self.last_batch = None;
        self.phase = Phase::Running {
            batch: false,
            tally: Tally {
                answered: 0,
                total: 1,
            },
            want: Bits::one(row),
            rows: Bits::NONE,
            lanes: Bits::NONE,
            cancel: false,
        };
        true
    }

    /// Starts a run over every row. No gateway, no run.
    pub fn start_batch(&mut self) -> bool {
        if self.is_running() || self.candidates[GATEWAY_ROW].is_empty() {
            return false;
        }
        self.results = [None; HTTP_CANDIDATES];
        self.last_batch = None;
        self.phase = Phase::Running {
            batch: true,
            tally: Tally {
                answered: 0,
                total: self.count,
            },
            want: Bits::rows(self.count),
            rows: Bits::NONE,
            lanes: Bits::NONE,
            cancel: false,
        };
        true
    }

    /// Ends the run: nothing new starts, and what is in the air is cancelled.
    pub fn stop(&mut self) {
        if let Phase::Running { want, cancel, .. } = &mut self.phase {
            *want = Bits::NONE;
            *cancel = true;
        }
        self.finish_if_drained();
    }

    /// The next request this frame may start: a row still wanted on a lane still free.
    pub fn dispatch(&mut self) -> Option<Dispatch> {
        let (row, lane) = {
            let Phase::Running {
                want, rows, lanes, ..
            } = &mut self.phase
            else {
                return None;
            };
            let row = want.lowest()?;
            let lane = Bits::LANES.and_not(*lanes).lowest()?;
            *want = want.without(row);
            *rows = rows.union(Bits::one(row));
            *lanes = lanes.union(Bits::one(lane));
            (row, lane)
        };
        Some(Dispatch {
            lane,
            row,
            url: self.candidates[usize::from(row)],
        })
    }

    /// Records `report` in its row and frees the lane it came back on.
    pub fn land(&mut self, lane: u8, report: Report) {
        if !self.is_running() {
            debug_assert!(false, "a report with no run: {report:?}");
            return;
        }
        let answer = report.answer;
        if usize::from(report.row) < HTTP_CANDIDATES {
            self.results[usize::from(report.row)] = Some(answer);
        }
        self.last = Some(answer);
        let answered = matches!(answer.outcome, FetchReport::Done { .. });
        if let Phase::Running {
            rows,
            lanes,
            batch,
            tally,
            ..
        } = &mut self.phase
        {
            *rows = rows.without(report.row);
            *lanes = lanes.without(lane);
            if *batch && answered {
                tally.answered += 1;
            }
        }
        self.finish_if_drained();
    }

    /// Takes the stop flag once, so one frame broadcasts one cancel.
    pub fn take_cancel(&mut self) -> bool {
        match &mut self.phase {
            Phase::Running { cancel, .. } => core::mem::replace(cancel, false),
            Phase::Idle => false,
        }
    }

    fn finish_if_drained(&mut self) {
        if !self.phase.drained() {
            return;
        }
        if let Phase::Running {
            batch: true, tally, ..
        } = self.phase
        {
            self.last_batch = Some(tally);
        }
        self.phase = Phase::Idle;
        self.adopt_queued();
    }

    fn adopt_queued(&mut self) {
        if let Some(octets) = self.queued_gateway.take() {
            self.place_gateway(Url::from_ipv4(octets));
        }
    }
}

/// What the coordinator asks one lane of the HTTP worker for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpCommand {
    /// Fetch `url` once and report it against `row`.
    Get { row: u8, url: Url },
    /// Drop whatever this lane has in the air.
    Cancel,
}

#[cfg(test)]
mod tests;
