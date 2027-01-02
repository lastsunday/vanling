//! What an applied intent asked the runtime to do outside the model. One variant per
//! boundary; the system that owns that boundary takes its own and leaves the rest.

use core::any::TypeId;

use super::{FilePath, LocalMediaKind, RecordingCommand};
use crate::drivers::network::NetworkCommand;

/// A device-level action the system boundary takes to the board's control surface.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SystemCommand {
    Reboot,
    SetClock(crate::shared::model::CivilTime),
}

/// Filesystem work the coordinator carries out on the storage task, never in render.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileCommand {
    List { path: FilePath, cursor: u16 },
    Delete { path: FilePath },
    Mkdir { path: FilePath },
    Rename { from: FilePath, to: FilePath },
}

/// Local media work the coordinator hands to the media worker.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaCommand {
    Open {
        kind: LocalMediaKind,
        path: FilePath,
        generation: u16,
    },
    /// The reader reached the bottom of the current text page and asks for the next one.
    TextNext,
    Pause,
    Resume,
    Stop,
}

/// The outbound half of an applied intent: everything the model cannot do itself. HTTP is not
/// here: its requests follow from the rows a run still wants, so the coordinator derives them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Command {
    /// The network worker has a command waiting.
    Network(NetworkCommand),
    /// The recording store has a command waiting.
    Recording(RecordingCommand),
    /// The system boundary has a board-level action waiting.
    System(SystemCommand),
    /// The file store has work waiting for the coordinator's tick.
    Files(FileCommand),
    /// Local media playback or reading has work for the media worker.
    Media(MediaCommand),
}

impl Command {
    /// The payload's type, which is the key a system declares with
    /// [`System::takes`](crate::runtime::system::System::takes).
    pub fn type_id(&self) -> TypeId {
        match self {
            Self::Network(_) => TypeId::of::<NetworkCommand>(),
            Self::Recording(_) => TypeId::of::<RecordingCommand>(),
            Self::System(_) => TypeId::of::<SystemCommand>(),
            Self::Files(_) => TypeId::of::<FileCommand>(),
            Self::Media(_) => TypeId::of::<MediaCommand>(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_the_payload_type() {
        assert_eq!(
            Command::Network(NetworkCommand::Leave).type_id(),
            TypeId::of::<NetworkCommand>()
        );
        assert_eq!(
            Command::Recording(RecordingCommand::Start).type_id(),
            TypeId::of::<RecordingCommand>()
        );
        assert_eq!(
            Command::System(SystemCommand::Reboot).type_id(),
            TypeId::of::<SystemCommand>()
        );
        assert_eq!(
            Command::Files(FileCommand::List {
                path: FilePath::parse("").unwrap(),
                cursor: 0
            })
            .type_id(),
            TypeId::of::<FileCommand>()
        );
        assert_eq!(
            Command::Media(MediaCommand::Stop).type_id(),
            TypeId::of::<MediaCommand>()
        );
    }
}
