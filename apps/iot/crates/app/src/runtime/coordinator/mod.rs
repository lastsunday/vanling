//! One frame: process_intents, a sweep over the systems in registered order, present, wait.
//! Intents are applied before anything reads state; the surfaces draw what this frame settled.

mod pacing;
mod systems;

use crate::shared::intent::{BusinessIntent, DisplayIntent};
use crate::shared::model::AudioPhase;
use crate::state::DeviceManager;
use embassy_futures::select::select6;
use embassy_time::{Duration, Instant, Timer};

use crate::render::RenderSet;
use crate::runtime::feature::input::IntentBus;
use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::feature::remote::RemoteHub;
use crate::runtime::feature::voice::VoiceHub;
use crate::runtime::workers::{CaptureWindow, Http, MediaWake, Scan};
use iot_core::boot::Readiness;
use iot_core::diagnostics::LoadWindow;
use iot_core::drivers::media;

use self::pacing::{FramePacer, Wait};
pub(crate) use self::systems::VoiceSystem;
pub(crate) use self::systems::{
    CaptureSystem, DemandSystem, FilesSystem, GovernorSystem, HttpSystem, MediaSystem,
    NetworkSystem, NoticeSystem, PageSystem, PlaybackSystem, RecordingSystem, Schedule,
    StatusSystem, SystemLogSystem, SystemSystem, WebSystem,
};

#[allow(clippy::too_many_arguments)]
pub async fn run_loop(
    bus: &'static IntentBus,
    capture: &'static CaptureWindow,
    scan: &'static Scan,
    http: &'static Http,
    media_wake: &'static MediaWake,
    readiness: &'static Readiness,
    remote: &'static RemoteHub,
    voice: &'static VoiceHub,
    speaker: Option<&'static Shared>,
    mut renderers: RenderSet,
    manager: &mut DeviceManager,
    schedule: &mut Schedule<'_>,
) -> ! {
    let mut pacing = FramePacer::new(Instant::now());
    let mut load_window = LoadWindow::new();
    let mut first_frame_reported = false;
    loop {
        take_media_wake(media_wake, &mut renderers);
        let frame_start = Instant::now();
        let wall_ms = frame_start.as_millis() as u32;
        let layout = renderers.layout();
        manager.remeasure(&layout);
        schedule.process_intents(bus, manager, &layout);
        schedule.tick(manager, wall_ms);
        remote.sync_topology(*manager.topology());
        sync_remote_display(remote, manager);
        // The voice codec runs from this loop, so a page streaming the microphone must keep
        // it awake: parking would leave its 512 ms lane to the next unrelated event.
        let streaming = media::wanted() & (media::WANT_MIC | media::WANT_RECORDING) != 0;
        let speaking = voice.pending() || speaker.is_some_and(playback::output_active);
        let recording_playback = manager.state_ref().recording.playing.is_some();
        let local_recording = manager.state_ref().audio.phase == AudioPhase::Recording;
        let waveform_live =
            manager.state_ref().status.mic_live() || manager.state_ref().status.speaker_live();
        let active = renderers.tick(
            manager.state_ref(),
            &manager.services().snapshot(manager.state_ref().page()),
            manager.demand(),
            pacing.frame_ms(),
        ) || manager.notice_active()
            || streaming
            || speaking
            || recording_playback
            || local_recording
            || waveform_live;
        renderers.flush().await;
        if !first_frame_reported {
            first_frame_reported = true;
            readiness.note_frame();
        }
        let frame_end = Instant::now();
        if let Some(percent) = load_window.observe(
            frame_end.as_micros(),
            frame_end.saturating_duration_since(frame_start).as_micros(),
        ) {
            manager.observe_cpu_load(percent);
        }
        match pacing.end_frame(active, frame_end) {
            Wait::Until(deadline) => Timer::at(deadline).await,
            Wait::Park => {
                let now_ms = frame_end.as_millis() as u32;
                let deadline = manager.status_wake_ms(now_ms);
                select6(
                    bus.ready_to_receive(),
                    capture.ready(),
                    scan.ready(),
                    http.ready(),
                    media_wake.wait(),
                    async {
                        match deadline {
                            Some(deadline) => {
                                let wait = deadline.wrapping_sub(now_ms) as u64;
                                Timer::after(Duration::from_millis(wait)).await;
                            }
                            None => core::future::pending().await,
                        }
                    },
                )
                .await;
                // The wake may have been a media request that no appearance carried; every
                // renderer gets one step to answer it.
                renderers.wake();
                pacing.reanchor(Instant::now());
            }
        }
    }
}

/// Restores `Sync` once the hub reports that the last active remote view detached.
fn sync_remote_display(remote: &RemoteHub, manager: &mut DeviceManager) {
    if remote.take_remote_idle() {
        manager.apply_business(BusinessIntent::Display(DisplayIntent::RemoteIdle));
    }
}

/// A media wake can arrive while the loop never parks, e.g. a lamp breathing keeps the frame
/// clock active and a scene attach would otherwise never reach its renderer's `step`.
fn take_media_wake(media_wake: &MediaWake, renderers: &mut RenderSet) {
    if media_wake.try_take().is_some() {
        renderers.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Renderer;
    use crate::shared::snapshot::PageSnapshot;
    use alloc::rc::Rc;
    use core::cell::Cell;
    use iot_core::demand::EffectiveDemand;
    use iot_core::ui::Layout;

    struct Stepper {
        steps: Rc<Cell<u32>>,
    }

    impl Renderer for Stepper {
        fn topics(&self) -> &[crate::render::Topic] {
            &[]
        }

        fn on_appearance(
            &mut self,
            _appearance: crate::render::Appearance<'_>,
            _now_ms: u32,
        ) -> crate::render::Drive {
            crate::render::Drive::Idle
        }

        fn step(&mut self, _now_ms: u32) -> crate::render::Drive {
            self.steps.set(self.steps.get() + 1);
            crate::render::Drive::Idle
        }

        fn layout(&self) -> Option<Layout> {
            None
        }
    }

    #[test]
    fn a_media_wake_reaches_the_renderer_while_the_loop_is_not_parked() {
        let media_wake = MediaWake::new();
        let steps = Rc::new(Cell::new(0));
        let mut renderers = RenderSet::new();
        renderers.register(
            Box::new(Stepper {
                steps: Rc::clone(&steps),
            }),
            0,
        );
        let state = DeviceManager::new().state();
        let pages = PageSnapshot::default();
        let demand = EffectiveDemand::default();
        renderers.tick(&state, &pages, &demand, 0);
        assert_eq!(steps.get(), 0);

        media_wake.signal(());
        take_media_wake(&media_wake, &mut renderers);
        renderers.tick(&state, &pages, &demand, 20);
        assert_eq!(steps.get(), 1);
    }
}
