use crate::shared::intent::*;
use crate::shared::model::{Command, NetworkCommand};
use crate::state::test_support::*;
use crate::state::*;
use iot_core::drivers::network::{LinkPhase, LinkStatus, NetworkError, NetworkMode, SetupHost};
use iot_core::light::Rgb;
use iot_core::ui::Layout;

fn lamp_only() -> DeviceManager {
    DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        surface_roles: [SurfaceRole::Lamp, SurfaceRole::Absent],
        ..Default::default()
    })
}

fn report(manager: &mut DeviceManager, status: LinkStatus) {
    manager.apply_business(BusinessIntent::Link(LinkIntent::Status(status)));
}

fn setup(manager: &mut DeviceManager) {
    report(
        manager,
        LinkStatus {
            mode: NetworkMode::Setup {
                host: SetupHost::AccessPoint,
                cancellable: false,
            },
            ..LinkStatus::default()
        },
    );
}

fn connecting(manager: &mut DeviceManager, saved: bool) {
    report(
        manager,
        LinkStatus {
            phase: LinkPhase::Connecting,
            saved,
            ..LinkStatus::default()
        },
    );
}

fn connected(manager: &mut DeviceManager) {
    report(
        manager,
        LinkStatus {
            phase: LinkPhase::Connected,
            address: Some(Ipv4::from_octets([192, 168, 4, 2])),
            saved: true,
            ..LinkStatus::default()
        },
    );
}

fn failed(manager: &mut DeviceManager, kind: NetworkError, saved: bool) {
    report(
        manager,
        LinkStatus {
            phase: LinkPhase::Failed(kind),
            saved,
            ..LinkStatus::default()
        },
    );
}

fn drain(manager: &mut DeviceManager, budget_ms: u32) {
    manager.tick_notice(0);
    let mut elapsed = 0;
    while manager.notice_active() {
        manager.tick_notice(elapsed);
        elapsed += 20;
        assert!(elapsed < budget_ms, "the announcement never ended");
    }
}

const GREEN: LightState = LightState::solid_rgb(Rgb(0, 255, 0), 64);
const AMBER: LightState = LightState::solid_rgb(Rgb(255, 155, 0), 96);
const RED: LightState = LightState::solid_rgb(Rgb(255, 0, 0), 96);

#[test]
fn the_link_notice_belongs_to_a_board_with_a_radio_and_a_lamp() {
    let mut lamp = lamp_only();
    setup(&mut lamp);
    assert_eq!(lamp.state().link_notice(), Some(LightState::SETUP));

    let mut screened = DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        surface_roles: [SurfaceRole::Screen, SurfaceRole::Absent],
        ..Default::default()
    });
    setup(&mut screened);
    assert_eq!(
        screened.state().link_notice(),
        None,
        "a display has a page to say it, so nothing is routed to a lamp"
    );

    let mut both = DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        surface_roles: [SurfaceRole::Screen, SurfaceRole::Lamp],
        ..Default::default()
    });
    setup(&mut both);
    assert_eq!(
        both.state().link_notice(),
        Some(LightState::SETUP),
        "a lamp still speaks beside a display"
    );

    let mut no_radio = DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            network: false,
            ..Backed::NONE
        },
        surface_roles: [SurfaceRole::Lamp, SurfaceRole::Absent],
        ..Default::default()
    });
    setup(&mut no_radio);
    assert_eq!(no_radio.state().link_notice(), None);
}

#[test]
fn the_lamp_tells_the_mode_from_the_attempt_and_from_the_resting_state() {
    let mut manager = lamp_only();
    setup(&mut manager);
    assert_eq!(manager.state().link_notice(), Some(LightState::SETUP));

    connecting(&mut manager, false);
    assert_eq!(manager.state().link_notice(), Some(LightState::JOINING));

    connecting(&mut manager, true);
    assert_eq!(manager.state().link_notice(), None);

    report(
        &mut manager,
        LinkStatus {
            phase: LinkPhase::Off,
            saved: true,
            ..LinkStatus::default()
        },
    );
    assert_eq!(manager.state().link_notice(), None);
}

#[test]
fn a_user_lamp_action_outranks_the_link_notice_until_the_link_changes() {
    let mut manager = lamp_only();
    setup(&mut manager);
    assert_eq!(manager.state().link_notice(), Some(LightState::SETUP));
    assert_eq!(manager.state().shown_lights()[0], LightState::SETUP);

    manager.apply_business(BusinessIntent::Light {
        instance: 0,
        action: LightAction::TogglePower,
    });
    assert_eq!(manager.state().lights[0], LightState::Off);
    assert_eq!(
        manager.state().link_notice(),
        None,
        "the user's off action takes the lamp from setup"
    );
    assert_eq!(manager.state().shown_lights()[0], LightState::Off);

    setup(&mut manager);
    assert_eq!(
        manager.state().link_notice(),
        None,
        "an unchanged report keeps the user's control"
    );

    connecting(&mut manager, false);
    assert_eq!(
        manager.state().link_notice(),
        Some(LightState::JOINING),
        "the next link change returns the lamp to the link"
    );
}

#[test]
fn a_user_lamp_action_clears_one_shot_news_until_the_link_changes() {
    let mut manager = lamp_only();
    failed(&mut manager, NetworkError::NotFound, true);
    assert_eq!(manager.state().link_notice(), Some(AMBER));

    manager.apply_business(BusinessIntent::Light {
        instance: 0,
        action: LightAction::TogglePower,
    });
    assert_eq!(
        manager.state().notice,
        None,
        "the user's action stops the news"
    );
    assert_eq!(manager.state().link_notice(), None);

    failed(&mut manager, NetworkError::NotFound, true);
    assert_eq!(
        manager.state().notice,
        None,
        "the same failure is not new news"
    );

    connected(&mut manager);
    assert_eq!(
        manager.state().notice.map(|notice| notice.kind),
        Some(NoticeKind::Joined),
        "a later link change resumes the light language"
    );
    assert_eq!(manager.state().link_notice(), Some(GREEN));
}

#[test]
fn a_join_that_worked_is_green_and_then_hands_the_lamp_back() {
    let mut manager = lamp_only();
    connecting(&mut manager, true);
    connected(&mut manager);
    assert_eq!(manager.state().link_notice(), Some(GREEN));

    manager.tick_notice(0);
    assert_eq!(
        manager.state().link_notice(),
        Some(GREEN),
        "the announcement is drawn before it is stepped away"
    );
    drain(&mut manager, 2_000);
    assert!(!manager.notice_active(), "the news is over");
    assert_eq!(
        manager.state().link_notice(),
        None,
        "a saved device that is connected has nothing left to announce"
    );
}

#[test]
fn the_news_outranks_the_mode_it_arrived_in() {
    let mut manager = lamp_only();
    setup(&mut manager);
    connected(&mut manager);
    setup(&mut manager);
    assert_eq!(manager.state().link_notice(), Some(GREEN));
}

#[test]
fn a_refusal_flashes_and_ends_and_the_same_phase_does_not_restart_it() {
    let mut manager = lamp_only();
    failed(&mut manager, NetworkError::Credentials, false);
    assert_eq!(
        manager.state().link_notice(),
        Some(RED),
        "a refusal starts lit"
    );
    manager.tick_notice(0);
    let announced = manager.state().notice;
    assert_eq!(
        announced.and_then(|notice| notice.started_ms),
        Some(0),
        "the first frame records the announcement"
    );

    failed(&mut manager, NetworkError::Credentials, false);
    assert_eq!(manager.state().notice, announced);

    drain(&mut manager, 2_000);
    assert_eq!(
        manager.state().link_notice(),
        None,
        "a refusal is an event, not the lamp's resting colour"
    );
}

#[test]
fn a_boot_with_nothing_saved_flashes_amber_and_then_shows_the_page() {
    let mut manager = lamp_only();
    assert_eq!(manager.state().page(), PageId::Splash);
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver));
    assert_eq!(
        manager.state().notice.map(|notice| notice.kind),
        Some(NoticeKind::Offline)
    );
    assert_eq!(manager.state().link_notice(), Some(AMBER));

    drain(&mut manager, 2_000);
    assert_eq!(
        manager.state().link_notice(),
        None,
        "the page owns the lamp again once the news is over"
    );
    assert_eq!(
        manager.state().page(),
        PageId::Input,
        "a panel-less build with the page model still lands on its page"
    );
}

#[test]
fn a_board_with_a_display_and_a_lamp_still_announces_on_the_lamp() {
    let mut manager = DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        surface_roles: [SurfaceRole::Screen, SurfaceRole::Lamp],
        ..Default::default()
    });
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver));
    assert_eq!(
        manager.state().notice.map(|notice| notice.kind),
        Some(NoticeKind::Offline)
    );
    assert_eq!(manager.state().link_notice(), Some(AMBER));
}

#[test]
fn a_splash_hold_opens_setup_instead_of_flashing_offline() {
    let mut manager = lamp_only();
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::RequestSetup));
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver));
    assert_eq!(manager.state().notice, None);
    assert_eq!(manager.state().page(), PageId::Network);
}

#[test]
fn a_hold_through_the_splash_of_a_lamp_only_board_opens_provisioning() {
    let mut manager = lamp_only();
    assert_eq!(manager.state().page(), PageId::Splash);
    let hold = InputIntent {
        source: 0,
        event: InputEvent::Button(ButtonEvent::LongPress),
    };
    assert_eq!(
        translate(&hold, &manager.state(), &mut Services::default()),
        Some(BusinessIntent::Navigation(NavigationIntent::RequestSetup))
    );
    manager.apply_intent(Intent::Input(hold), &Layout::EMPTY);
    assert_eq!(
        manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver)),
        Some(Command::Network(NetworkCommand::SplashOver { setup: true }))
    );
    assert_eq!(manager.state().page(), PageId::Network);
}

#[test]
fn a_missing_network_is_amber_and_a_refused_credential_is_red() {
    let mut missing = lamp_only();
    failed(&mut missing, NetworkError::NotFound, true);
    assert_eq!(
        missing.state().notice.map(|notice| notice.kind),
        Some(NoticeKind::Offline)
    );
    assert_eq!(missing.state().link_notice(), Some(AMBER));

    let mut refused = lamp_only();
    failed(&mut refused, NetworkError::Credentials, false);
    assert_eq!(
        refused.state().notice.map(|notice| notice.kind),
        Some(NoticeKind::Refused)
    );
    assert_eq!(refused.state().link_notice(), Some(RED));
}

#[test]
fn a_retried_failure_is_announced_once_until_the_link_connects() {
    let mut manager = lamp_only();
    failed(&mut manager, NetworkError::NotFound, true);
    drain(&mut manager, 2_000);

    connecting(&mut manager, true);
    failed(&mut manager, NetworkError::NotFound, true);
    assert_eq!(manager.state().notice, None, "the retry is not new news");

    connected(&mut manager);
    assert_eq!(
        manager.state().notice.map(|notice| notice.kind),
        Some(NoticeKind::Joined)
    );
    drain(&mut manager, 2_000);
    failed(&mut manager, NetworkError::NotFound, true);
    assert_eq!(
        manager.state().notice.map(|notice| notice.kind),
        Some(NoticeKind::Offline)
    );
}
