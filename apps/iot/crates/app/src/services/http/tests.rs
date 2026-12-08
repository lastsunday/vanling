use super::*;
use crate::services::Service;
use crate::shared::intent::HttpIntent;
use crate::shared::model::{GATEWAY_ROW, HttpState};
use iot_core::drivers::http::Url;

fn state() -> DeviceState {
    let mut state = DeviceState::default();
    state.http = HttpState::seeded();
    state.http.adopt_gateway([192, 168, 1, 1]);
    state
}

#[test]
fn a_get_intent_asks_the_worker_and_marks_the_row_in_flight() {
    let mut state = state();
    let url = state.http.candidates[1];
    let mut service = HttpService;
    let (command, effects) = service.apply(&BusinessIntent::Http(HttpIntent::Get(url)), &mut state);
    assert_eq!(command, Some(Command::Http(HttpCommand::Get { url })));
    assert_eq!(effects, Effects::NONE);
    assert!(state.http.pending);
    assert_eq!(state.http.inflight, Some(1));
}

#[test]
fn a_second_get_while_one_is_in_flight_is_ignored() {
    let mut state = state();
    let url = state.http.candidates[GATEWAY_ROW];
    let mut service = HttpService;
    let _ = service.apply(&BusinessIntent::Http(HttpIntent::Get(url)), &mut state);
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::Get(url)), &mut state);
    assert_eq!(command, None);
}

#[test]
fn add_keeps_the_candidate_without_a_command() {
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
fn remove_drops_a_candidate_without_a_command() {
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
fn check_all_asks_for_the_gateway_and_stop_cancels_the_request() {
    let mut state = state();
    let first = state.http.candidates[GATEWAY_ROW];
    let mut service = HttpService;
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::CheckAll), &mut state);
    assert_eq!(
        command,
        Some(Command::Http(HttpCommand::Get { url: first }))
    );
    assert!(state.http.batch.is_some());

    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::Stop), &mut state);
    assert_eq!(command, Some(Command::Http(HttpCommand::Cancel)));
    assert_eq!(state.http.batch, None);
    assert!(state.http.pending, "the request in flight still lands");
}

#[test]
fn a_single_get_becomes_the_request_stop_cancels() {
    let mut state = state();
    let url = state.http.candidates[1];
    let mut service = HttpService;
    let _ = service.apply(&BusinessIntent::Http(HttpIntent::Get(url)), &mut state);
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::Stop), &mut state);
    assert_eq!(command, Some(Command::Http(HttpCommand::Cancel)));
    assert!(state.http.pending);
}

#[test]
fn a_stop_with_nothing_in_flight_sends_nothing() {
    let mut state = state();
    let mut service = HttpService;
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::Stop), &mut state);
    assert_eq!(command, None);
}

#[test]
fn a_run_without_a_gateway_sends_nothing() {
    let mut state = DeviceState::default();
    state.http = HttpState::seeded();
    let mut service = HttpService;
    let (command, _) = service.apply(&BusinessIntent::Http(HttpIntent::CheckAll), &mut state);
    assert_eq!(command, None);
    assert!(!state.http.pending);
}
