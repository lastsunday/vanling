//! The recording store's side of a frame: the command an intent earned, saved-recording
//! playback into its own mixer channel, and the store report back into state.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::any::TypeId;

use iot_core::drivers::media;
use iot_core::drivers::mixer::MixHandle;

use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::feature::recording::RecordingHub;
use crate::runtime::feature::voice::{self, Decoder};
use crate::runtime::system::System;
use crate::state::{Command, DeviceManager, RecordingCommand, RecordingSummary};

/// How much decoded PCM is kept queued ahead of the speaker, in 20 ms frames.
const PLAYBACK_PREFILL_FRAMES: usize = 4;
const PLAYBACK_PREFILL_SAMPLES: usize = voice::OPUS_FRAME_SAMPLES * PLAYBACK_PREFILL_FRAMES;

struct Playing {
    id: u8,
    offset: u32,
    ended: bool,
    failed: bool,
    handle: MixHandle,
    decoder: Decoder,
    opus: [u8; voice::OPUS_MAX_PACKET_BYTES],
    pcm: [i16; voice::MAX_OPUS_FRAME_SAMPLES],
}

impl Playing {
    fn new(id: u8, handle: MixHandle) -> Self {
        Self {
            id,
            offset: 0,
            ended: false,
            failed: false,
            handle,
            decoder: Decoder::new(),
            opus: [0; voice::OPUS_MAX_PACKET_BYTES],
            pcm: [0; voice::MAX_OPUS_FRAME_SAMPLES],
        }
    }
}

pub(crate) struct RecordingSystem {
    hub: Option<&'static RecordingHub>,
    speaker: Option<&'static Shared>,
    playing: Option<Box<Playing>>,
    sync_store: bool,
    start_failed: bool,
    play_failed: bool,
}

impl RecordingSystem {
    pub(crate) fn new(
        hub: Option<&'static RecordingHub>,
        speaker: Option<&'static Shared>,
    ) -> Self {
        Self {
            hub,
            speaker,
            playing: None,
            sync_store: hub.is_some(),
            start_failed: false,
            play_failed: false,
        }
    }

    fn stop_playback_channel(&mut self) {
        if let Some(playing) = self.playing.take()
            && let Some(shared) = self.speaker
        {
            playback::close_channel(shared, playing.handle);
        }
    }

    fn handle(&mut self, command: RecordingCommand) {
        let Some(hub) = self.hub else {
            log::error!("[REC] {command:?} arrived with no recording store");
            if matches!(command, RecordingCommand::Play(_)) {
                self.play_failed = true;
            }
            return;
        };
        match command {
            RecordingCommand::Start => match hub.start() {
                Ok(id) => {
                    log::info!("[REC] started on slot {id}");
                    media::demand(media::WANT_RECORDING);
                    self.sync_store = true;
                }
                Err(error) => {
                    log::error!("[REC] start refused: {error:?}");
                    self.start_failed = true;
                }
            },
            RecordingCommand::Refresh => {
                self.sync_store = true;
                log::info!("[REC] refreshing the saved list");
            }
            RecordingCommand::Stop => {
                match hub.stop() {
                    Ok(Some(recording)) => log::info!(
                        "[REC] stopped recording {} ({} ms, {} B)",
                        recording.id,
                        recording.ms,
                        recording.bytes
                    ),
                    Ok(None) => log::info!("[REC] stopped an empty recording"),
                    Err(error) => log::error!("[REC] stop failed: {error:?}"),
                }
                media::release(media::WANT_RECORDING);
                self.sync_store = true;
            }
            RecordingCommand::Delete(id) => {
                if self
                    .playing
                    .as_ref()
                    .is_some_and(|playing| playing.id == id)
                {
                    self.stop_playback_channel();
                }
                match hub.delete(id) {
                    Ok(true) => log::info!("[REC] deleted recording {id}"),
                    Ok(false) => log::warn!("[REC] recording {id} was not on the store"),
                    Err(error) => log::error!("[REC] delete {id} failed: {error:?}"),
                }
                self.sync_store = true;
            }
            RecordingCommand::Play(id) => {
                self.stop_playback_channel();
                let Some(shared) = self.speaker else {
                    log::warn!("[REC] playback of {id} needs a speaker");
                    self.play_failed = true;
                    return;
                };
                if hub.recording(id).is_none() {
                    log::warn!("[REC] recording {id} is not on the store");
                    self.play_failed = true;
                    return;
                }
                match playback::open_playback_channel(shared) {
                    Ok(handle) => {
                        log::info!("[REC] playing recording {id}");
                        self.playing = Some(Box::new(Playing::new(id, handle)));
                    }
                    Err(error) => {
                        log::warn!("[REC] the speaker refused playback: {error}");
                        self.play_failed = true;
                    }
                }
            }
            RecordingCommand::StopPlay => {
                if let Some(playing) = self.playing.take() {
                    if let Some(shared) = self.speaker {
                        playback::close_channel(shared, playing.handle);
                    }
                    log::info!("[REC] stopped playback of {}", playing.id);
                }
            }
        }
    }

    /// Decodes saved frames into the playback channel and tops the prefill up once per tick.
    fn advance(&mut self, manager: &mut DeviceManager) {
        if self.play_failed {
            self.play_failed = false;
            manager.recording_playback_finished();
        }
        let (Some(hub), Some(shared)) = (self.hub, self.speaker) else {
            if self.playing.is_some() {
                self.playing = None;
                manager.recording_playback_finished();
            }
            return;
        };
        let Some(playing) = self.playing.as_mut() else {
            return;
        };
        if !playing.ended && !playing.failed {
            while playing.handle.pending() < PLAYBACK_PREFILL_SAMPLES {
                match hub.read_frame(playing.id, playing.offset, &mut playing.opus) {
                    Ok(Some((next, len))) => {
                        playing.offset = next;
                        let Some(got) = playing
                            .decoder
                            .decode(&playing.opus[..len], &mut playing.pcm)
                        else {
                            continue;
                        };
                        if got == 0 {
                            continue;
                        }
                        if !playing.handle.push(&playing.pcm[..got]) {
                            log::warn!("[REC] playback ring refused PCM; stopping");
                            playing.failed = true;
                            break;
                        }
                    }
                    Ok(None) => {
                        playing.ended = true;
                        break;
                    }
                    Err(error) => {
                        log::warn!("[REC] playback read failed: {error:?}");
                        playing.failed = true;
                        break;
                    }
                }
            }
        }
        let finish = playing.failed || (playing.ended && playing.handle.pending() == 0);
        if !finish {
            return;
        }
        let id = playing.id;
        let handle = playing.handle;
        let failed = playing.failed;
        self.playing = None;
        playback::close_channel(shared, handle);
        if failed {
            log::warn!("[REC] playback of {id} stopped early");
        }
        manager.recording_playback_finished();
    }

    fn sync(&mut self, manager: &mut DeviceManager) {
        if self.sync_store
            && let Some(hub) = self.hub
        {
            self.sync_store = false;
            let summaries: Vec<RecordingSummary> = hub
                .recordings()
                .into_iter()
                .map(RecordingSummary::from)
                .collect();
            manager.apply_recordings(&summaries);
        }
        if self.start_failed {
            self.start_failed = false;
            manager.recording_start_failed();
        }
    }
}

impl System for RecordingSystem {
    fn tick(&mut self, manager: &mut DeviceManager, _now_ms: u32) {
        self.advance(manager);
        self.sync(manager);
    }

    fn takes(&self) -> Option<TypeId> {
        Some(TypeId::of::<RecordingCommand>())
    }

    fn take(&mut self, command: &mut Option<Command>) {
        match command.take() {
            Some(Command::Recording(command)) => self.handle(command),
            other => *command = other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::coordinator::systems::test_support::{
        MediaBits, media_lock, opus_frames, recording_hub, recording_manager,
    };
    use crate::shared::intent::{BusinessIntent, RecordingIntent};
    use crate::state::RecordingCommand;
    use iot_core::drivers::playback::{Recovery, SampleSource, Speaker, SpeakerFault};
    use iot_core::drivers::recording::Recording;

    #[derive(Default)]
    struct DrainingSpeaker {
        source: Option<Box<dyn SampleSource>>,
    }

    impl Speaker for DrainingSpeaker {
        fn play(&mut self, source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
            self.source = Some(source);
            Ok(())
        }

        fn set_muted(&mut self, _muted: bool) -> Result<(), SpeakerFault> {
            Ok(())
        }

        fn feed(&mut self, _now_ms: u64) -> bool {
            let Some(source) = self.source.as_mut() else {
                return false;
            };
            let mut buf = [0i16; 1_024];
            source.fill(&mut buf);
            !source.done()
        }

        fn recover(&mut self) -> Option<Recovery> {
            None
        }
    }

    fn apply(manager: &mut DeviceManager, intent: RecordingIntent) -> Option<Command> {
        manager.apply_business(BusinessIntent::Recording(intent))
    }

    fn deliver(system: &mut RecordingSystem, command: Option<Command>) {
        let mut command = command;
        system.take(&mut command);
        assert!(command.is_none(), "the recording system left {command:?}");
    }

    fn seed(hub: &RecordingHub, frames: &[Vec<u8>]) -> Recording {
        hub.start().expect("a free slot");
        for frame in frames {
            hub.append(frame, voice::OPUS_FRAME_MS as u32)
                .expect("room for a frame");
        }
        hub.stop()
            .expect("stop succeeds")
            .expect("a seeded recording has frames")
    }

    fn pump(shared: &'static Shared) {
        for _ in 0..32 {
            shared.lock(|output| {
                output.speaker.borrow_mut().feed(0);
            });
        }
    }

    #[test]
    fn start_stop_delete_sync_the_store_and_release_capture() {
        let _media = media_lock();
        let _bits = MediaBits::grant(0);
        let hub = recording_hub(2);
        let mut manager = recording_manager();
        let mut system = RecordingSystem::new(Some(hub), None);

        let command = apply(&mut manager, RecordingIntent::Start);
        assert!(matches!(
            command,
            Some(Command::Recording(RecordingCommand::Start))
        ));
        deliver(&mut system, command);
        assert!(manager.state_ref().recording.active);
        assert_eq!(
            media::wanted() & media::WANT_RECORDING,
            media::WANT_RECORDING
        );
        assert!(hub.is_recording());

        hub.append(&[1, 2, 3, 4], 20).expect("first frame");
        hub.append(&[5, 6, 7], 20).expect("second frame");

        let command = apply(&mut manager, RecordingIntent::Stop);
        assert!(matches!(
            command,
            Some(Command::Recording(RecordingCommand::Stop))
        ));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert_eq!(media::wanted() & media::WANT_RECORDING, 0);
        assert!(!manager.state_ref().recording.active);
        let listed = manager.state_ref().recording.items();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, 0);
        assert_eq!(listed[0].ms, 40);
        assert_eq!(listed[0].bytes, 16);
        assert_eq!(hub.recordings().len(), 1);

        let command = apply(&mut manager, RecordingIntent::Delete(0));
        assert!(matches!(
            command,
            Some(Command::Recording(RecordingCommand::Delete(0)))
        ));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert!(manager.state_ref().recording.items().is_empty());
        assert!(hub.recordings().is_empty());
    }

    #[test]
    fn the_first_tick_lists_saved_recordings_without_a_refresh() {
        let hub = recording_hub(2);
        let meta = seed(hub, &opus_frames(2));
        let mut manager = recording_manager();
        let mut system = RecordingSystem::new(Some(hub), None);
        assert!(manager.state_ref().recording.items().is_empty());

        system.tick(&mut manager, 0);
        let listed = manager.state_ref().recording.items();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, meta.id);
        assert_eq!(listed[0].bytes, meta.bytes);
    }

    #[test]
    fn refresh_syncs_saved_recordings_into_state() {
        let _media = media_lock();
        let _bits = MediaBits::grant(0);
        let hub = recording_hub(2);
        let meta = seed(hub, &opus_frames(2));
        let mut manager = recording_manager();
        let mut system = RecordingSystem::new(Some(hub), None);
        assert!(manager.state_ref().recording.items().is_empty());

        let command = apply(&mut manager, RecordingIntent::Refresh);
        assert_eq!(command, Some(Command::Recording(RecordingCommand::Refresh)));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);

        let listed = manager.state_ref().recording.items();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, meta.id);
        assert_eq!(listed[0].bytes, meta.bytes);
        assert!(!manager.state_ref().recording.active);
    }

    #[test]
    fn a_refused_start_clears_the_active_latch() {
        let _media = media_lock();
        let _bits = MediaBits::grant(0);
        let hub = recording_hub(0);
        let mut manager = recording_manager();
        let mut system = RecordingSystem::new(Some(hub), None);

        let command = apply(&mut manager, RecordingIntent::Start);
        deliver(&mut system, command);
        assert!(manager.state_ref().recording.active);
        system.tick(&mut manager, 0);
        assert!(!manager.state_ref().recording.active);
        assert_eq!(media::wanted() & media::WANT_RECORDING, 0);
        assert!(!hub.is_recording());
    }

    #[test]
    fn saved_playback_decodes_plays_out_and_clears_its_latch_at_the_end() {
        let hub = recording_hub(2);
        let meta = seed(hub, &opus_frames(3));
        let shared = playback::share(Box::new(DrainingSpeaker::default()));
        let mut manager = recording_manager();
        manager.apply_recordings(&[RecordingSummary::from(meta)]);
        let mut system = RecordingSystem::new(Some(hub), Some(shared));

        let command = apply(&mut manager, RecordingIntent::Play(meta.id));
        deliver(&mut system, command);
        assert_eq!(manager.state_ref().recording.playing, Some(meta.id));
        system.tick(&mut manager, 0);
        assert!(system.playing.is_some());
        let pending = system.playing.as_ref().expect("playing").handle.pending();
        assert!(pending > 0, "the decoder pushed no PCM into its channel");
        assert_eq!(manager.state_ref().recording.playing, Some(meta.id));

        pump(shared);
        assert_eq!(
            system.playing.as_ref().expect("playing").handle.pending(),
            0,
            "the speaker did not drain the playback channel"
        );
        system.tick(&mut manager, 0);
        assert!(system.playing.is_none());
        assert_eq!(manager.state_ref().recording.playing, None);
    }

    #[test]
    fn stopping_playback_closes_only_its_channel() {
        let hub = recording_hub(2);
        let meta = seed(hub, &opus_frames(2));
        let shared = playback::share(Box::new(DrainingSpeaker::default()));
        let (live, file) = playback::open_channels(shared).expect("two session channels");
        let mut manager = recording_manager();
        manager.apply_recordings(&[RecordingSummary::from(meta)]);
        let mut system = RecordingSystem::new(Some(hub), Some(shared));

        let command = apply(&mut manager, RecordingIntent::Play(meta.id));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert!(system.playing.is_some());

        let command = apply(&mut manager, RecordingIntent::StopPlay);
        assert!(matches!(
            command,
            Some(Command::Recording(RecordingCommand::StopPlay))
        ));
        deliver(&mut system, command);
        assert!(system.playing.is_none());
        assert_eq!(manager.state_ref().recording.playing, None);
        pump(shared);

        assert!(live.push(&[100; 64]));
        assert!(file.push(&[200; 64]));
        assert_eq!(live.pending(), 64);
        assert_eq!(file.pending(), 64);
        pump(shared);
        assert!(
            live.pending() < 64,
            "stopping saved playback closed the live channel"
        );
        assert!(
            file.pending() < 64,
            "stopping saved playback closed the file channel"
        );
    }

    #[test]
    fn deleting_the_playing_recording_closes_its_channel() {
        let hub = recording_hub(2);
        let meta = seed(hub, &opus_frames(2));
        let shared = playback::share(Box::new(DrainingSpeaker::default()));
        let mut manager = recording_manager();
        manager.apply_recordings(&[RecordingSummary::from(meta)]);
        let mut system = RecordingSystem::new(Some(hub), Some(shared));

        let command = apply(&mut manager, RecordingIntent::Play(meta.id));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert!(system.playing.is_some());

        let command = apply(&mut manager, RecordingIntent::Delete(meta.id));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert!(system.playing.is_none());
        assert_eq!(manager.state_ref().recording.playing, None);
        assert!(manager.state_ref().recording.items().is_empty());
        pump(shared);
        assert!(
            !playback::output_active(shared),
            "the deleted recording's channel still held the speaker"
        );
    }

    #[test]
    fn playback_failures_clear_the_state_latch() {
        let hub = recording_hub(1);
        let meta = seed(hub, &opus_frames(1));
        let summary = RecordingSummary::from(meta);

        let mut manager = recording_manager();
        manager.apply_recordings(&[summary]);
        let mut no_speaker = RecordingSystem::new(Some(hub), None);
        let command = apply(&mut manager, RecordingIntent::Play(meta.id));
        deliver(&mut no_speaker, command);
        no_speaker.tick(&mut manager, 0);
        assert_eq!(manager.state_ref().recording.playing, None);
        assert!(no_speaker.playing.is_none());

        let mut manager = recording_manager();
        manager.apply_recordings(&[summary]);
        let mut no_store = RecordingSystem::new(None, None);
        let command = apply(&mut manager, RecordingIntent::Play(meta.id));
        deliver(&mut no_store, command);
        no_store.tick(&mut manager, 0);
        assert_eq!(manager.state_ref().recording.playing, None);

        let empty = recording_hub(1);
        let mut manager = recording_manager();
        manager.apply_recordings(&[summary]);
        let mut missing = RecordingSystem::new(Some(empty), None);
        let command = apply(&mut manager, RecordingIntent::Play(meta.id));
        deliver(&mut missing, command);
        missing.tick(&mut manager, 0);
        assert_eq!(manager.state_ref().recording.playing, None);
    }

    #[test]
    fn a_disconnect_stops_capture_and_playback_while_session_channels_stay_open() {
        let _media = media_lock();
        let _bits = MediaBits::grant(0);
        let hub = recording_hub(2);
        let meta = seed(hub, &opus_frames(3));
        let shared = playback::share(Box::new(DrainingSpeaker::default()));
        let (live, file) = playback::open_channels(shared).expect("two session channels");
        let mut manager = recording_manager();
        manager.apply_recordings(&[RecordingSummary::from(meta)]);
        let mut system = RecordingSystem::new(Some(hub), Some(shared));

        let command = apply(&mut manager, RecordingIntent::Start);
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert!(hub.is_recording());
        assert_eq!(
            media::wanted() & media::WANT_RECORDING,
            media::WANT_RECORDING
        );

        let command = apply(&mut manager, RecordingIntent::Play(meta.id));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert!(system.playing.is_some());

        for intent in [RecordingIntent::Stop, RecordingIntent::StopPlay] {
            let command = apply(&mut manager, intent);
            deliver(&mut system, command);
        }
        system.tick(&mut manager, 0);

        assert!(!hub.is_recording());
        assert_eq!(media::wanted() & media::WANT_RECORDING, 0);
        assert!(system.playing.is_none());
        assert!(!manager.state_ref().recording.active);
        assert_eq!(manager.state_ref().recording.playing, None);

        pump(shared);
        assert!(live.push(&[100; 64]));
        assert!(file.push(&[200; 64]));
        pump(shared);
        assert!(live.pending() < 64, "disconnect closed the live channel");
        assert!(file.pending() < 64, "disconnect closed the file channel");
    }

    #[test]
    fn commands_without_a_recording_store_fail_playback_cleanly() {
        let mut manager = recording_manager();
        let summary = RecordingSummary {
            id: 0,
            ms: 20,
            bytes: 8,
        };
        manager.apply_recordings(&[summary]);
        let mut system = RecordingSystem::new(None, None);
        let command = apply(&mut manager, RecordingIntent::Play(0));
        deliver(&mut system, command);
        system.tick(&mut manager, 0);
        assert_eq!(manager.state_ref().recording.playing, None);
    }
}
