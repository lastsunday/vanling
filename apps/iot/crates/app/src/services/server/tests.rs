use super::*;
use crate::services::Service;
use crate::shared::intent::{HttpIntent, WebIntent};
use crate::shared::model::{DeviceState, SERVER_PAUSE_SECS};
use iot_core::web::WebConfig;
use iot_core::web::key::DeviceKey;

#[test]
fn the_switch_holds_on_a_screen_board_and_only_pauses_a_headless_one() {
    let mut state = DeviceState::default();
    state.surface_roles =
        [crate::shared::model::SurfaceRole::Absent; crate::shared::model::MAX_LIGHTS];
    let mut service = ServerService;
    let (command, effects) = service.apply(
        &BusinessIntent::Web(WebIntent::SetServing(false)),
        &mut state,
    );
    assert_eq!(command, None);
    assert_eq!(effects, Effects::NONE);
    assert!(!state.server.serving);
    assert_eq!(
        state.server.resume_secs, SERVER_PAUSE_SECS,
        "a headless board cannot be held stopped remotely"
    );

    let _ = service.apply(
        &BusinessIntent::Web(WebIntent::SetServing(true)),
        &mut state,
    );
    assert!(state.server.serving);
    assert_eq!(state.server.resume_secs, 0);

    state.surface_roles[0] = crate::shared::model::SurfaceRole::Screen;
    state.display.panel_present = true;
    let _ = service.apply(
        &BusinessIntent::Web(WebIntent::SetServing(false)),
        &mut state,
    );
    assert!(!state.server.serving);
    assert_eq!(
        state.server.resume_secs, 0,
        "a screen can resume the server locally"
    );
}

#[test]
fn a_pause_counts_down_and_auto_resumes_until_serving_is_restored() {
    let mut state = DeviceState::default();
    let mut service = ServerService;
    let _ = service.apply(&BusinessIntent::Web(WebIntent::Pause), &mut state);
    assert!(!state.server.serving);
    assert_eq!(state.server.resume_secs, SERVER_PAUSE_SECS);

    let _ = service.apply(&BusinessIntent::Web(WebIntent::ResumeIn(12)), &mut state);
    assert_eq!(state.server.resume_secs, 12);

    let _ = service.apply(
        &BusinessIntent::Web(WebIntent::SetServing(true)),
        &mut state,
    );
    let _ = service.apply(&BusinessIntent::Web(WebIntent::AutoResume), &mut state);
    assert!(state.server.serving);
    assert_eq!(state.server.resume_secs, 0);

    let _ = service.apply(&BusinessIntent::Web(WebIntent::Pause), &mut state);
    let _ = service.apply(&BusinessIntent::Web(WebIntent::ResumeIn(0)), &mut state);
    let _ = service.apply(&BusinessIntent::Web(WebIntent::AutoResume), &mut state);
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
            web: WebConfig::DEFAULT,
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
    assert_eq!(state.server.web, WebConfig::DEFAULT);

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
            web: WebConfig::DEFAULT,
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
fn the_web_switch_asks_the_worker_to_persist_and_remount() {
    let mut state = DeviceState::default();
    state.server.web = WebConfig::DEFAULT;
    let mut service = ServerService;
    let web = WebConfig {
        http: true,
        https: false,
        redirect: false,
    };
    let (command, effects) =
        service.apply(&BusinessIntent::Web(WebIntent::SetWeb(web)), &mut state);
    assert_eq!(command, Some(Command::Network(NetworkCommand::SetWeb(web))));
    assert_eq!(effects, Effects::NONE);
    assert_eq!(
        state.server.web, web,
        "the service writes the requested config before the worker confirms it"
    );
}

#[test]
fn a_replaced_key_reaches_the_panel_line() {
    let mut state = DeviceState::default();
    let mut service = ServerService;
    let key = DeviceKey::literal(b"WXYZ2345");
    let (command, _) = service.apply(&BusinessIntent::Web(WebIntent::SetKey(key)), &mut state);
    assert_eq!(command, Some(Command::Network(NetworkCommand::SetKey(key))));
    assert_eq!(state.server.key, Some(key));
    let other = DeviceKey::literal(b"ABCD2345");
    let (command, _) = service.apply(&BusinessIntent::Web(WebIntent::Key(other)), &mut state);
    assert_eq!(command, None, "the worker report only confirms state");
    assert_eq!(state.server.key, Some(other));
}

#[test]
fn another_page_intent_leaves_the_server_alone() {
    let mut state = DeviceState::default();
    let before = state.server;
    let mut service = ServerService;
    let _ = service.apply(&BusinessIntent::Http(HttpIntent::Stop), &mut state);
    assert_eq!(state.server, before);
}
