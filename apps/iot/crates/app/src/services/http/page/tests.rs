use super::*;
use crate::services::testkit;
use crate::shared::intent::HttpIntent;
use crate::shared::model::{DeviceState, HttpState};
use crate::shared::route::PageId;
use crate::shared::snapshot::PageSnapshot;

fn state() -> DeviceState {
    let mut state = DeviceState::default();
    state.http = HttpState::seeded();
    state.http.adopt_gateway([192, 168, 1, 1]);
    state
}

fn press(page: &mut HttpBody, action: Action, state: &DeviceState) -> Option<BusinessIntent> {
    page.on_action(action.tag(), 0, state)
}

#[test]
fn the_whole_page_fits_one_declaration() {
    testkit::assert_single_declaration::<HttpPage>(PageId::Http);
}

#[test]
fn the_field_starts_empty_without_a_build_url() {
    assert!(HttpBody::default().field.text().as_bytes().is_empty());
}

#[test]
fn an_empty_field_sends_nothing() {
    let state = state();
    let mut page = HttpBody::default();
    assert_eq!(press(&mut page, Action::Get, &state), None);
    assert_eq!(press(&mut page, Action::Add, &state), None);
}

#[test]
fn picking_a_row_fills_the_field_and_sends_nothing() {
    let state = state();
    let mut page = HttpBody::default();
    page.open = true;
    let asked = press(&mut page, Action::Candidate1, &state);
    assert_eq!(asked, None, "a pick only fills the field");
    assert_eq!(
        page.field.text().as_bytes(),
        state.http.candidates[1].as_bytes()
    );
    assert!(!page.open, "the dropdown closes on a pick");
}

#[test]
fn the_button_sends_the_field_url() {
    let state = state();
    let mut page = HttpBody::default();
    page.field.set(b"http://typed.test/hello");
    let asked = press(&mut page, Action::Get, &state);
    let Some(BusinessIntent::Http(HttpIntent::Get(url))) = asked else {
        panic!("the button asks the worker for the field's URL, got {asked:?}");
    };
    assert_eq!(url.as_str(), "http://typed.test/hello");
    assert!(!page.invalid);
}

#[test]
fn a_url_the_client_cannot_send_is_marked_and_nothing_leaves() {
    let state = state();
    let mut page = HttpBody::default();
    page.field.set(b"https://typed.test/");
    assert_eq!(press(&mut page, Action::Get, &state), None);
    assert!(page.invalid, "the page says why nothing was sent");
}

#[test]
fn adding_asks_for_the_field_url() {
    let state = state();
    let mut page = HttpBody::default();
    page.field.set(b"http://new.test/");
    let asked = press(&mut page, Action::Add, &state);
    let Some(BusinessIntent::Http(HttpIntent::Add(url))) = asked else {
        panic!("the button asks the service to keep the draft, got {asked:?}");
    };
    assert_eq!(url.as_str(), "http://new.test/");
}

#[test]
fn check_all_asks_for_a_run_and_stop_ends_it() {
    let mut state = state();
    let mut page = HttpBody::default();
    assert!(matches!(
        press(&mut page, Action::Check, &state),
        Some(BusinessIntent::Http(HttpIntent::CheckAll))
    ));

    assert!(state.http.start_batch(), "an idle list starts");
    assert!(matches!(
        press(&mut page, Action::Check, &state),
        Some(BusinessIntent::Http(HttpIntent::Stop))
    ));
}

#[test]
fn a_running_request_turns_get_into_stop_and_disables_the_rest() {
    let mut state = state();
    let mut page = HttpBody::default();
    state.http.start_one(state.http.candidates[1]);
    assert!(matches!(
        press(&mut page, Action::Get, &state),
        Some(BusinessIntent::Http(HttpIntent::Stop))
    ));
    assert_eq!(press(&mut page, Action::Add, &state), None);
    assert_eq!(
        press(&mut page, Action::Check, &state),
        None,
        "a single request has no run to stop"
    );
    assert_eq!(press(&mut page, Action::Delete, &state), None);
}

#[test]
fn delete_drops_the_matching_candidate_but_never_the_gateway() {
    let state = state();
    let mut page = HttpBody::default();
    page.field.set(state.http.candidates[0].as_bytes());
    assert_eq!(press(&mut page, Action::Delete, &state), None);

    page.field.set(state.http.candidates[1].as_bytes());
    let Some(BusinessIntent::Http(HttpIntent::Remove(url))) =
        press(&mut page, Action::Delete, &state)
    else {
        panic!("the matching row is what DEL drops");
    };
    assert_eq!(url, state.http.candidates[1]);
}

#[test]
fn check_needs_a_gateway_row() {
    let mut state = DeviceState::default();
    state.http = HttpState::seeded();
    let mut page = HttpBody::default();
    assert_eq!(press(&mut page, Action::Check, &state), None);
}

#[test]
fn publishing_carries_the_draft_and_the_spinners_frame() {
    let mut page = HttpBody::default();
    page.field.set(b"http://typed.example/");
    page.open = true;
    page.invalid = true;
    page.spinner = 3;
    let mut pages = PageSnapshot::default();
    page.publish(&mut pages);
    let published = pages.http_page;
    assert_eq!(published.text.as_bytes(), page.field.text().as_bytes());
    assert!(published.open);
    assert!(published.invalid);
    assert_eq!(published.spinner, 3);
}
