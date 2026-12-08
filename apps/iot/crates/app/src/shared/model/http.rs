//! The HTTP record: the gateway row, the candidates, their results, and the run in the air.
//!
//! Requests are keyed by row and carried by a fixed set of lanes, so a check-all goes out
//! [`HTTP_LANES`] at a time rather than one after another.

use iot_core::drivers::http::{HttpError, Url};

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
pub struct Bits(u8);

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
    phase: Phase,
    /// The tally of the last check-all, kept until the next run starts.
    last_batch: Option<Tally>,
    /// A gateway that arrived while a request was live, to be placed once it lands.
    queued_gateway: Option<[u8; 4]>,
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
mod tests {
    use super::*;

    const DONE: FetchReport = FetchReport::Done {
        status: 200,
        bytes: 0,
    };

    fn seeded() -> HttpState {
        HttpState::seeded()
    }

    fn six_rows() -> HttpState {
        let mut state = seeded();
        state.adopt_gateway([10, 0, 0, 1]);
        for text in ["http://a.test/", "http://b.test/", "http://c.test/"] {
            state.add(Url::parse(text).expect("a plain URL"));
        }
        state
    }

    /// Drains the rows a frame may start, answering lane and row.
    fn drain(state: &mut HttpState) -> alloc::vec::Vec<(u8, u8)> {
        core::iter::from_fn(|| {
            state
                .dispatch()
                .map(|dispatch| (dispatch.lane, dispatch.row))
        })
        .collect()
    }

    #[test]
    fn a_fresh_state_reserves_the_gateway_row_and_offers_two_hosts() {
        let state = seeded();
        assert_eq!(state.count, 3);
        assert!(state.candidates[GATEWAY_ROW].is_empty());
        assert_eq!(
            state.candidates[1].as_str(),
            "http://detectportal.firefox.com/success.txt"
        );
        assert_eq!(state.candidates[2].as_str(), "http://github.com/");
        assert_eq!(state.results, [None; HTTP_CANDIDATES]);
    }

    #[test]
    fn a_gateway_fills_the_first_row_and_takes_a_duplicate_with_it() {
        let mut state = seeded();
        let gateway = Url::from_ipv4([192, 168, 1, 1]);
        state.add(gateway);
        let count = state.count;
        state.adopt_gateway([192, 168, 1, 1]);
        assert_eq!(state.candidates[GATEWAY_ROW], gateway);
        assert_eq!(
            state.count,
            count - 1,
            "the duplicate candidate leaves as the gateway enters"
        );
        assert_eq!(state.row_of(gateway.as_bytes()), Some(GATEWAY_ROW as u8));
    }

    #[test]
    fn a_gateway_waits_for_a_live_run_to_end() {
        let mut state = seeded();
        assert!(state.start_one(state.candidates[1]));
        state.adopt_gateway([10, 0, 0, 1]);
        assert!(state.candidates[GATEWAY_ROW].is_empty());
        let (lane, row) = drain(&mut state)[0];
        state.land(
            lane,
            Report {
                row,
                answer: Answer::new(DONE, 10),
            },
        );
        assert_eq!(state.candidates[GATEWAY_ROW].as_str(), "http://10.0.0.1/");
    }

    #[test]
    fn a_duplicate_keeps_one_row_and_a_full_list_replaces_its_last() {
        let mut state = seeded();
        let count = state.count;
        assert_eq!(state.add(state.candidates[1]), 1);
        assert_eq!(state.count, count);

        for text in [
            "http://a.test/",
            "http://b.test/",
            "http://c.test/",
            "http://d.test/",
            "http://e.test/",
        ] {
            state.add(Url::parse(text).expect("a plain URL"));
        }
        assert_eq!(state.count, HTTP_CANDIDATES as u8);
        assert_eq!(
            state.candidates[HTTP_CANDIDATES - 1].as_str(),
            "http://e.test/"
        );
        assert!(state.candidates[GATEWAY_ROW].is_empty());
    }

    #[test]
    fn removing_a_candidate_shifts_the_rows_and_keeps_the_gateway() {
        let mut state = seeded();
        let third = state.candidates[2];
        assert!(state.remove(state.candidates[1]));
        assert_eq!(state.candidates[1], third);
        assert_eq!(state.count, 2);
        state.adopt_gateway([192, 168, 1, 1]);
        assert!(!state.remove(state.candidates[GATEWAY_ROW]));
        assert!(!state.candidates[GATEWAY_ROW].is_empty());
    }

    #[test]
    fn a_batch_fills_every_lane_and_the_rest_wait_for_one_to_free() {
        let mut state = six_rows();
        assert_eq!(usize::from(state.count), HTTP_CANDIDATES);
        assert!(state.start_batch());
        let first = drain(&mut state);
        assert_eq!(
            first,
            (0..HTTP_LANES as u8)
                .map(|lane| (lane, lane))
                .collect::<alloc::vec::Vec<_>>(),
            "every lane takes the lowest row still wanted"
        );
        assert_eq!(
            state.batch_result(),
            Some(Tally {
                answered: 0,
                total: HTTP_CANDIDATES as u8
            }),
            "nothing has answered yet"
        );

        state.land(
            2,
            Report {
                row: 2,
                answer: Answer::new(DONE, 10),
            },
        );
        assert_eq!(
            drain(&mut state),
            [(2, HTTP_LANES as u8)],
            "the lane that freed takes the next row"
        );
        assert_eq!(
            state.batch_result(),
            Some(Tally {
                answered: 1,
                total: HTTP_CANDIDATES as u8
            }),
            "the result line counts answered rows, not busy lanes"
        );
        assert!(
            state.is_batch(),
            "the run is not over while a row is wanted"
        );
    }

    #[test]
    fn a_batch_counts_answers_and_keeps_the_tally_until_the_next_run() {
        let mut state = six_rows();
        assert!(state.start_batch());
        let first = drain(&mut state);
        for (lane, row) in &first {
            let outcome = if *row == 1 {
                FetchReport::Failed(HttpError::Connect)
            } else {
                DONE
            };
            state.land(
                *lane,
                Report {
                    row: *row,
                    answer: Answer::new(outcome, 1),
                },
            );
        }
        assert_eq!(
            state.batch_result(),
            Some(Tally {
                answered: 3,
                total: HTTP_CANDIDATES as u8
            }),
            "a failed row is finished but not answered"
        );

        while let Some(dispatch) = state.dispatch() {
            state.land(
                dispatch.lane,
                Report {
                    row: dispatch.row,
                    answer: Answer::new(DONE, 1),
                },
            );
        }
        assert!(!state.is_running());
        assert_eq!(
            state.batch_result(),
            Some(Tally {
                answered: 5,
                total: HTTP_CANDIDATES as u8
            }),
            "the tally survives the end of the run"
        );

        assert!(state.start_one(state.candidates[1]));
        assert_eq!(
            state.batch_result(),
            None,
            "a new single request clears the old batch tally"
        );
    }

    #[test]
    fn a_gateway_that_arrives_mid_batch_waits_for_the_last_row() {
        let mut state = six_rows();
        assert!(state.start_batch());
        let lanes = drain(&mut state);
        state.adopt_gateway([10, 0, 0, 9]);
        assert_eq!(
            state.candidates[GATEWAY_ROW].as_str(),
            "http://10.0.0.1/",
            "the row keeps the old gateway while requests are live"
        );

        for (lane, row) in &lanes[..lanes.len() - 1] {
            state.land(
                *lane,
                Report {
                    row: *row,
                    answer: Answer::new(DONE, 5),
                },
            );
        }
        assert_eq!(
            state.candidates[GATEWAY_ROW].as_str(),
            "http://10.0.0.1/",
            "the last row has not landed yet"
        );

        let (lane, row) = *lanes.last().expect("a lane with a request");
        state.land(
            lane,
            Report {
                row,
                answer: Answer::new(DONE, 6),
            },
        );
        while let Some(dispatch) = state.dispatch() {
            state.land(
                dispatch.lane,
                Report {
                    row: dispatch.row,
                    answer: Answer::new(DONE, 8),
                },
            );
        }
        assert!(!state.is_running());
        assert_eq!(
            state.candidates[GATEWAY_ROW].as_str(),
            "http://10.0.0.9/",
            "the queued gateway takes the row once the run is over"
        );
    }

    #[test]
    fn a_run_without_a_gateway_does_not_start() {
        let mut state = seeded();
        assert!(!state.start_batch());
        assert!(!state.is_running());
    }

    #[test]
    fn a_stop_cancels_every_lane_and_the_run_ends_when_the_last_one_lands() {
        let mut state = six_rows();
        assert!(state.start_batch());
        let lanes = drain(&mut state);
        assert_eq!(lanes.len(), HTTP_LANES);

        state.stop();
        assert!(
            state.take_cancel(),
            "the frame after a stop broadcasts one cancel"
        );
        assert!(!state.take_cancel(), "and only one");
        assert!(state.is_running(), "the requests in the air are still live");

        for (index, (lane, row)) in lanes.iter().enumerate() {
            assert!(
                state.is_running(),
                "the run lasts until the last lane lands"
            );
            state.land(
                *lane,
                Report {
                    row: *row,
                    answer: Answer::new(
                        FetchReport::Failed(HttpError::Cancelled),
                        u32::from(index as u16) + 1,
                    ),
                },
            );
        }
        assert!(!state.is_running());
        assert!(
            state.results[..HTTP_LANES].iter().all(|result| matches!(
                result.expect("landed").outcome,
                FetchReport::Failed(HttpError::Cancelled)
            )),
            "every row that was in the air says it was stopped"
        );
        assert_eq!(
            state.results[HTTP_LANES], None,
            "a row that never went out keeps its empty slot"
        );
    }

    #[test]
    fn a_single_request_marks_only_the_row_it_names() {
        let mut state = seeded();
        let url = state.candidates[2];
        assert!(state.start_one(url));
        let (lane, row) = drain(&mut state)[0];
        assert_eq!(row, 2);
        state.land(
            lane,
            Report {
                row,
                answer: Answer::new(
                    FetchReport::Done {
                        status: 204,
                        bytes: 0,
                    },
                    85,
                ),
            },
        );
        assert_eq!(
            state.results[2],
            Some(Answer::new(
                FetchReport::Done {
                    status: 204,
                    bytes: 0
                },
                85
            ))
        );
        assert_eq!(state.results[1], None);
        assert!(!state.is_running());
        assert_eq!(state.last.expect("a report landed").ms, 85);
    }

    #[test]
    fn a_request_for_a_url_off_the_list_puts_it_in_a_row_first() {
        let mut state = seeded();
        let count = state.count;
        let url = Url::parse("http://typed.test/").expect("a plain URL");
        assert!(state.start_one(url));
        assert_eq!(state.count, count + 1);
        let dispatch = state.dispatch().expect("the row goes out");
        assert_eq!(dispatch.url, url);
        assert_eq!(state.candidates[usize::from(dispatch.row)], url);
    }

    #[test]
    fn the_report_keeps_the_time_the_worker_measured() {
        let mut state = seeded();
        assert!(state.start_one(state.candidates[1]));
        let (lane, row) = drain(&mut state)[0];
        state.land(
            lane,
            Report {
                row,
                answer: Answer::new(FetchReport::Failed(HttpError::Connect), 85),
            },
        );
        assert_eq!(state.last.expect("a report landed").ms, 85);
    }

    #[test]
    fn reports_land_in_their_own_rows_whatever_order_they_arrive_in() {
        let mut state = six_rows();
        assert!(state.start_batch());
        let lanes = drain(&mut state);
        for (index, (lane, row)) in lanes.iter().enumerate().rev() {
            state.land(
                *lane,
                Report {
                    row: *row,
                    answer: Answer::new(
                        FetchReport::Done {
                            status: 200,
                            bytes: index as u32,
                        },
                        index as u32 * 10,
                    ),
                },
            );
        }
        for (index, (_, row)) in lanes.iter().enumerate() {
            assert_eq!(
                state.results[usize::from(*row)].expect("landed").outcome,
                FetchReport::Done {
                    status: 200,
                    bytes: index as u32
                },
                "row {row} holds its own answer"
            );
        }
    }
}
