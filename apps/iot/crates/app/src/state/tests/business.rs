use crate::shared::intent::LightAction;
use crate::shared::intent::{CLIP_BYTES, ClipboardIntent};

use super::*;

#[test]
fn a_light_intent_moves_the_surface_it_names() {
    let mut manager = DeviceManager::new();
    manager.apply_to(0, LightState::Off);
    let lit = manager.apply_business(BusinessIntent::Light {
        instance: 0,
        action: LightAction::Cycle,
    });
    assert!(lit.is_none(), "the cycle reports no command");
    assert!(
        matches!(manager.light_state(), LightState::Breath(_)),
        "off cycles into breathing"
    );
    manager.apply_business(BusinessIntent::Light {
        instance: 0,
        action: LightAction::Step,
    });
    assert_ne!(
        manager.light_state(),
        LightState::default(),
        "a step walks the mode it lands in"
    );
    manager.apply_business(BusinessIntent::Light {
        instance: 7,
        action: LightAction::Cycle,
    });
    assert!(
        matches!(manager.light_state_at(1), LightState::Solid { .. }),
        "an out-of-range instance clamps to the last surface"
    );
}

#[test]
fn a_light_write_replaces_state_and_snapshot() {
    let mut manager = DeviceManager::new();
    manager.apply_to(0, LightState::Off);
    assert_eq!(manager.light_state(), LightState::Off);
    let solid = LightState::solid_rgb(Rgb(3, 4, 5), LightState::SOLID_DEFAULT_BRIGHTNESS);
    manager.apply_to(0, solid);
    assert_eq!(manager.light_state(), solid);
    assert_eq!(
        manager.state().lights[0],
        solid,
        "the snapshot mirrors the applied target"
    );
    manager.apply_to(7, LightState::Off);
    assert_eq!(manager.light_state_at(1), LightState::Off);
    manager.apply_business(BusinessIntent::Light {
        instance: 1,
        action: LightAction::Step,
    });
    assert_eq!(
        manager.light_state(),
        solid,
        "a verb for the other surface leaves this one alone"
    );
}

#[test]
fn a_link_report_lands_whole_and_an_unwired_board_reads_off() {
    let mut manager = DeviceManager::new();
    assert_eq!(manager.state().network.link.phase, LinkPhase::Off);

    let status = LinkStatus {
        phase: LinkPhase::Connected,
        ap: Some(AccessPoint {
            ssid: Ssid::from_octets(b"neighbour"),
            bssid: [0xaa; 6],
            channel: 11,
            rssi: -45,
            secured: true,
        }),
        address: Some(Ipv4::from_octets([192, 168, 1, 136])),
        ..LinkStatus::default()
    };
    manager.apply_business(BusinessIntent::Link(LinkIntent::Status(status)));
    assert_eq!(manager.state().network.link, status);
}

#[test]
fn actions_count_user_and_web_requests_but_not_reports_or_cleanup() {
    let mut manager = DeviceManager::new();
    assert_eq!(manager.state().actions, 0);

    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver));
    manager.apply_business(BusinessIntent::Link(LinkIntent::Mac([0; 6])));
    manager.apply_business(BusinessIntent::Network(NetworkIntent::NoCopy(
        Ssid::from_octets(b"neighbour"),
    )));
    manager.apply_business(BusinessIntent::Web(WebIntent::Stats {
        served: 4,
        heap_free: 1_024,
        rx_bytes: 0,
        tx_bytes: 0,
        ws_sessions: 0,
        ws_rx_bytes: 0,
        ws_tx_bytes: 0,
        ws_rx_messages: 0,
        ws_tx_messages: 0,
        web: iot_core::web::WebConfig::DEFAULT,
    }));
    for report in [
        PlaybackAction::Started,
        PlaybackAction::Finished,
        PlaybackAction::Ready,
        PlaybackAction::Refused("test"),
    ] {
        manager.apply_business(BusinessIntent::Playback(report));
    }
    manager.apply_business(BusinessIntent::Recording(RecordingIntent::SessionStop));
    manager.apply_business(BusinessIntent::Recording(RecordingIntent::SessionStopPlay));
    manager.apply_business(BusinessIntent::Lighting(LightingIntent::Press {
        id: 0,
        control: crate::shared::intent::LightingControl::Period,
    }));
    manager.apply_business(BusinessIntent::Lighting(LightingIntent::LetGo));
    assert_eq!(
        manager.state().actions,
        0,
        "boot, reports, cleanup and local grip gestures are not user actions"
    );

    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::NextPage));
    manager.apply_business(BusinessIntent::Network(NetworkIntent::ScanNow));
    manager.apply_business(BusinessIntent::Http(HttpIntent::CheckAll));
    manager.apply_business(BusinessIntent::Web(WebIntent::SetServing(true)));
    manager.apply_business(BusinessIntent::Web(WebIntent::Pause));
    manager.apply_business(BusinessIntent::Audio(AudioIntent::Start));
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Play(
        iot_core::drivers::playback::Sound::Notice,
    )));
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::SetMuted(true)));
    manager.apply_business(BusinessIntent::Recording(RecordingIntent::Start));
    manager.apply_business(BusinessIntent::Menu(MenuIntent::Choose { page: 0 }));
    manager.apply_business(BusinessIntent::Settings(SettingsIntent::SetLang {
        lang: crate::shared::i18n::Lang::En,
    }));
    manager.apply_business(BusinessIntent::Clipboard(ClipboardIntent::Copy {
        bytes: [0; CLIP_BYTES],
        len: 0,
    }));
    manager.apply_business(BusinessIntent::Light {
        instance: 0,
        action: LightAction::Cycle,
    });
    assert_eq!(manager.state().actions, 13);
}

#[test]
fn projection_epoch_advances_on_actions_but_not_worker_reports() {
    let mut manager = DeviceManager::new();
    let initial = manager.topology().state_epoch();
    manager.apply_business(BusinessIntent::Link(LinkIntent::Mac([0; 6])));
    manager.apply_business(BusinessIntent::Web(WebIntent::Stats {
        served: 4,
        heap_free: 1_024,
        rx_bytes: 0,
        tx_bytes: 0,
        ws_sessions: 0,
        ws_rx_bytes: 0,
        ws_tx_bytes: 0,
        ws_rx_messages: 0,
        ws_tx_messages: 0,
        web: iot_core::web::WebConfig::DEFAULT,
    }));
    assert_eq!(
        manager.topology().state_epoch(),
        initial,
        "reports that paint no remote frame keep the epoch stable"
    );
    manager.apply_business(BusinessIntent::Settings(SettingsIntent::SetLang {
        lang: crate::shared::i18n::Lang::En,
    }));
    assert_eq!(manager.topology().state_epoch(), initial.wrapping_add(1));
}

#[test]
fn a_copied_value_reaches_the_device_clipboard_and_never_a_log() {
    let mut manager = DeviceManager::new();
    let mut bytes = [0u8; CLIP_BYTES];
    bytes[..2].copy_from_slice(b"hi");
    let answer = manager.apply_business(BusinessIntent::Clipboard(ClipboardIntent::Copy {
        bytes,
        len: 2,
    }));
    assert!(answer.is_none(), "a copy asks the workers for nothing");
    assert_eq!(manager.state().clipboard.as_bytes(), b"hi");
    let shown = alloc::format!("{:?}", manager.state().clipboard);
    assert!(!shown.contains("hi"), "{shown}");
}
