use super::*;
use crate::services::testkit;
use crate::services::{LocalPage, Services};
use crate::shared::intent::{InputIntent, WebIntent};
use crate::shared::model::{DeviceState, ServerState};
use crate::shared::route::PageId;
use crate::shared::snapshot::PageSnapshot;
use crate::shared::ui::interaction::target::Target;
use crate::state::LightState;
use crate::state::test_support::state_on;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::drivers::network::Ipv4;
use iot_core::web::DeviceKey;

fn state(serving: bool) -> DeviceState {
    let mut state = DeviceState::default();
    state.server = ServerState {
        key: Some(DeviceKey::literal(b"ABCD2345")),
        serving,
        served: 7,
        rx_bytes: 0,
        tx_bytes: 0,
        ws_sessions: 0,
        ws_rx_bytes: 0,
        ws_tx_bytes: 0,
        ws_rx_messages: 0,
        ws_tx_messages: 0,
        heap_free: 51_200,
        heap_min: 0,
    };
    state
}

fn press(page: &mut ServerPage, action: Action, state: &DeviceState) -> Option<BusinessIntent> {
    page.on_action(action.tag(), 0, state)
}

/// The path a real finger takes: the frame's hit answer, then the page.
fn touch(page: &mut ServerPage, action: Action, state: &DeviceState) -> Option<BusinessIntent> {
    let layout = testkit::layout(page, PageId::Server);
    let rect = layout.rect(action.tag()).expect("the control is drawn");
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: (rect.x + rect.w / 2) as u16,
            y: (rect.y + rect.h / 2) as u16,
            at_ms: 0,
            held_ms: 0,
        }),
    };
    page.on_target(&op, state, &Target::new(&layout))
}

/// The path the runtime takes: the page's own drawing, the frame's hit answer, `Services`.
fn touch_services(
    services: &mut Services,
    action: Action,
    state: &DeviceState,
) -> Option<BusinessIntent> {
    let layout = testkit::layout(&ServerPage::default(), PageId::Server);
    let rect = layout.rect(action.tag()).expect("the control is drawn");
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: (rect.x + rect.w / 2) as u16,
            y: (rect.y + rect.h / 2) as u16,
            at_ms: 0,
            held_ms: 0,
        }),
    };
    services.on_input(&op, state, &layout)
}

#[test]
fn the_whole_page_fits_one_declaration() {
    testkit::assert_single_declaration::<ServerPage>(PageId::Server);
}

#[test]
fn a_tap_on_the_key_reveals_it_until_the_page_is_left() {
    let state = state(true);
    let mut page = ServerPage::default();
    assert!(!page.revealed, "a fresh page keeps the key masked");

    assert_eq!(
        press(&mut page, Action::Key, &state),
        None,
        "showing is local"
    );
    assert!(page.revealed);
    let mut pages = PageSnapshot::default();
    page.publish(&mut pages);
    assert!(pages.server_page.revealed, "the painter sees the latch");

    assert_eq!(press(&mut page, Action::Key, &state), None);
    assert!(!page.revealed, "a second tap masks it again");

    page.revealed = true;
    page.on_leave();
    assert!(!page.revealed, "leaving forgets the reveal");
}

#[test]
fn the_web_button_asks_for_the_opposite_of_what_is_live() {
    let mut page = ServerPage::default();
    let running = state(true);
    assert_eq!(
        press(&mut page, Action::Serve, &running),
        Some(BusinessIntent::Web(WebIntent::SetServing(false)))
    );
    let stopped = state(false);
    assert_eq!(
        press(&mut page, Action::Serve, &stopped),
        Some(BusinessIntent::Web(WebIntent::SetServing(true)))
    );
}

#[test]
fn a_touch_through_the_frame_works_both_controls() {
    let running = state(true);
    let mut page = ServerPage::default();
    assert_eq!(
        touch(&mut page, Action::Key, &running),
        None,
        "showing is local"
    );
    assert!(page.revealed, "the frame's hit path reaches the page");
    assert_eq!(
        touch(&mut page, Action::Serve, &running),
        Some(BusinessIntent::Web(WebIntent::SetServing(false))),
        "the switch reaches the page too"
    );
}

#[test]
fn the_services_path_flips_the_switch_and_shows_the_key() {
    let mut services = Services::default();
    let mut state = state_on(PageId::Server, LightState::Off);
    let asked = touch_services(&mut services, Action::Serve, &state);
    assert_eq!(
        asked,
        Some(BusinessIntent::Web(WebIntent::SetServing(false))),
        "the frame's hit answer becomes the web intent"
    );
    if let Some(intent) = asked {
        let _ = services.apply(&intent, &mut state);
    }
    assert!(!state.server.serving, "the switch lands on the device");

    assert_eq!(
        touch_services(&mut services, Action::Key, &state),
        None,
        "showing the key stays local"
    );
    assert!(
        services.snapshot(PageId::Server).server_page.revealed,
        "and the next frame paints it plain"
    );
}

#[test]
fn a_tag_the_page_does_not_own_is_ignored() {
    let state = state(true);
    let mut page = ServerPage::default();
    assert_eq!(page.on_action(999, 0, &state), None);
}

#[test]
fn a_counter_address_or_switch_move_repaints_the_page() {
    let base = FrameSnapshot::default();

    let mut answered = base;
    answered.server.served = 1;
    assert!(server_moved(&base, &answered), "an answered request shows");

    let mut switched = base;
    switched.server.serving = false;
    assert!(server_moved(&base, &switched), "the switch shows");

    let mut addressed = base;
    addressed.link.address = Some(Ipv4::from_octets([192, 168, 4, 1]));
    assert!(server_moved(&base, &addressed), "the address shows");

    let mut elsewhere = base;
    elsewhere.audio.elapsed_ms = 1;
    assert!(
        !server_moved(&base, &elsewhere),
        "another page's clock waits"
    );

    let mut shown = base;
    shown.pages.server_page.revealed = true;
    assert!(server_moved(&base, &shown), "the revealed key shows");
}

#[test]
fn both_controls_are_reachable_targets() {
    let layout = testkit::layout(&ServerPage::default(), PageId::Server);
    let key = layout.rect(Action::Key.tag()).expect("the key is a target");
    assert!(key.w >= 24 * GLYPH as i32, "the whole key fits the box");
    assert!(
        layout.rect(Action::Serve.tag()).is_some(),
        "the switch is a target"
    );
}
