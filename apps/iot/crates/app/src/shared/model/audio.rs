use crate::shared::intent::AudioIntent;
use iot_core::drivers::audio::{AudioPhase, AudioSample};

use super::Health;

/// Capture state behind the Audio page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioState {
    /// What the page asked for: the capture that runs, and the one that was stopped.
    pub phase: AudioPhase,
    /// Whether the capture part is answering. The page stays; the poll retries the part.
    pub health: Health,
    /// What the page draws: the samples behind the phase.
    pub view: AudioView,
}

/// The samples the Audio page draws. Nothing outside the page's own drawing reads them, so
/// they are kept apart from the phase the capture logic decides on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioView {
    /// The most recent capture poll, always current even while stopped — the driver keeps
    /// running underneath, so resuming picks the sweep up wherever it has moved to rather
    /// than where the previous capture left it.
    pub live: AudioSample,
    /// The poll latched when a capture stopped, so a stopped capture keeps showing what it
    /// caught instead of following the still-running scope.
    pub captured: AudioSample,
}

impl Default for AudioState {
    fn default() -> Self {
        Self::boot()
    }
}

impl AudioState {
    /// The state a board boots into: idle, with a blank envelope on both sides so the Audio
    /// page draws a flat line until a capture runs.
    pub const BOOT: Self = Self {
        phase: AudioPhase::Idle,
        health: Health::Ready,
        view: AudioView {
            live: AudioSample::ZERO,
            captured: AudioSample::ZERO,
        },
    };

    pub const fn boot() -> Self {
        Self::BOOT
    }

    /// The Audio page's one transition, refused when the board wired no capture part.
    pub(crate) fn apply(&mut self, intent: AudioIntent, wired: bool) {
        if !wired {
            return;
        }
        match (intent, self.phase) {
            (AudioIntent::Start, AudioPhase::Idle | AudioPhase::Stopped) => {
                self.phase = AudioPhase::Recording;
            }
            (AudioIntent::Stop, AudioPhase::Recording) => {
                self.view.captured = self.view.live;
                self.phase = AudioPhase::Stopped;
            }
            _ => {}
        }
    }

    /// A capture poll: the part's health and the live envelope, refused when nothing is wired.
    pub(crate) fn observe(&mut self, sample: AudioSample, wired: bool) {
        if !wired {
            return;
        }
        self.health = match sample.fault {
            Some(reason) => Health::Down(reason),
            None => Health::Ready,
        };
        self.view.live = sample;
    }
}

#[cfg(all(test, feature = "localpage"))]
mod tests {
    use super::*;
    use crate::shared::intent::*;
    use crate::state::test_support::*;
    use iot_core::drivers::audio::{AudioEnvelope, SAMPLES_PER_COLUMN};
    use iot_core::drivers::motion::MotionCapabilities;
    use iot_core::ui::Layout;

    const ALL_CAPS: MotionCapabilities = MotionCapabilities::TAP;

    fn loud(amplitude: i16) -> AudioSample {
        let mut samples = [0_i16; SAMPLES_PER_COLUMN as usize];
        samples[SAMPLES_PER_COLUMN as usize / 2] = amplitude;
        let mut envelope = AudioEnvelope::default();
        envelope.push(&samples);
        AudioSample {
            envelope,
            elapsed_ms: 7,
            restarts: 0,
            dba_lsb: 0,
            fault: None,
        }
    }

    fn apply(manager: &mut DeviceManager, operation: InputIntent) {
        manager.apply_intent(Intent::Input(operation), &Layout::EMPTY);
    }

    fn on_audio_page() -> DeviceManager {
        let manager = landed(DeviceManager::boot(Boot {
            backed: Backed {
                motion: Some(ALL_CAPS),
                audio: true,
                ..Backed::NONE
            },
            boot_page: PageId::Audio,
            ..Default::default()
        }));
        assert_eq!(manager.state().page(), PageId::Audio);
        manager
    }

    fn tap_page(manager: &mut DeviceManager) {
        let page = manager.state().page();
        apply(manager, tap());
        assert_eq!(manager.state().page(), page, "a tap never turns the page");
    }

    fn record(manager: &mut DeviceManager, capture: AudioIntent) {
        manager.apply_business(BusinessIntent::Audio(capture));
    }

    #[test]
    fn the_status_snapshot_follows_capture_playback_and_camera() {
        let mut manager = on_audio_page();
        assert!(manager.state_ref().status_snapshot().is_empty());

        record(&mut manager, AudioIntent::Start);
        manager.apply_capture(loud(8_000), 1_000);
        let status = manager.state_ref().status_snapshot();
        assert!(status.recording && status.mic_live && status.animating());
        assert_eq!(
            status.recording_wave,
            manager
                .state_ref()
                .audio
                .view
                .live
                .envelope
                .recent_scope::<32>()
        );
        assert_eq!(status.playback_wave, [0; 32]);

        record(&mut manager, AudioIntent::Stop);
        let stopped = manager.state_ref().status_snapshot();
        assert!(!stopped.recording);
        assert!(
            stopped.mic_live && stopped.animating(),
            "the waveform follows arriving capture samples, not the phase"
        );
        assert_eq!(
            stopped.recording_wave,
            manager
                .state_ref()
                .audio
                .view
                .live
                .envelope
                .recent_scope::<32>()
        );
        assert_eq!(stopped.playback_wave, [0; 32]);

        manager.tick_status(1_500);
        let expired = manager.state_ref().status_snapshot();
        assert!(!expired.mic_live && !expired.animating());
        assert_eq!(expired.recording_wave, [0; 32]);
        assert_eq!(expired.playback_wave, [0; 32]);

        manager.observe_playback_peaks([7; 32], 2_000);
        manager.state_mut().recording.playing = Some(2);
        let saved = manager.state_ref().status_snapshot();
        assert!(saved.playing && saved.speaker_live && saved.animating());
        assert_eq!(saved.playback_wave, [7; 32]);
        assert_eq!(saved.recording_wave, [0; 32]);

        manager.clear_playback_peaks();
        manager.state_mut().recording.playing = None;
        let quiet = manager.state_ref().status_snapshot();
        assert!(!quiet.playing && !quiet.speaker_live && !quiet.animating());
        assert_eq!(quiet.playback_wave, [0; 32]);
        assert_eq!(quiet.recording_wave, [0; 32]);

        manager.state_mut().playback.phase = PlaybackPhase::Playing;
        manager.state_mut().playback.muted = true;
        manager.observe_camera(true);
        manager.observe_playback_peaks([7; 32], 3_000);
        let playing = manager.state_ref().status_snapshot();
        assert!(
            playing.playing
                && playing.muted
                && playing.camera
                && playing.speaker_live
                && playing.animating()
        );
        assert_eq!(playing.playback_wave, [7; 32]);

        record(&mut manager, AudioIntent::Start);
        manager.apply_capture(loud(8_000), 3_000);
        let both = manager.state_ref().status_snapshot();
        assert!(both.recording && both.playing && both.mic_live && both.speaker_live);
        assert_eq!(both.playback_wave, [7; 32]);
        assert_eq!(
            both.recording_wave,
            manager
                .state_ref()
                .audio
                .view
                .live
                .envelope
                .recent_scope::<32>()
        );
    }

    #[test]
    fn a_capture_that_lost_its_codec_reports_it_and_clears_it_when_it_returns() {
        let mut manager = on_audio_page();
        let mut lost = loud(1_000);
        lost.fault = Some("the codec did not answer on I2C");
        manager.apply_capture(lost, 0);
        assert_eq!(
            manager.state().audio_snapshot().health,
            Health::Down("the codec did not answer on I2C"),
            "a fault reaches the page instead of dropping the part"
        );
        manager.apply_capture(loud(1_000), 0);
        assert_eq!(
            manager.state().audio_snapshot().health,
            Health::Ready,
            "the next clean sample clears it, so the page can leave NO IN"
        );
    }

    #[test]
    fn a_capture_poll_is_kept_only_when_audio_is_enabled() {
        let mut disabled = DeviceManager::new();
        disabled.apply_capture(loud(8_000), 0);
        assert_eq!(disabled.state().audio.view.live.envelope.committed(), 0);

        let mut enabled = DeviceManager::boot(Boot {
            backed: Backed {
                audio: true,
                ..Backed::NONE
            },
            ..Default::default()
        });
        enabled.apply_capture(loud(8_000), 0);
        assert_eq!(enabled.state().audio.view.live.envelope.committed(), 1);
        assert_eq!(
            enabled.state().audio.phase,
            AudioPhase::Idle,
            "not captured yet"
        );
    }

    #[test]
    fn capture_starts_and_stops_from_the_audio_intent() {
        let mut manager = on_audio_page();
        record(&mut manager, AudioIntent::Start);
        assert_eq!(manager.state().audio.phase, AudioPhase::Recording);

        manager.apply_capture(loud(8_000), 0);
        record(&mut manager, AudioIntent::Stop);
        assert_eq!(manager.state().audio.phase, AudioPhase::Stopped);
        assert_eq!(
            manager.state().audio.view.captured.envelope.committed(),
            1,
            "the poll on record is latched for the panel"
        );
    }

    #[test]
    fn a_stopped_capture_keeps_what_it_caught() {
        let mut manager = on_audio_page();
        record(&mut manager, AudioIntent::Start);
        manager.apply_capture(loud(8_000), 0);
        record(&mut manager, AudioIntent::Stop);
        let stopped = manager.state().audio.view.captured;

        let polled_on = loud(20_000);
        manager.apply_capture(polled_on, 0);
        assert_eq!(
            manager.state().audio.view.captured,
            stopped,
            "the driver keeps polling but a stopped capture is frozen"
        );
        assert_eq!(
            manager.state().audio.view.live,
            polled_on,
            "live is the driver's latest poll, so resuming picks the scope up"
        );
    }

    #[test]
    fn a_page_tap_starts_no_capture_only_the_record_control_does() {
        let mut manager = on_audio_page();
        tap_page(&mut manager);
        assert_eq!(manager.state().page(), PageId::Audio, "the page holds");
        assert_eq!(
            manager.state().audio.phase,
            AudioPhase::Idle,
            "the old whole-page tap no longer starts capture"
        );
    }

    #[test]
    fn a_tap_off_the_audio_page_neither_records_nor_moves_the_light() {
        let mut manager = on_audio_page();
        let before = manager.state().lights[0];

        for _ in 0..PageId::ALL.len() {
            if manager.state().page() == PageId::Input {
                break;
            }
            manager.apply_business(BusinessIntent::Navigation(NavigationIntent::NextPage));
        }
        assert_eq!(manager.state().page(), PageId::Input, "walked off audio");

        apply(&mut manager, tap());
        assert_eq!(
            manager.state().audio.phase,
            AudioPhase::Idle,
            "never records"
        );
        assert_eq!(
            manager.state().lights[0],
            before,
            "the input page has no light verb"
        );
    }
}
