//! `PlaybackState` to `PlaybackCommand`: once per intent, so two edges in one frame do not
//! collapse; and once per frame, so a command the queue had no room for is offered again.

use embassy_sync::channel::TrySendError;

use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::workers::{Playback, PlaybackQueue};
use crate::state::{DeviceManager, PlaybackCommand, PlaybackState};

use crate::runtime::system::System;

pub(crate) struct PlaybackSystem {
    playback: &'static Playback,
    speaker: Option<&'static Shared>,
    previous: PlaybackState,
}

impl PlaybackSystem {
    pub(crate) fn new(
        state: PlaybackState,
        playback: &'static Playback,
        speaker: Option<&'static Shared>,
    ) -> Self {
        Self {
            playback,
            speaker,
            previous: state,
        }
    }

    /// Queues the edges this state crossed. A command that found no room leaves its field
    /// behind, so the next call offers the same edge again instead of losing it.
    fn dispatch(&mut self, after: PlaybackState) {
        if let Some(command) = after.mute_command(&self.previous)
            && queue(&self.playback.to, command)
        {
            self.previous.muted = after.muted;
        }
        if let Some(command) = after.volume_command(&self.previous)
            && queue(&self.playback.to, command)
        {
            self.previous.volume = after.volume;
        }
        match after.play_command(&self.previous) {
            Some(command) if !queue(&self.playback.to, command) => {}
            _ => self.previous.phase = after.phase,
        }
    }
}

impl System for PlaybackSystem {
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        match self.speaker {
            Some(speaker) if playback::output_active(speaker) => {
                manager.observe_playback_peaks(playback::peaks(speaker), now_ms);
            }
            _ => manager.clear_playback_peaks(),
        }
        self.dispatch(manager.playback_state());
    }

    fn intent(&mut self, manager: &DeviceManager) {
        self.dispatch(manager.playback_state());
    }
}

fn queue(to: &PlaybackQueue, command: PlaybackCommand) -> bool {
    match to.try_send(command) {
        Ok(()) => true,
        Err(TrySendError::Full(command)) => {
            log::error!("[PLAY] {command:?} had no room, asking again");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::workers::Playback;
    use crate::state::DeviceManager;
    use alloc::boxed::Box;
    use iot_core::drivers::playback::{Recovery, SampleSource, Speaker, SpeakerFault};

    struct PullingSpeaker {
        source: Option<Box<dyn SampleSource>>,
    }

    impl Speaker for PullingSpeaker {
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
            let mut out = [0i16; 256];
            source.fill(&mut out) > 0
        }

        fn recover(&mut self) -> Option<Recovery> {
            None
        }
    }

    struct Tone {
        left: usize,
    }

    impl SampleSource for Tone {
        fn fill(&mut self, out: &mut [i16]) -> usize {
            let count = out.len().min(self.left);
            out[..count].fill(8_000);
            self.left -= count;
            count
        }

        fn done(&self) -> bool {
            self.left == 0
        }
    }

    fn pump(shared: &'static Shared) {
        shared.lock(|output| {
            output.speaker.borrow_mut().feed(0);
        });
    }

    #[test]
    fn speaker_peaks_follow_output_activity_and_clear_when_it_stops() {
        let shared = playback::share(Box::new(PullingSpeaker { source: None }));
        playback::start_source(shared, Box::new(Tone { left: 4_096 }))
            .expect("a source opens the output");
        for _ in 0..4 {
            pump(shared);
        }
        assert!(playback::output_active(shared));
        let peaks = playback::peaks(shared);
        assert!(
            peaks.iter().any(|&peak| peak != 0),
            "the mixer produced peaks: {peaks:?}"
        );

        let worker = Box::leak(Box::new(Playback::new()));
        let mut manager = DeviceManager::new();
        let mut system = PlaybackSystem::new(manager.playback_state(), worker, Some(shared));
        system.tick(&mut manager, 1_000);
        let live = manager.state_ref().status_snapshot();
        assert!(live.speaker_live && live.animating());
        assert_eq!(live.playback_wave, peaks);

        while playback::output_active(shared) {
            pump(shared);
        }
        assert!(
            playback::peaks(shared).iter().any(|&peak| peak != 0),
            "the mixer keeps its last peaks after finishing"
        );

        system.tick(&mut manager, 2_000);
        let stopped = manager.state_ref().status_snapshot();
        assert!(!stopped.speaker_live && !stopped.animating());
        assert_eq!(stopped.playback_wave, [0; 32]);
        assert_eq!(manager.state_ref().playback.view.peaks, [0; 32]);
    }

    #[test]
    fn a_stale_volume_report_does_not_send_the_old_level_back() {
        use crate::shared::intent::{BusinessIntent, PlaybackAction};
        use crate::shared::model::Backed;
        use crate::state::Boot;

        let worker = Box::leak(Box::new(Playback::new()));
        let mut manager = DeviceManager::boot(Boot {
            backed: Backed {
                files: false,
                playback: true,
                ..Backed::NONE
            },
            ..Boot::default()
        });
        let mut system = PlaybackSystem::new(manager.playback_state(), worker, None);
        manager.apply_business(BusinessIntent::Playback(PlaybackAction::SetVolume(80)));
        system.intent(&manager);
        assert!(matches!(
            worker.to.try_receive(),
            Ok(PlaybackCommand::SetVolume(80))
        ));

        manager.apply_business(BusinessIntent::Playback(PlaybackAction::Volume(60)));
        system.intent(&manager);
        assert!(worker.to.try_receive().is_err(), "no volume echo is queued");
        assert_eq!(manager.playback_state().volume, 80);
        assert_eq!(manager.playback_state().applied_volume, 60);
    }
}
