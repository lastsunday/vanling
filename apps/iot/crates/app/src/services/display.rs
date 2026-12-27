//! The device display policy: RAM-only so `RemoteOnly` never survives a reboot.

use crate::shared::intent::{BusinessIntent, DisplayIntent};
use crate::shared::model::{Command, DeviceState, DisplayPolicy, Effects};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DisplayService;

impl Service for DisplayService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Display(DisplayIntent::SetPolicy(policy)) => {
                state.display.policy = *policy;
            }
            BusinessIntent::Display(DisplayIntent::RemoteIdle | DisplayIntent::Wake)
                if state.display.policy == DisplayPolicy::RemoteOnly =>
            {
                state.display.policy = DisplayPolicy::Sync;
            }
            _ => {}
        }
        (None, Effects::NONE)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Service;
    use super::*;

    fn apply(service: &mut DisplayService, state: &mut DeviceState, intent: DisplayIntent) {
        service.apply(&BusinessIntent::Display(intent), state);
    }

    #[test]
    fn remote_idle_and_physical_wake_restore_only_remote_only() {
        let mut service = DisplayService;
        let mut state = DeviceState::default();
        apply(
            &mut service,
            &mut state,
            DisplayIntent::SetPolicy(DisplayPolicy::RemoteOnly),
        );
        assert_eq!(state.display.policy, DisplayPolicy::RemoteOnly);

        apply(&mut service, &mut state, DisplayIntent::Wake);
        assert_eq!(state.display.policy, DisplayPolicy::Sync);

        apply(&mut service, &mut state, DisplayIntent::Wake);
        assert_eq!(
            state.display.policy,
            DisplayPolicy::Sync,
            "a wake on an already synced display changes nothing"
        );

        apply(
            &mut service,
            &mut state,
            DisplayIntent::SetPolicy(DisplayPolicy::RemoteOnly),
        );
        apply(&mut service, &mut state, DisplayIntent::RemoteIdle);
        assert_eq!(state.display.policy, DisplayPolicy::Sync);

        apply(&mut service, &mut state, DisplayIntent::RemoteIdle);
        assert_eq!(state.display.policy, DisplayPolicy::Sync);
    }

    #[test]
    fn policy_is_configuration_while_restore_and_wake_are_not_actions() {
        assert!(BusinessIntent::Display(DisplayIntent::SetPolicy(DisplayPolicy::Sync)).is_action());
        for intent in [DisplayIntent::RemoteIdle, DisplayIntent::Wake] {
            let intent = BusinessIntent::Display(intent);
            assert!(!intent.is_action());
            assert_eq!(intent.remote_mark(), None);
        }
    }
}
