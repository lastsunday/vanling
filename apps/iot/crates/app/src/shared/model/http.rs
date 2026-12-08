//! The HTTP record: the gateway row, the candidates, the batch, and what the last request ended as.

use iot_core::drivers::http::{HttpError, Url};

/// How many addresses the test page keeps under its dropdown, the gateway row included.
pub const HTTP_CANDIDATES: usize = 6;

/// The row DHCP fills; it stays first and is never removed or edited by hand.
pub const GATEWAY_ROW: usize = 0;

/// What one request ended as: the status and body size, or the reason there is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchReport {
    Done { status: u16, bytes: u32 },
    Failed(HttpError),
}

/// A report with the time it took from the frame it started to the frame it landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tested {
    pub report: FetchReport,
    pub ms: u32,
}

impl Tested {
    const fn new(report: FetchReport, ms: u32) -> Self {
        Self { report, ms }
    }
}

/// Which rows a check-all run still has to visit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    pub next: u8,
    pub total: u8,
}

/// The candidates, their results and the request in flight. RAM only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HttpState {
    pub last: Option<Tested>,
    /// Row [`GATEWAY_ROW`] is empty until DHCP answers with one.
    pub candidates: [Url; HTTP_CANDIDATES],
    pub count: u8,
    pub results: [Option<Tested>; HTTP_CANDIDATES],
    pub batch: Option<Batch>,
    pub pending: bool,
    /// The row the in-flight request belongs to, when its address is a row.
    pub inflight: Option<u8>,
    pub started_ms: Option<u32>,
    /// A gateway that arrived while a request was live, to be placed once it lands.
    queued_gateway: Option<[u8; 4]>,
}

impl HttpState {
    /// The rows a fresh device offers: an empty gateway slot and two public hosts.
    pub fn seeded() -> Self {
        let mut state = Self {
            count: GATEWAY_ROW as u8 + 1,
            ..Self::default()
        };
        for text in ["http://example.com/", "http://github.com/"] {
            if let Some(url) = Url::parse(text) {
                state.push(url);
            }
        }
        state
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
    pub fn push(&mut self, url: Url) -> u8 {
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

    /// Drops a candidate and shifts the rows after it; the gateway row and a live request stay.
    pub fn remove(&mut self, url: Url) -> bool {
        if self.pending {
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
        if self.pending {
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

    /// Marks one request in flight; the row is the one its address names, if any.
    pub fn start(&mut self, url: Url) {
        self.pending = true;
        self.inflight = self.row_of(url.as_bytes());
        self.started_ms = None;
    }

    /// Starts a run over every row and answers the first address. No gateway, no run.
    pub fn start_batch(&mut self) -> Option<Url> {
        if self.pending || self.candidates[GATEWAY_ROW].is_empty() {
            return None;
        }
        self.results = [None; HTTP_CANDIDATES];
        self.batch = Some(Batch {
            next: GATEWAY_ROW as u8,
            total: self.count,
        });
        self.pending = true;
        self.inflight = Some(GATEWAY_ROW as u8);
        self.started_ms = None;
        Some(self.candidates[GATEWAY_ROW])
    }

    /// Stops after the request in flight; its cancellation still lands in its row.
    pub fn stop(&mut self) {
        self.batch = None;
    }

    /// Stamps the frame a request began in, if the record has not stamped it yet.
    pub fn mark_started(&mut self, now_ms: u32) {
        if self.pending && self.started_ms.is_none() {
            self.started_ms = Some(now_ms);
        }
    }

    /// Records `report` in its row and answers the next address of a run, if any.
    pub fn land(&mut self, report: FetchReport, now_ms: u32) -> Option<Url> {
        let ms = self
            .started_ms
            .map_or(0, |started| now_ms.wrapping_sub(started));
        let tested = Tested::new(report, ms);
        if let Some(row) = self.inflight
            && usize::from(row) < HTTP_CANDIDATES
        {
            self.results[usize::from(row)] = Some(tested);
        }
        self.last = Some(tested);
        self.inflight = None;
        self.started_ms = None;
        let Some(batch) = self.batch else {
            self.pending = false;
            self.adopt_queued();
            return None;
        };
        let next = batch.next + 1;
        if next >= batch.total {
            self.batch = None;
            self.pending = false;
            self.adopt_queued();
            return None;
        }
        self.batch = Some(Batch {
            next,
            total: batch.total,
        });
        self.inflight = Some(next);
        self.started_ms = Some(now_ms);
        Some(self.candidates[usize::from(next)])
    }

    fn adopt_queued(&mut self) {
        if let Some(octets) = self.queued_gateway.take() {
            self.place_gateway(Url::from_ipv4(octets));
        }
    }
}

/// What the page asks the HTTP worker for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpCommand {
    /// Fetch `url` once.
    Get { url: Url },
    /// Drop the request in flight.
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded() -> HttpState {
        HttpState::seeded()
    }

    #[test]
    fn a_fresh_state_reserves_the_gateway_row_and_offers_two_hosts() {
        let state = seeded();
        assert_eq!(state.count, 3);
        assert!(state.candidates[GATEWAY_ROW].is_empty());
        assert_eq!(state.candidates[1].as_str(), "http://example.com/");
        assert_eq!(state.candidates[2].as_str(), "http://github.com/");
        assert_eq!(state.results, [None; HTTP_CANDIDATES]);
    }

    #[test]
    fn a_gateway_fills_the_first_row_and_takes_a_duplicate_with_it() {
        let mut state = seeded();
        let gateway = Url::from_ipv4([192, 168, 1, 1]);
        state.push(gateway);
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
    fn a_gateway_waits_for_a_live_request_to_land() {
        let mut state = seeded();
        state.start(state.candidates[1]);
        state.adopt_gateway([10, 0, 0, 1]);
        assert!(state.candidates[GATEWAY_ROW].is_empty());
        state.land(
            FetchReport::Done {
                status: 200,
                bytes: 0,
            },
            10,
        );
        assert_eq!(state.candidates[GATEWAY_ROW].as_str(), "http://10.0.0.1/");
    }

    #[test]
    fn a_duplicate_keeps_one_row_and_a_full_list_replaces_its_last() {
        let mut state = seeded();
        let count = state.count;
        assert_eq!(state.push(state.candidates[1]), 1);
        assert_eq!(state.count, count);

        for text in [
            "http://a.test/",
            "http://b.test/",
            "http://c.test/",
            "http://d.test/",
            "http://e.test/",
        ] {
            state.push(Url::parse(text).expect("a plain URL"));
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
    fn a_batch_visits_every_row_in_order_and_stops_after_the_last() {
        let mut state = seeded();
        state.adopt_gateway([10, 0, 0, 1]);
        let total = state.count;
        let first = state.start_batch().expect("a gateway starts the run");
        assert_eq!(first, state.candidates[GATEWAY_ROW]);
        assert_eq!(state.inflight, Some(GATEWAY_ROW as u8));

        for row in 0..total {
            assert_eq!(state.inflight, Some(row));
            let next = state.land(
                FetchReport::Done {
                    status: 200,
                    bytes: u32::from(row),
                },
                u32::from(row) * 10,
            );
            if row + 1 < total {
                assert_eq!(next, Some(state.candidates[usize::from(row + 1)]));
                assert!(state.pending);
            } else {
                assert_eq!(next, None);
                assert!(!state.pending);
                assert_eq!(state.batch, None);
            }
        }
        assert!(
            state.results[..usize::from(total)]
                .iter()
                .all(Option::is_some)
        );
    }

    #[test]
    fn a_run_without_a_gateway_does_not_start() {
        let mut state = seeded();
        assert_eq!(state.start_batch(), None);
        assert!(!state.pending);
    }

    #[test]
    fn a_stop_lets_the_request_in_flight_land_and_ends_the_run() {
        let mut state = seeded();
        state.adopt_gateway([10, 0, 0, 1]);
        state.start_batch().expect("a gateway starts the run");
        state.land(
            FetchReport::Done {
                status: 200,
                bytes: 1,
            },
            10,
        );
        state.stop();
        assert_eq!(state.batch, None);
        assert!(state.pending, "the request in flight is still running");

        let next = state.land(FetchReport::Failed(HttpError::Cancelled), 20);
        assert_eq!(next, None);
        assert!(!state.pending);
        assert_eq!(state.inflight, None);
        assert_eq!(state.results[1].expect("the cancelled row landed").ms, 10);
    }

    #[test]
    fn a_single_request_marks_only_the_row_it_names() {
        let mut state = seeded();
        let url = state.candidates[2];
        state.start(url);
        state.mark_started(0);
        assert_eq!(state.inflight, Some(2));
        assert_eq!(
            state.land(
                FetchReport::Done {
                    status: 204,
                    bytes: 0
                },
                85
            ),
            None
        );
        assert_eq!(
            state.results[2],
            Some(Tested::new(
                FetchReport::Done {
                    status: 204,
                    bytes: 0
                },
                85
            ))
        );
        assert_eq!(state.results[1], None);
        assert!(!state.pending);
    }

    #[test]
    fn the_clock_starts_at_the_frame_the_request_began() {
        let mut state = seeded();
        state.start(state.candidates[1]);
        state.mark_started(1_000);
        state.mark_started(1_010);
        state.land(FetchReport::Failed(HttpError::Connect), 1_085);
        assert_eq!(state.last.expect("a report landed").ms, 85);
    }
}
