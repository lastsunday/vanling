#[cfg(all(test, feature = "localpage"))]
mod recording_tests {
    use crate::services::Services;
    use crate::shared::intent::BusinessIntent;
    use crate::shared::intent::RecordingIntent;
    use crate::state::test_support::*;
    use crate::state::*;
    use crate::state::{Backed, Boot, Command, DeviceManager};

    fn manager() -> DeviceManager {
        DeviceManager::boot(Boot {
            backed: Backed {
                files: false,
                recording: true,
                ..Backed::NONE
            },
            ..Default::default()
        })
    }

    fn apply(manager: &mut DeviceManager, intent: RecordingIntent) -> Option<Command> {
        manager.apply_business(BusinessIntent::Recording(intent))
    }

    fn summaries() -> [RecordingSummary; 2] {
        [
            RecordingSummary {
                id: 2,
                ms: 1_240,
                bytes: 4_096,
            },
            RecordingSummary {
                id: 0,
                ms: 320,
                bytes: 1_024,
            },
        ]
    }

    #[test]
    fn refresh_asks_the_store_for_its_list_without_changing_capture() {
        let mut manager = manager();
        assert_eq!(
            apply(&mut manager, RecordingIntent::Refresh),
            Some(Command::Recording(RecordingCommand::Refresh))
        );
        assert!(!manager.state().recording.active);
    }

    #[test]
    fn recordings_start_stop_play_and_delete_emit_one_command_each() {
        let mut manager = manager();
        assert_eq!(
            apply(&mut manager, RecordingIntent::Start),
            Some(Command::Recording(RecordingCommand::Start))
        );
        assert!(manager.state().recording.active);
        assert_eq!(apply(&mut manager, RecordingIntent::Start), None);

        assert_eq!(
            apply(&mut manager, RecordingIntent::Stop),
            Some(Command::Recording(RecordingCommand::Stop))
        );
        assert!(!manager.state().recording.active);

        let list = summaries();
        manager.apply_recordings(&list);
        assert_eq!(manager.state().recording.items(), list);

        assert_eq!(
            apply(&mut manager, RecordingIntent::Play(2)),
            Some(Command::Recording(RecordingCommand::Play(2)))
        );
        assert_eq!(manager.state().recording.playing, Some(2));
        assert_eq!(apply(&mut manager, RecordingIntent::Play(2)), None);
        assert_eq!(apply(&mut manager, RecordingIntent::Play(9)), None);

        assert_eq!(
            apply(&mut manager, RecordingIntent::StopPlay),
            Some(Command::Recording(RecordingCommand::StopPlay))
        );
        assert_eq!(manager.state().recording.playing, None);
        assert_eq!(apply(&mut manager, RecordingIntent::StopPlay), None);

        assert_eq!(
            apply(&mut manager, RecordingIntent::Delete(2)),
            Some(Command::Recording(RecordingCommand::Delete(2)))
        );
        assert_eq!(manager.state().recording.items(), &list[1..]);
        assert_eq!(apply(&mut manager, RecordingIntent::Delete(2)), None);
    }

    #[test]
    fn deleting_what_plays_clears_the_play_latch() {
        let mut manager = manager();
        let list = summaries();
        manager.apply_recordings(&list);
        apply(&mut manager, RecordingIntent::Play(0));
        assert_eq!(
            apply(&mut manager, RecordingIntent::Delete(0)),
            Some(Command::Recording(RecordingCommand::Delete(0)))
        );
        assert_eq!(manager.state().recording.playing, None);
        assert!(!manager.state().recording.contains(0));
    }

    #[test]
    fn a_disconnect_release_is_idempotent_and_clears_both_latches() {
        let mut manager = manager();
        let list = summaries();
        manager.apply_recordings(&list);
        assert_eq!(apply(&mut manager, RecordingIntent::SessionStop), None);
        assert_eq!(apply(&mut manager, RecordingIntent::SessionStopPlay), None);

        apply(&mut manager, RecordingIntent::Start);
        apply(&mut manager, RecordingIntent::Play(2));
        assert_eq!(
            apply(&mut manager, RecordingIntent::SessionStop),
            Some(Command::Recording(RecordingCommand::Stop))
        );
        assert_eq!(
            apply(&mut manager, RecordingIntent::SessionStopPlay),
            Some(Command::Recording(RecordingCommand::StopPlay))
        );
        assert_eq!(apply(&mut manager, RecordingIntent::SessionStop), None);
        assert_eq!(apply(&mut manager, RecordingIntent::SessionStopPlay), None);
        assert!(!manager.state().recording.active);
        assert_eq!(manager.state().recording.playing, None);
    }

    #[test]
    fn a_board_without_a_recording_part_refuses_every_action() {
        let mut manager = DeviceManager::new();
        let list = summaries();
        manager.apply_recordings(&list);
        for intent in [
            RecordingIntent::Start,
            RecordingIntent::Stop,
            RecordingIntent::Play(2),
            RecordingIntent::StopPlay,
            RecordingIntent::Delete(2),
        ] {
            assert_eq!(apply(&mut manager, intent), None, "{intent:?}");
        }
        assert_eq!(manager.state().recording.items(), list);
    }

    #[test]
    fn the_service_owns_recording_intents() {
        let mut state = state_on(PageId::Input, BREATH);
        let mut services = Services::default();
        let (command, effects) = services.apply(
            &BusinessIntent::Recording(RecordingIntent::Start),
            &mut state,
        );
        assert_eq!(command, Some(Command::Recording(RecordingCommand::Start)));
        assert_eq!(effects, Effects::NONE);
    }
}
