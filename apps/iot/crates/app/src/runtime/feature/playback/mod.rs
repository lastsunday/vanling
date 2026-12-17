//! Playback task: the one place a sound actually happens.

pub mod sounds;

use crate::runtime::feature::input::IntentBus;
use crate::runtime::workers::{self, FeedWake};
use crate::shared::intent::{BusinessIntent, Intent, PlaybackAction};
use crate::state::PlaybackCommand;
use alloc::boxed::Box;
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use embassy_futures::join::join;
use embassy_futures::select::select3;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Instant, Timer};
use iot_core::drivers::mixer::{MixHandle, Mixer};
use iot_core::drivers::playback::{
    FEED_MS, Recovery, SampleSource, Sound, Speaker, SpeakerFault, SpeakerOp,
};

const CADENCE_REPORT_MS: u64 = 2_000;
/// The codec starts at 60 %; the state mirrors the last value the speaker accepted.
const DEFAULT_VOLUME: u8 = 60;

pub(crate) const FEED_LATE_MS: u64 = 20;

#[derive(Default)]
struct FeedStats {
    feeds: AtomicU32,
    worst_gap_ms: AtomicU32,
    late_gaps: AtomicU32,
    worst_work_us: AtomicU32,
}

/// The driver plus what the two sides need to agree on without a lock: whether a sound is
/// still on the ring, whether the feed side has drained one, and how the ring has been kept.
pub struct Output {
    pub(crate) speaker: RefCell<Box<dyn Speaker>>,
    mixer: &'static Mixer,
    attached: Cell<bool>,
    stats: FeedStats,
    pub(crate) done: AtomicBool,
    /// Whether the control side believes a sound is on the ring. The feed side reads this
    /// to decide whether a drained ring means a sound ended or just idle silence.
    sounding: AtomicBool,
    /// Last level the speaker accepted, so the page slider follows the device.
    volume: AtomicU8,
}

struct MixSource(&'static Mixer);

impl SampleSource for MixSource {
    fn fill(&mut self, out: &mut [i16]) -> usize {
        self.0.fill(out)
    }

    fn done(&self) -> bool {
        self.0.done()
    }

    fn persistent(&self) -> bool {
        true
    }
}

impl Output {
    fn new(speaker: Box<dyn Speaker>) -> Self {
        let mixer = Box::leak(Box::new(Mixer::new()));
        Self {
            speaker: RefCell::new(speaker),
            mixer,
            attached: Cell::new(false),
            stats: FeedStats::default(),
            done: AtomicBool::new(false),
            sounding: AtomicBool::new(false),
            volume: AtomicU8::new(DEFAULT_VOLUME),
        }
    }

    fn attach(&self) -> Result<(), SpeakerFault> {
        if self.attached.get() {
            return Ok(());
        }
        self.speaker
            .borrow_mut()
            .play(Box::new(MixSource(self.mixer)))?;
        self.attached.set(true);
        Ok(())
    }

    fn activate(&self) -> Result<(), SpeakerFault> {
        self.attach()?;
        self.done.store(false, Ordering::Relaxed);
        self.sounding.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn start_source(&self, source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
        let Some(slot) = self.mixer.add_source(source) else {
            return Err(SpeakerFault::new(
                SpeakerOp::Play,
                "every source slot is already sounding",
            ));
        };
        if let Err(error) = self.activate() {
            self.mixer.remove_source(slot);
            return Err(error);
        }
        Ok(())
    }
}

pub type Shared = Mutex<CriticalSectionRawMutex, Output>;

pub fn share(speaker: Box<dyn Speaker>) -> &'static Shared {
    &*Box::leak(Box::new(Mutex::new(Output::new(speaker))))
}

pub(crate) fn take_stats(shared: &Shared) -> (u32, u32, u32, u32) {
    shared.lock(|shared| {
        (
            shared.stats.feeds.swap(0, Ordering::Relaxed),
            shared.stats.worst_gap_ms.swap(0, Ordering::Relaxed),
            shared.stats.late_gaps.swap(0, Ordering::Relaxed),
            shared.stats.worst_work_us.swap(0, Ordering::Relaxed),
        )
    })
}

/// Starts a sound. A page's tone must not cut a live call: it enters a cue slot and is
/// mixed on top. Parsing and allocating stay outside the lock the feed interrupt takes.
pub fn start(shared: &'static Shared, sound: Sound) -> Result<(), SpeakerFault> {
    let source = sounds::source_of(sound)?;
    shared.lock(|output| output.start_source(source))
}

/// Adds a caller-built one-shot source, for probes and generated sounds.
#[cfg_attr(not(feature = "lckfb-szpi-esp32s3"), allow(dead_code))]
pub fn start_source(
    shared: &'static Shared,
    source: Box<dyn SampleSource>,
) -> Result<(), SpeakerFault> {
    shared.lock(|output| output.start_source(source))
}

/// Opens the live and file channels a control session owns.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn open_channels(shared: &Shared) -> Option<(MixHandle, MixHandle)> {
    shared.lock(|output| {
        let live = output.mixer.open()?;
        match output.mixer.open() {
            Some(file) => Some((live, file)),
            None => {
                output.mixer.close(live);
                None
            }
        }
    })
}

#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn close_channel(shared: &Shared, handle: MixHandle) {
    shared.lock(|output| output.mixer.close(handle));
}

/// Input samples consumed across all channels, for the wire-rate query.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn samples_taken(shared: &Shared) -> u32 {
    shared.lock(|output| output.mixer.taken())
}

/// PCM pushes the stream rings refused because they were full.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn mixer_rejected(shared: &Shared) -> u32 {
    shared.lock(|output| output.mixer.rejected())
}

/// Whether the attached mixer still has samples or a fade to output.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn output_active(shared: &Shared) -> bool {
    shared.lock(|output| output.attached.get() && !output.mixer.done())
}

/// Attaches the persistent mixer and marks a stream active when it has PCM to play.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn ensure_attached(shared: &'static Shared) -> Result<(), SpeakerFault> {
    shared.lock(|output| output.activate())
}

/// Sets the speaker level from the page, `0..=100`.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn set_volume(shared: &Shared, percent: u8) -> Result<(), SpeakerFault> {
    shared.lock(|output| {
        output.speaker.borrow_mut().set_volume(percent)?;
        output.volume.store(percent, Ordering::Relaxed);
        Ok(())
    })
}

/// The last level the speaker accepted, `0..=100`.
pub fn volume(shared: &Shared) -> u8 {
    shared.lock(|output| output.volume.load(Ordering::Relaxed))
}

/// Records one feed's outcome and answers whether the control side must be woken. Only an
/// edge does: idle silence returns `still == false` on every feed, and waking on that would
/// put the old 5 ms poll straight back.
fn feed_edge(output: &Output, still: bool, needs_recovery: bool) -> bool {
    let ended = !still
        && output.sounding.load(Ordering::Relaxed)
        && !output.done.swap(true, Ordering::Relaxed);
    ended || needs_recovery
}

/// Drives the ring: one feed every `FEED_MS`, and nothing else. A wake is signalled after the
/// speaker lock is released, so the control side never contends for it.
pub async fn feed_loop(shared: &'static Shared, feed_wake: &'static FeedWake) -> ! {
    let mut next_feed: Instant = Instant::now();
    let mut now_ms: u64 = 0;
    let mut last_arrival = Instant::now();
    loop {
        let arrived = Instant::now();
        let gap_ms = arrived.saturating_duration_since(last_arrival).as_millis() as u32;
        last_arrival = arrived;
        let mut wake = false;
        shared.lock(|shared| {
            let still = shared.speaker.borrow_mut().feed(now_ms);
            let needs_recovery = shared.speaker.borrow().needs_recovery();
            wake = feed_edge(shared, still, needs_recovery);
            shared.stats.feeds.fetch_add(1, Ordering::Relaxed);
            shared
                .stats
                .worst_gap_ms
                .fetch_max(gap_ms, Ordering::Relaxed);
            if u64::from(gap_ms) > FEED_LATE_MS {
                shared.stats.late_gaps.fetch_add(1, Ordering::Relaxed);
            }
            shared.stats.worst_work_us.fetch_max(
                Instant::now()
                    .saturating_duration_since(arrived)
                    .as_micros() as u32,
                Ordering::Relaxed,
            );
        });
        if wake {
            feed_wake.signal(());
        }
        next_feed += Duration::from_millis(FEED_MS.into());
        now_ms = now_ms.wrapping_add(FEED_MS.into());
        Timer::at(next_feed).await;
    }
}

/// The feed loop as a task: it must run on an executor that preempts the cooperative one.
#[embassy_executor::task]
pub async fn feed_task(shared: &'static Shared, feed_wake: &'static FeedWake) {
    feed_loop(shared, feed_wake).await
}

/// No speaker: nothing to play or feed. A joined future that never resolves keeps the tasks
/// beside it running.
async fn silent() -> ! {
    match core::future::pending::<core::convert::Infallible>().await {}
}

/// Owns the playback-side task topology: who feeds the ring, and on which executor.
pub async fn playback_tasks(
    shared: Option<&'static Shared>,
    feed: crate::Feed,
    playback: &'static workers::Playback,
    intent_bus: &'static IntentBus,
    feed_wake: &'static FeedWake,
) -> ! {
    let Some(shared) = shared else { silent().await };
    match feed {
        crate::Feed::Interrupt(spawner) => {
            // Spawned, not joined: joining a future on the executor this one does not run
            // waits for ever.
            spawner.spawn(
                feed_task(shared, feed_wake)
                    .expect("the feed executor has room for the one task on it"),
            );
            control_loop(shared, playback, intent_bus, feed_wake).await
        }
        crate::Feed::Inline => {
            match join(
                control_loop(shared, playback, intent_bus, feed_wake),
                feed_loop(shared, feed_wake),
            )
            .await {}
        }
    }
}

pub async fn control_loop(
    shared: &'static Shared,
    playback: &'static workers::Playback,
    intent_bus: &'static IntentBus,
    feed_wake: &'static FeedWake,
) -> ! {
    match shared.lock(|s| s.speaker.borrow().fault()) {
        Some(reason) => report(intent_bus, PlaybackAction::Refused(reason)).await,
        None => report(intent_bus, PlaybackAction::Ready).await,
    }
    let mut last_report = Instant::now();
    loop {
        while let Ok(command) = playback.to.try_receive() {
            match command {
                PlaybackCommand::Play(sound) => {
                    log::info!("[PLAY] {sound:?}");
                    match start(shared, sound) {
                        Ok(()) => report(intent_bus, PlaybackAction::Started).await,
                        Err(error) => {
                            log::error!("[PLAY] {sound:?} refused: {error}");
                            report(intent_bus, PlaybackAction::Refused(error.reason)).await;
                        }
                    }
                }
                PlaybackCommand::SetMuted(muted) => {
                    log::info!("[PLAY] mute {}", u8::from(muted));
                    // The codec and the DMA live in one object, so this cannot leave the
                    // lock; it must stay one bounded register write, with no log or alloc.
                    if let Err(error) = shared.lock(|s| s.speaker.borrow_mut().set_muted(muted)) {
                        log::error!("[PLAY] mute refused: {error}");
                        report(intent_bus, PlaybackAction::Refused(error.reason)).await;
                    }
                }
            }
        }
        if shared.lock(|s| {
            s.done.swap(false, Ordering::Relaxed) && s.sounding.swap(false, Ordering::Relaxed)
        }) {
            finished(intent_bus).await;
        }
        if let Some(recovery) = shared.lock(|s| s.speaker.borrow_mut().recover()) {
            report_recovery("PLAY", &recovery);
        }
        // Millihertz keeps the division in integers. `feeds` counts this window alone; a
        // running total would drift and report an unreachable rate.
        let now = Instant::now();
        let window_ms = now.saturating_duration_since(last_report).as_millis();
        if window_ms >= CADENCE_REPORT_MS {
            let (feeds, worst_gap_ms, late_gaps, worst_work_us) = take_stats(shared);
            let expected = (window_ms / u64::from(FEED_MS)).max(1) as u32;
            let percent = u64::from(feeds) * 100 / u64::from(expected);
            let late = late_gaps > 0 || percent < 95;
            log::log!(
                if late {
                    log::Level::Warn
                } else {
                    log::Level::Debug
                },
                "[PLAY] cadence {feeds} feeds in {window_ms} ms ({percent}% of nominal), \
                 {late_gaps} gaps over {} ms, worst gap {worst_gap_ms} ms, worst work {worst_work_us} us",
                FEED_LATE_MS,
            );
            last_report = now;
        }
        let deadline = last_report + Duration::from_millis(CADENCE_REPORT_MS);
        select3(
            playback.to.ready_to_receive(),
            feed_wake.wait(),
            Timer::at(deadline),
        )
        .await;
    }
}

/// Reports one recovery outcome under the caller's tag. The product and the bench probe ask
/// the driver the same question, so they must read the answer the same way.
pub fn report_recovery(tag: &str, recovery: &Recovery) {
    if recovery.repaired {
        log::info!(
            "[{tag}] recovered the outgoing DMA ({}), ring dry after {} ms idle, {} of {} bytes free, sound was {}",
            recovery.restarts,
            recovery.runway_ms,
            recovery.free_bytes,
            recovery.ring_bytes,
            if recovery.playing { "playing" } else { "idle" },
        );
    } else {
        log::error!(
            "[{tag}] the outgoing DMA refused the rebuild, {} of {} bytes free, sound was {}",
            recovery.free_bytes,
            recovery.ring_bytes,
            if recovery.playing { "playing" } else { "idle" },
        );
    }
}

async fn finished(intent_bus: &'static IntentBus) {
    report(intent_bus, PlaybackAction::Finished).await;
}

async fn report(intent_bus: &'static IntentBus, action: PlaybackAction) {
    intent_bus
        .send(Intent::Business(BusinessIntent::Playback(action)))
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Silent;

    impl Speaker for Silent {
        fn play(&mut self, _source: Box<dyn SampleSource>) -> Result<(), SpeakerFault> {
            Ok(())
        }

        fn set_muted(&mut self, _muted: bool) -> Result<(), SpeakerFault> {
            Ok(())
        }

        fn feed(&mut self, _now_ms: u64) -> bool {
            false
        }

        fn recover(&mut self) -> Option<iot_core::drivers::playback::Recovery> {
            None
        }
    }

    #[test]
    fn idle_silence_wakes_nobody_but_one_ended_sound_wakes_once() {
        let output = Output::new(Box::new(Silent));

        assert!(
            !feed_edge(&output, false, false),
            "an idle silent ring woke the control side on every feed"
        );

        output.sounding.store(true, Ordering::Relaxed);
        assert!(
            feed_edge(&output, false, false),
            "the feed that ended a sound did not wake the control side"
        );
        assert!(
            !feed_edge(&output, false, false),
            "the same ended sound woke the control side twice"
        );
    }

    #[test]
    fn a_volume_change_is_remembered_for_the_page() {
        let shared = share(Box::new(Silent));
        assert_eq!(volume(shared), 60);
        assert_eq!(set_volume(shared, 35), Ok(()));
        assert_eq!(volume(shared), 35);
    }

    #[test]
    fn a_recorded_drain_wakes_the_control_side_even_when_nothing_sounds() {
        let output = Output::new(Box::new(Silent));

        assert!(
            feed_edge(&output, true, true),
            "a drain waiting to be repaired did not wake the control side"
        );
    }

    #[test]
    fn a_stream_attachment_marks_the_bus_active() {
        let shared = share(Box::new(Silent));
        let (_live, _file) = open_channels(shared).expect("two channels");
        assert_eq!(ensure_attached(shared), Ok(()));
        shared.lock(|output| {
            assert!(output.sounding.load(Ordering::Relaxed));
            assert!(!output.done.load(Ordering::Relaxed));
        });
    }

    #[test]
    fn a_channel_gets_its_own_ring_and_releases_it() {
        let shared = share(Box::new(Silent));
        let (live, file) = open_channels(shared).expect("two channels");
        while open_channels(shared).is_some() {}
        close_channel(shared, live);
        close_channel(shared, file);
        assert!(open_channels(shared).is_some(), "closed slots are reusable");
    }

    #[test]
    fn a_capture_window_costs_one_slot_beside_the_ring() {
        use crate::runtime::feature::input::INTENT_SLOTS;
        use crate::runtime::workers::CaptureWindow;
        use crate::shared::intent::Intent;
        use iot_core::drivers::audio::AudioSample;

        let ring = core::mem::size_of::<Intent>() * INTENT_SLOTS;
        let window = core::mem::size_of::<AudioSample>();
        assert!(
            ring < window,
            "a capture window is sizing the intent ring again: {ring} B of ring against a \
             {window} B window"
        );
        assert!(
            core::mem::size_of::<CaptureWindow>() < 2 * window,
            "the capture window holds one window, not a queue of them"
        );
    }
}
