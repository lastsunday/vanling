//! Saved-recording state behind the Audio page and its web actions.

use crate::drivers::recording::Recording;
use crate::shared::intent::RecordingIntent;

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

    pub fn set_summaries(&mut self, summaries: &[RecordingSummary]) {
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
    pub fn apply(&mut self, intent: RecordingIntent, wired: bool) -> Option<RecordingCommand> {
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
