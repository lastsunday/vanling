use super::*;
use crate::services::Service;
use crate::state::{Boot, DeviceManager};
use iot_core::drivers::input::{ClickPattern, clicks};

fn triple() -> BusinessIntent {
    BusinessIntent::Settings(SettingsIntent::SetClicks {
        pattern: ClickPattern::Triple,
        window_ms: 180,
    })
}

#[test]
fn a_settings_intent_names_the_button_policy() {
    let mut state = DeviceState::default();
    let (_, effects) = SettingsService.apply(&triple(), &mut state);
    assert_eq!(effects.clicks, Some((ClickPattern::Triple, 180)));
}

#[test]
fn the_manager_installs_the_button_policy() {
    let before = (clicks().pattern(), clicks().window_ms() as u16);
    let mut manager = DeviceManager::boot(Boot::default());
    manager.apply_business(triple());
    assert_eq!(clicks().pattern(), ClickPattern::Triple);
    assert_eq!(clicks().window_ms(), 180);
    clicks().set(before.0, before.1);
}
