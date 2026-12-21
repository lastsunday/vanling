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
