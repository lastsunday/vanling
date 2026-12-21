use super::*;
use crate::services::Service;
use crate::shared::intent::NavigationIntent;

#[test]
fn a_reboot_intent_asks_for_the_system_reboot_command() {
    let mut state = DeviceState::default();
    let intent = BusinessIntent::System(SystemIntent::Reboot);
    let (command, effects) = SystemService.apply(&intent, &mut state);
    assert_eq!(command, Some(Command::System(SystemCommand::Reboot)));
    assert_eq!(effects, Effects::NONE);
}

#[test]
fn another_owners_intent_leaves_the_system_service_alone() {
    let mut state = DeviceState::default();
    let intent = BusinessIntent::Navigation(NavigationIntent::NextPage);
    assert_eq!(
        SystemService.apply(&intent, &mut state),
        (None, Effects::NONE)
    );
}

#[cfg(feature = "localpage")]
mod page {
    use super::super::localpage::{Action, SystemPage};
    use crate::services::{LocalPage, testkit};
    use crate::shared::intent::{BusinessIntent, GestureIntent, SystemIntent};
    use crate::shared::model::DeviceState;
    use crate::shared::route::PageId;
    use crate::shared::snapshot::PageSnapshot;
    use crate::shared::ui::foundation::tag::Tag;
    use crate::shared::ui::widgets::dialog;

    fn tap(page: &mut SystemPage, tag: u16) -> Option<BusinessIntent> {
        let rect = testkit::layout(page, PageId::System)
            .rect(tag)
            .unwrap_or_default();
        page.handle_event(
            GestureIntent::Tap {
                id: 0,
                tag,
                value: 0,
                rect,
            },
            &DeviceState::default(),
        )
    }

    fn published(page: &SystemPage) -> PageSnapshot {
        let mut pages = PageSnapshot::default();
        page.publish(&mut pages);
        pages
    }

    #[test]
    fn the_reboot_button_opens_confirmation_without_asking_yet() {
        let mut page = SystemPage::default();
        assert!(!published(&page).system_page.confirm);
        assert_eq!(tap(&mut page, Action::Reboot.tag()), None);
        assert!(published(&page).system_page.confirm);
        assert!(
            testkit::layout(&page, PageId::System)
                .rect(Action::DialogCard.tag())
                .is_some()
        );
    }

    #[test]
    fn cancel_closes_the_confirmation_without_rebooting() {
        let mut page = SystemPage::default();
        tap(&mut page, Action::Reboot.tag());
        assert_eq!(tap(&mut page, dialog::CANCEL), None);
        assert!(!published(&page).system_page.confirm);
    }

    #[test]
    fn confirming_asks_for_reboot_and_closes_the_confirmation() {
        let mut page = SystemPage::default();
        tap(&mut page, Action::Reboot.tag());
        assert_eq!(
            tap(&mut page, dialog::OK),
            Some(BusinessIntent::System(SystemIntent::Reboot))
        );
        assert!(!published(&page).system_page.confirm);
    }

    #[test]
    fn leaving_the_page_drops_an_open_confirmation() {
        let mut page = SystemPage::default();
        tap(&mut page, Action::Reboot.tag());
        page.on_leave();
        assert!(!published(&page).system_page.confirm);
    }

    #[test]
    fn the_page_declaration_fits_every_language() {
        testkit::assert_single_declaration::<SystemPage>(PageId::System);
    }

    #[test]
    fn a_routed_tap_on_the_drawn_button_opens_the_confirmation() {
        use crate::services::{Services, layout_of};
        use crate::shared::intent::InputIntent;
        use iot_core::drivers::input::{GestureEvent, InputEvent};

        let layout = layout_of(&SystemPage::default(), PageId::System);
        let rect = layout.rect(Action::Reboot.tag()).expect("reboot button");
        let x = u16::try_from(rect.x + rect.w / 2).unwrap();
        let y = u16::try_from(rect.y + rect.h / 2).unwrap();
        let mut state = DeviceState::default();
        state.nav.go(PageId::System, Default::default());
        let mut services = Services::default();
        assert_eq!(
            services.on_input(
                &InputIntent {
                    source: 0,
                    event: InputEvent::Gesture(GestureEvent::Tap {
                        id: 0,
                        x,
                        y,
                        held_ms: 0,
                        at_ms: 0,
                    }),
                },
                &state,
                &layout,
            ),
            None
        );
        assert!(services.snapshot(PageId::System).system_page.confirm);
    }
}
