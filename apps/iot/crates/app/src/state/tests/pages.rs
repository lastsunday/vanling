use super::test_support::*;
use crate::shared::model::SurfaceRole;
use iot_core::ui::Layout;

#[test]
fn a_panel_less_page_build_lands_and_navigates_real_pages() {
    let mut manager = landed(DeviceManager::boot(Boot {
        surface_roles: [SurfaceRole::Lamp, SurfaceRole::Absent],
        boot_page: PageId::Menu,
        ..Default::default()
    }));
    assert_eq!(manager.state().page(), PageId::Menu);
    assert!(!manager.state().has_panel());
    assert!(!manager.state().display.panel_present);

    manager.apply_intent(
        Intent::Input(op(InputEvent::Button(ButtonEvent::Click))),
        &Layout::EMPTY,
    );
    assert_ne!(
        manager.state().page(),
        PageId::Menu,
        "the boot button turns pages without a physical panel"
    );
    assert_ne!(manager.state().page(), PageId::Headless);
}

#[test]
fn a_headless_target_still_lands_on_input_when_pages_exist() {
    let manager = landed(DeviceManager::boot(Boot {
        surface_roles: [SurfaceRole::Lamp, SurfaceRole::Absent],
        boot_page: PageId::Headless,
        ..Default::default()
    }));
    assert_eq!(manager.state().page(), PageId::Input);
}
