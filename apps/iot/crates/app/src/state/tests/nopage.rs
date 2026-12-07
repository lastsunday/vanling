//! The page-less product: the boot still runs the splash and its link command, the button
//! belongs to the lamp, and no snapshot carries a page record.

#[path = "support.rs"]
pub(crate) mod support;

use self::support::*;
use crate::shared::intent::{BusinessIntent, Intent, LinkIntent, NavigationIntent};
use crate::shared::model::Command;
use iot_core::drivers::input::ButtonEvent;
use iot_core::drivers::network::LinkStatus;

#[test]
fn the_boot_transient_still_lands_on_the_headless_page() {
    let mut manager = DeviceManager::boot(crate::state::Boot {
        surface_roles: [crate::shared::model::SurfaceRole::Absent;
            crate::shared::model::MAX_LIGHTS],
        ..crate::state::Boot::default()
    });
    assert_eq!(manager.state().page(), PageId::Splash);
    let command = manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver));
    assert_eq!(manager.state().page(), PageId::Headless);
    assert!(matches!(
        command,
        Some(Command::Network(
            crate::shared::model::NetworkCommand::SplashOver { setup: false }
        ))
    ));
}

#[test]
fn the_button_keeps_the_lamp_and_never_turns_a_page() {
    let mut manager = landed(DeviceManager::new());
    let before = manager.state().page();
    manager.apply_intent(
        Intent::Input(op(InputEvent::Button(ButtonEvent::Click))),
        &iot_core::ui::Layout::EMPTY,
    );
    assert_eq!(manager.state().page(), before, "there is no page to turn");
    assert_ne!(
        manager.light_state(),
        LightState::Off,
        "the click reached the lamp"
    );
}

#[test]
fn a_long_press_on_the_splash_asks_for_setup() {
    let state = state_on(PageId::Splash, BREATH);
    assert_eq!(
        translate(
            &op(InputEvent::Button(ButtonEvent::LongPress)),
            &state,
            &mut Services::default()
        ),
        Some(BusinessIntent::Navigation(NavigationIntent::RequestSetup))
    );
}

#[test]
fn a_link_report_still_lands_and_the_snapshot_has_no_page_record() {
    let mut manager = DeviceManager::new();
    let status = LinkStatus {
        saved: true,
        ..LinkStatus::default()
    };
    let _ = manager.apply_business(BusinessIntent::Link(LinkIntent::Status(status)));
    assert!(manager.state().network.link.saved);
    assert_eq!(
        manager.services().snapshot(manager.state().page()),
        crate::shared::snapshot::PageSnapshot
    );
}

#[test]
fn settings_still_own_the_device_record() {
    let mut manager = DeviceManager::new();
    let lang = manager.state().lang;
    let other = if lang == crate::shared::i18n::Lang::ZhHans {
        crate::shared::i18n::Lang::En
    } else {
        crate::shared::i18n::Lang::ZhHans
    };
    let command = manager.apply_business(BusinessIntent::Settings(
        crate::shared::intent::SettingsIntent::SetLang { lang: other },
    ));
    assert_eq!(command, None);
    assert_eq!(manager.state().lang, other);
}
