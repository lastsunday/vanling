use super::*;
use crate::services::Service;
use crate::shared::intent::{HttpIntent, WebIntent};
use crate::shared::model::DeviceState;
use iot_core::web::key::DeviceKey;

#[test]
fn the_switch_writes_the_flag_the_worker_reads() {
    let mut state = DeviceState::default();
    let mut service = ServerService;
    let (command, effects) = service.apply(
        &BusinessIntent::Web(WebIntent::SetServing(false)),
        &mut state,
    );
    assert_eq!(command, None);
    assert_eq!(effects, Effects::NONE);
    assert!(!state.server.serving);

    let _ = service.apply(
        &BusinessIntent::Web(WebIntent::SetServing(true)),
        &mut state,
    );
    assert!(state.server.serving);
}

#[test]
fn stats_carry_absolute_values_so_a_lost_message_costs_one_frame() {
    let mut state = DeviceState::default();
    let mut service = ServerService;
    let _ = service.apply(
        &BusinessIntent::Web(WebIntent::Stats {
            served: 12,
            heap_free: 64_000,
            rx_bytes: 4_096,
            tx_bytes: 8_192,
            ws_sessions: 2,
            ws_rx_bytes: 1_200,
            ws_tx_bytes: 2_400,
            ws_rx_messages: 5,
            ws_tx_messages: 6,
        }),
        &mut state,
    );
    assert_eq!(state.server.served, 12);
    assert_eq!(state.server.heap_free, 64_000);
    assert_eq!(state.server.rx_bytes, 4_096);
    assert_eq!(state.server.tx_bytes, 8_192);
    assert_eq!(state.server.ws_sessions, 2);
    assert_eq!(state.server.ws_rx_bytes, 1_200);
    assert_eq!(state.server.ws_tx_bytes, 2_400);
    assert_eq!(state.server.ws_rx_messages, 5);
    assert_eq!(state.server.ws_tx_messages, 6);

    let _ = service.apply(
        &BusinessIntent::Web(WebIntent::Stats {
            served: 3,
            heap_free: 60_000,
            rx_bytes: 5_000,
            tx_bytes: 9_000,
            ws_sessions: 1,
            ws_rx_bytes: 1_500,
            ws_tx_bytes: 2_500,
            ws_rx_messages: 7,
            ws_tx_messages: 8,
        }),
        &mut state,
    );
    assert_eq!(state.server.served, 3, "the latest absolute total wins");
    assert_eq!(state.server.heap_free, 60_000);
    assert_eq!(state.server.rx_bytes, 5_000);
    assert_eq!(state.server.tx_bytes, 9_000);
    assert_eq!(state.server.ws_sessions, 1);
    assert_eq!(state.server.ws_rx_bytes, 1_500);
    assert_eq!(state.server.ws_tx_bytes, 2_500);
    assert_eq!(state.server.ws_rx_messages, 7);
    assert_eq!(state.server.ws_tx_messages, 8);
}

#[test]
fn a_replaced_key_reaches_the_panel_line() {
    let mut state = DeviceState::default();
    let mut service = ServerService;
    let key = DeviceKey::literal(b"WXYZ2345");
    let _ = service.apply(&BusinessIntent::Web(WebIntent::Key(key)), &mut state);
    assert_eq!(state.server.key, Some(key));
}

#[test]
fn another_page_intent_leaves_the_server_alone() {
    let mut state = DeviceState::default();
    let before = state.server;
    let mut service = ServerService;
    let _ = service.apply(&BusinessIntent::Http(HttpIntent::Stop), &mut state);
    assert_eq!(state.server, before);
}
