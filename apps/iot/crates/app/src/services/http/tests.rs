use super::*;
use crate::services::Service;
use crate::shared::intent::HttpIntent;
use crate::shared::model::{Answer, FetchReport, GATEWAY_ROW, HttpState, Report};
use iot_core::drivers::http::{HttpError, Url};

fn state() -> DeviceState {
    let mut state = DeviceState::default();
    state.http = HttpState::seeded();
    state.http.adopt_gateway([192, 168, 1, 1]);
    state
}

#[test]
fn a_get_intent_puts_the_row_it_names_first_in_line() {
    let mut state = state();
    let url = state.http.candidates[1];
    let mut service = HttpService;
    let (command, effects) = service.apply(&BusinessIntent::Http(HttpIntent::Get(url)), &mut state);
    assert_eq!(command, None, "the coordinator derives the request");
    assert_eq!(effects, Effects::NONE);
    assert!(state.http.is_running());
    assert!(!state.http.is_batch());
    assert_eq!(
        state
            .http
            .dispatch()
            .map(|dispatch| (dispatch.row, dispatch.url)),
        Some((1, url))
    );
}

#[test]
fn a_second_get_while_one_is_live_leaves_the_run_alone() {
    let mut state = state();
    let first = state.http.candidates[1];
    let mut service = HttpService;
    let _ = service.apply(&BusinessIntent::Http(HttpIntent::Get(first)), &mut state);
    let _ = service.apply(
        &BusinessIntent::Http(HttpIntent::Get(state.http.candidates[GATEWAY_ROW])),
        &mut state,
    );
    assert_eq!(
        state.http.dispatch().map(|dispatch| dispatch.row),
        Some(1),
        "the row that was already queued is the one that goes out"
    );
    assert!(
        state.http.dispatch().is_none(),
        "and the second intent added nothing behind it"
    );
}

#[test]
fn add_keeps_the_candidate() {
    let mut state = state();
    let url = Url::parse("http://new.test/").expect("a plain URL");
    let count = state.http.count;
    let mut service = HttpService;
    let (command, effects) = service.apply(&BusinessIntent::Http(HttpIntent::Add(url)), &mut state);
    assert_eq!(command, None);
    assert_eq!(effects, Effects::NONE);
    assert_eq!(state.http.count, count + 1);
    assert_eq!(state.http.candidates[usize::from(count)], url);
}

#[test]
fn remove_drops_a_candidate() {
    let mut state = state();
    let url = state.http.candidates[1];
    let count = state.http.count;
    let mut service = HttpService;
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::Remove(url)), &mut state);
    assert_eq!(command, None);
    assert_eq!(state.http.count, count - 1);
    assert_eq!(state.http.row_of(url.as_bytes()), None);
}

#[test]
fn check_all_starts_every_row_and_stop_cancels_what_is_in_the_air() {
    let mut state = state();
    let mut service = HttpService;
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::CheckAll), &mut state);
    assert_eq!(command, None);
    assert!(state.http.is_batch());

    let dispatch = state.http.dispatch().expect("the first row goes out");
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::Stop), &mut state);
    assert_eq!(command, None);
    assert!(state.http.take_cancel(), "stop asks every lane to give up");
    assert!(
        state.http.is_running(),
        "the request in flight still has to land"
    );

    state.http.land(
        dispatch.lane,
        Report {
            row: dispatch.row,
            answer: Answer::new(FetchReport::Failed(HttpError::Cancelled), 10),
        },
    );
    assert!(!state.http.is_running());
}

#[test]
fn a_stop_with_nothing_in_the_air_ends_the_run_without_a_cancel() {
    let mut state = state();
    let mut service = HttpService;
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::CheckAll), &mut state);
    assert_eq!(command, None);
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::Stop), &mut state);
    assert_eq!(command, None);
    assert!(!state.http.is_running());
    assert!(!state.http.take_cancel(), "no lane has anything to drop");
}

#[test]
fn a_run_without_a_gateway_does_not_start() {
    let mut state = DeviceState::default();
    state.http = HttpState::seeded();
    let mut service = HttpService;
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::CheckAll), &mut state);
    assert_eq!(command, None);
    assert!(!state.http.is_running());
}
