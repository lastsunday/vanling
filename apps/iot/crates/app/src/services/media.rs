//! The local media service: user open/stop commands become worker commands, and worker
//! reports become the device's one local-media state record.

use crate::shared::intent::{BusinessIntent, MediaIntent};
use crate::shared::model::{
    Command, DeviceState, Effects, FilePath, LocalMediaError, LocalMediaKind, MediaCommand,
};
use crate::shared::route::PageId;

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaService;

impl MediaService {
    pub(crate) fn open(
        state: &mut DeviceState,
        kind: LocalMediaKind,
        path: FilePath,
    ) -> Option<Command> {
        // A second tap on the music or video already playing stops it instead of restarting.
        if matches!(kind, LocalMediaKind::Music | LocalMediaKind::Video)
            && state.local_media.is_active(kind, &path)
        {
            state.local_media.stop();
            return Some(Command::Media(MediaCommand::Stop));
        }
        let generation = state.local_media.open(kind, path);
        if !state.backed.files {
            state
                .local_media
                .fail(kind, path, generation, LocalMediaError::Unavailable);
            return None;
        }
        if kind == LocalMediaKind::Video && !state.has_panel() {
            state
                .local_media
                .fail(kind, path, generation, LocalMediaError::Unsupported);
            return None;
        }
        // Recording owns the card for a long read/write; recording playback and local media
        // would otherwise fight for the same output path.
        if state.recording.active || state.recording.playing.is_some() {
            state
                .local_media
                .fail(kind, path, generation, LocalMediaError::Busy);
            return None;
        }
        match kind {
            LocalMediaKind::Text => {
                let page = PageId::Text;
                if state.page() != page {
                    state.nav.push(page, state.backed, state.surface_roles);
                }
            }
            LocalMediaKind::Video => {
                let page = PageId::Video;
                if state.page() != page {
                    state.nav.push(page, state.backed, state.surface_roles);
                }
            }
            LocalMediaKind::Music | LocalMediaKind::None => {}
        }
        Some(Command::Media(MediaCommand::Open {
            kind,
            path,
            generation,
        }))
    }
}

impl Service for MediaService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Media(intent) = intent else {
            return (None, Effects::NONE);
        };
        match *intent {
            MediaIntent::OpenText(path) => {
                (Self::open(state, LocalMediaKind::Text, path), Effects::NONE)
            }
            MediaIntent::PlayMusic(path) => (
                Self::open(state, LocalMediaKind::Music, path),
                Effects::NONE,
            ),
            MediaIntent::PlayVideo(path) => (
                Self::open(state, LocalMediaKind::Video, path),
                Effects::NONE,
            ),
            MediaIntent::Pause => {
                if state.local_media.kind == LocalMediaKind::Video && state.local_media.pause() {
                    (Some(Command::Media(MediaCommand::Pause)), Effects::NONE)
                } else {
                    (None, Effects::NONE)
                }
            }
            MediaIntent::Resume => {
                if state.local_media.kind == LocalMediaKind::Video && state.local_media.resume() {
                    (Some(Command::Media(MediaCommand::Resume)), Effects::NONE)
                } else {
                    (None, Effects::NONE)
                }
            }
            MediaIntent::Stop => {
                state.local_media.stop();
                (Some(Command::Media(MediaCommand::Stop)), Effects::NONE)
            }
            MediaIntent::Started {
                kind,
                path,
                generation,
            } => {
                state.local_media.started(kind, path, generation);
                (None, Effects::NONE)
            }
            MediaIntent::Finished {
                kind,
                path,
                generation,
            } => {
                state.local_media.finished(kind, path, generation);
                (None, Effects::NONE)
            }
            MediaIntent::Failed {
                kind,
                path,
                generation,
                error,
            } => {
                state.local_media.fail(kind, path, generation, error);
                (None, Effects::NONE)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MediaService;
    use crate::services::Service;
    use crate::shared::intent::{BusinessIntent, MediaIntent};
    use crate::shared::model::{
        Backed, Command, DeviceState, FilePath, LocalMediaError, LocalMediaKind, LocalMediaPhase,
        MediaCommand,
    };
    use crate::shared::route::PageId;

    fn path(name: &str) -> FilePath {
        FilePath::parse(name).expect("valid fixture path")
    }

    fn state_with_storage(available: bool) -> DeviceState {
        let mut state = DeviceState::default();
        state.backed = Backed {
            files: available,
            ..Backed::default()
        };
        state.display.panel_present = true;
        state
    }

    fn apply(
        service: &mut MediaService,
        state: &mut DeviceState,
        intent: MediaIntent,
    ) -> Option<Command> {
        service.apply(&BusinessIntent::Media(intent), state).0
    }

    #[test]
    fn open_without_storage_reports_unavailable_and_sends_no_command() {
        let mut service = MediaService;
        let mut state = state_with_storage(false);
        let track = path("music/track.mp3");
        let command = apply(&mut service, &mut state, MediaIntent::PlayMusic(track));
        assert_eq!(command, None);
        assert_eq!(state.local_media.kind, LocalMediaKind::Music);
        assert_eq!(state.local_media.phase, LocalMediaPhase::Failed);
        assert_eq!(state.local_media.error, LocalMediaError::Unavailable);
    }

    #[test]
    fn open_sends_the_worker_an_open_with_a_new_generation() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let text = path("notes/readme.txt");
        let first = apply(&mut service, &mut state, MediaIntent::OpenText(text));
        assert_eq!(
            first,
            Some(Command::Media(MediaCommand::Open {
                kind: LocalMediaKind::Text,
                path: text,
                generation: 1,
            }))
        );
        assert_eq!(state.local_media.phase, LocalMediaPhase::Loading);

        let track = path("music/track.flac");
        let second = apply(&mut service, &mut state, MediaIntent::PlayMusic(track));
        assert_eq!(
            second,
            Some(Command::Media(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path: track,
                generation: 2,
            }))
        );
        assert!(state.local_media.is_active(LocalMediaKind::Music, &track));
    }

    #[test]
    fn open_is_refused_while_recording_or_recording_playback_owns_the_device() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let track = path("music/track.mp3");
        state.recording.active = true;
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::PlayMusic(track)),
            None
        );
        assert_eq!(state.local_media.phase, LocalMediaPhase::Failed);
        assert_eq!(state.local_media.error, LocalMediaError::Busy);

        state.recording.active = false;
        state.recording.playing = Some(0);
        let text = path("notes/readme.txt");
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::OpenText(text)),
            None
        );
        assert_eq!(state.local_media.error, LocalMediaError::Busy);
    }

    #[test]
    fn tapping_the_active_track_again_stops_it_and_text_opens_the_text_page() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let track = path("music/loop.opus");
        assert!(apply(&mut service, &mut state, MediaIntent::PlayMusic(track)).is_some());
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::PlayMusic(track)),
            Some(Command::Media(MediaCommand::Stop))
        );
        assert!(state.local_media.is_idle());

        let text = path("notes/readme.txt");
        assert!(apply(&mut service, &mut state, MediaIntent::OpenText(text)).is_some());
        assert_eq!(state.page(), PageId::Text);
    }

    #[test]
    fn playing_another_track_replaces_the_current_one_with_a_new_generation() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let first = path("music/a.wav");
        let second = path("music/b.flac");
        assert!(apply(&mut service, &mut state, MediaIntent::PlayMusic(first)).is_some());
        let first_generation = state.local_media.generation;
        let command = apply(&mut service, &mut state, MediaIntent::PlayMusic(second));
        assert_eq!(
            command,
            Some(Command::Media(MediaCommand::Open {
                kind: LocalMediaKind::Music,
                path: second,
                generation: state.local_media.generation,
            }))
        );
        assert_eq!(state.local_media.generation, first_generation + 1);
        assert!(state.local_media.is_active(LocalMediaKind::Music, &second));
        // A late report from the replaced track must not disturb the new one.
        apply(
            &mut service,
            &mut state,
            MediaIntent::Finished {
                kind: LocalMediaKind::Music,
                path: first,
                generation: first_generation,
            },
        );
        assert!(state.local_media.is_active(LocalMediaKind::Music, &second));
    }

    #[test]
    fn video_opens_on_the_video_page_and_requires_a_panel() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let clip = path("clips/loop.mjpg");
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::PlayVideo(clip)),
            Some(Command::Media(MediaCommand::Open {
                kind: LocalMediaKind::Video,
                path: clip,
                generation: 1,
            }))
        );
        assert_eq!(state.page(), PageId::Video);
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::PlayVideo(clip)),
            Some(Command::Media(MediaCommand::Stop)),
            "a second tap on the playing clip stops it"
        );

        state.display.panel_present = false;
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::PlayVideo(clip)),
            None
        );
        assert_eq!(state.local_media.phase, LocalMediaPhase::Failed);
        assert_eq!(state.local_media.error, LocalMediaError::Unsupported);
        assert_eq!(state.page(), PageId::Video, "the refused open did not move");
    }

    #[test]
    fn video_pause_and_resume_only_command_a_live_video() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let clip = path("clips/loop.mjpg");
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::Pause),
            None,
            "nothing playing"
        );
        apply(&mut service, &mut state, MediaIntent::PlayVideo(clip));
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::Pause),
            Some(Command::Media(MediaCommand::Pause))
        );
        assert!(state.local_media.paused);
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::Pause),
            None,
            "already paused"
        );
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::Resume),
            Some(Command::Media(MediaCommand::Resume))
        );
        assert!(!state.local_media.paused);

        let track = path("music/a.wav");
        apply(&mut service, &mut state, MediaIntent::PlayMusic(track));
        assert_eq!(
            apply(&mut service, &mut state, MediaIntent::Pause),
            None,
            "music has no pause command"
        );
    }

    #[test]
    fn stop_clears_the_session_and_sends_stop() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let track = path("music/track.wav");
        apply(&mut service, &mut state, MediaIntent::PlayMusic(track));
        let command = apply(&mut service, &mut state, MediaIntent::Stop);
        assert_eq!(command, Some(Command::Media(MediaCommand::Stop)));
        assert!(state.local_media.is_idle());
        assert_eq!(state.local_media.kind, LocalMediaKind::None);
        assert_eq!(state.local_media.error, LocalMediaError::None);
    }

    #[test]
    fn reports_must_match_the_current_request() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let track = path("music/track.ogg");
        apply(&mut service, &mut state, MediaIntent::PlayMusic(track));

        assert_eq!(
            apply(
                &mut service,
                &mut state,
                MediaIntent::Started {
                    kind: LocalMediaKind::Music,
                    path: track,
                    generation: 99,
                }
            ),
            None
        );
        assert_eq!(state.local_media.phase, LocalMediaPhase::Loading);

        let generation = state.local_media.generation;
        apply(
            &mut service,
            &mut state,
            MediaIntent::Started {
                kind: LocalMediaKind::Music,
                path: track,
                generation,
            },
        );
        assert_eq!(state.local_media.phase, LocalMediaPhase::Active);

        apply(
            &mut service,
            &mut state,
            MediaIntent::Failed {
                kind: LocalMediaKind::Music,
                path: track,
                generation,
                error: LocalMediaError::Decode,
            },
        );
        assert_eq!(state.local_media.phase, LocalMediaPhase::Failed);
        assert_eq!(state.local_media.error, LocalMediaError::Decode);

        apply(
            &mut service,
            &mut state,
            MediaIntent::Finished {
                kind: LocalMediaKind::Music,
                path: track,
                generation,
            },
        );
        assert_eq!(state.local_media.phase, LocalMediaPhase::Failed);
    }

    #[test]
    fn a_natural_finish_returns_to_idle() {
        let mut service = MediaService;
        let mut state = state_with_storage(true);
        let track = path("music/track.opus");
        apply(&mut service, &mut state, MediaIntent::PlayMusic(track));
        let generation = state.local_media.generation;
        apply(
            &mut service,
            &mut state,
            MediaIntent::Started {
                kind: LocalMediaKind::Music,
                path: track,
                generation,
            },
        );
        apply(
            &mut service,
            &mut state,
            MediaIntent::Finished {
                kind: LocalMediaKind::Music,
                path: track,
                generation,
            },
        );
        assert!(state.local_media.is_idle());
        assert_eq!(state.local_media.kind, LocalMediaKind::None);
        assert_eq!(state.local_media.error, LocalMediaError::None);
    }
}
