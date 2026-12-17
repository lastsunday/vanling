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
