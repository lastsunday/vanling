//! Saved-recording state behind the Audio page and its web actions.

use crate::shared::intent::RecordingIntent;
use iot_core::drivers::recording::Recording;

/// One saved recording as the browser lists it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecordingSummary {
    pub id: u8,
    pub ms: u32,
    pub bytes: u32,
}

impl From<Recording> for RecordingSummary {
    fn from(recording: Recording) -> Self {
        Self {
            id: recording.id,
            ms: recording.ms,
            bytes: recording.bytes,
        }
    }
}

/// Every recording slot the product's flash layout can carry.
pub const MAX_RECORDINGS: usize = 8;

/// Saved-recording state behind the Audio page and its web actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordingState {
    /// Whether the microphone capture is being written to a slot.
    pub active: bool,
    /// The saved recording currently playing on the device.
    pub playing: Option<u8>,
    items: [RecordingSummary; MAX_RECORDINGS],
    len: u8,
}

impl Default for RecordingState {
    fn default() -> Self {
        Self {
            active: false,
            playing: None,
            items: [RecordingSummary::default(); MAX_RECORDINGS],
            len: 0,
        }
    }
}

impl RecordingState {
    pub fn items(&self) -> &[RecordingSummary] {
        &self.items[..usize::from(self.len)]
    }

    pub fn contains(&self, id: u8) -> bool {
        self.items().iter().any(|item| item.id == id)
    }

    pub(crate) fn set_summaries(&mut self, summaries: &[RecordingSummary]) {
        let count = summaries.len().min(MAX_RECORDINGS);
        self.items[..count].copy_from_slice(&summaries[..count]);
        self.items[count..].fill(RecordingSummary::default());
        self.len = count as u8;
    }

    fn remove(&mut self, id: u8) -> bool {
        let count = usize::from(self.len);
        let Some(index) = self.items[..count].iter().position(|item| item.id == id) else {
            return false;
        };
        self.items.copy_within(index + 1..count, index);
        self.items[count - 1] = RecordingSummary::default();
        self.len -= 1;
        true
    }

    /// Applies one browser action, refused when the board has no recording partition. The
    /// native runtime carries the command out and reports the store back.
    pub(crate) fn apply(
        &mut self,
        intent: RecordingIntent,
        wired: bool,
    ) -> Option<RecordingCommand> {
        if !wired {
            return None;
        }
        match intent {
            RecordingIntent::Start => {
                if self.active {
                    return None;
                }
                self.active = true;
                Some(RecordingCommand::Start)
            }
            RecordingIntent::Stop | RecordingIntent::SessionStop => {
                if !self.active {
                    return None;
                }
                self.active = false;
                Some(RecordingCommand::Stop)
            }
            RecordingIntent::Refresh => Some(RecordingCommand::Refresh),
            RecordingIntent::Play(id) => {
                if !self.contains(id) || self.playing == Some(id) {
                    return None;
                }
                self.playing = Some(id);
                Some(RecordingCommand::Play(id))
            }
            RecordingIntent::StopPlay | RecordingIntent::SessionStopPlay => {
                self.playing?;
                self.playing = None;
                Some(RecordingCommand::StopPlay)
            }
            RecordingIntent::Delete(id) => {
                if !self.remove(id) {
                    return None;
                }
                if self.playing == Some(id) {
                    self.playing = None;
                }
                Some(RecordingCommand::Delete(id))
            }
            RecordingIntent::Download(_) => None,
        }
    }
}

/// What the native runtime must do to the store to follow the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingCommand {
    Start,
    Stop,
    Refresh,
    Play(u8),
    StopPlay,
    Delete(u8),
}

#[cfg(all(test, feature = "localpage"))]
mod tests {
    use super::*;
    use crate::services::Services;
    use crate::shared::intent::BusinessIntent;
    use crate::state::test_support::*;
    use crate::state::{Backed, Boot, Command, DeviceManager};

    fn manager() -> DeviceManager {
        DeviceManager::boot(Boot {
            backed: Backed {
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
        assert_eq!(apply(&mut manager, RecordingIntent::Download(0)), None);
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
            RecordingIntent::Download(2),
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
