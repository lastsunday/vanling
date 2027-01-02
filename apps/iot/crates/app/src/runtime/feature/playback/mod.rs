//! Playback task: the one place a sound actually happens.

pub mod sounds;

use crate::Feed;
use crate::runtime::feature::input::IntentBus;
use crate::runtime::workers::{self, FeedWake};
use crate::shared::intent::{BusinessIntent, Intent, PlaybackAction};
use crate::shared::model::DEFAULT_VOLUME;
use crate::state::PlaybackCommand;
use alloc::boxed::Box;
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use embassy_futures::join::join;
use embassy_futures::select::select3;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Instant, Timer};
use iot_core::drivers::mixer::{MixHandle, Mixer, PLAYBACK_PEAK_COLUMNS};
use iot_core::drivers::playback::{
    FEED_MS, Recovery, SampleSource, Sound, Speaker, SpeakerFault, SpeakerOp,
};

const CADENCE_REPORT_MS: u64 = 2_000;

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
    /// One-shot cues finish while streams keep the ring sounding, so their completion has
    /// its own lifecycle instead of riding `sounding`.
    cue_started: AtomicBool,
    cue_done: AtomicBool,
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
            cue_started: AtomicBool::new(false),
            cue_done: AtomicBool::new(false),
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
        self.cue_started.store(true, Ordering::Relaxed);
        self.cue_done.store(false, Ordering::Relaxed);
        Ok(())
    }

    /// Consumes both completion edges; a cue ending beside a stream reports once and leaves
    /// the stream active.
    fn take_finished(&self) -> bool {
        let cue = self.cue_done.swap(false, Ordering::Relaxed);
        if cue {
            self.cue_started.store(false, Ordering::Relaxed);
        }
        let stream = self.done.swap(false, Ordering::Relaxed)
            && self.sounding.swap(false, Ordering::Relaxed);
        cue || stream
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

/// Opens and attaches one channel for saved-recording playback.
pub fn open_playback_channel(shared: &'static Shared) -> Result<MixHandle, SpeakerFault> {
    shared.lock(|output| {
        let Some(handle) = output.mixer.open() else {
            return Err(SpeakerFault::new(
                SpeakerOp::Play,
                "every source slot is already sounding",
            ));
        };
        if let Err(error) = output.activate() {
            output.mixer.close(handle);
            return Err(error);
        }
        Ok(handle)
    })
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

/// Sets how many queued samples a channel needs before it starts playing.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn set_start_pending(shared: &Shared, handle: MixHandle, samples: usize) {
    shared.lock(|output| output.mixer.set_start_pending(handle, samples));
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

/// Mid-stream PCM gaps that resumed with new input, across every stream.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn pcm_underruns(shared: &Shared) -> u32 {
    shared.lock(|output| output.mixer.underruns())
}

/// Missing 16 kHz input across those mid-stream PCM gaps.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub fn pcm_underrun_ms(shared: &Shared) -> u32 {
    shared.lock(|output| output.mixer.underrun_samples() / 16)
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
    let percent = percent.min(100);
    shared.lock(|output| {
        output.speaker.borrow_mut().set_volume(percent)?;
        output.volume.store(percent, Ordering::Relaxed);
        Ok(())
    })
}

/// The last level the speaker accepted, `0..=100`; the tests read it through the lock.
#[cfg(test)]
pub fn volume(shared: &Shared) -> u8 {
    shared.lock(|output| output.volume.load(Ordering::Relaxed))
}

/// The newest output peaks, oldest first, for the footer's playback waveform.
pub fn peaks(shared: &Shared) -> [u8; PLAYBACK_PEAK_COLUMNS] {
    shared.lock(|output| output.mixer.peaks())
}

/// Records one feed's outcome and answers whether the control side must be woken. Only an
/// edge does: idle silence returns `still == false` on every feed, and waking on that would
/// put the old 5 ms poll straight back.
fn feed_edge(output: &Output, still: bool, needs_recovery: bool) -> bool {
    let cue_ended = output.cue_started.load(Ordering::Relaxed)
        && !output.mixer.has_sources()
        && !output.cue_done.swap(true, Ordering::Relaxed);
    let ended = !still
        && output.sounding.load(Ordering::Relaxed)
        && !output.done.swap(true, Ordering::Relaxed);
    cue_ended || ended || needs_recovery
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
    feed: Feed,
    playback: &'static workers::Playback,
    intent_bus: &'static IntentBus,
    feed_wake: &'static FeedWake,
) -> ! {
    let Some(shared) = shared else { silent().await };
    match feed {
        Feed::Interrupt(spawner) => {
            // Spawned, not joined: joining a future on the executor this one does not run
            // waits for ever.
            spawner.spawn(
                feed_task(shared, feed_wake)
                    .expect("the feed executor has room for the one task on it"),
            );
            control_loop(shared, playback, intent_bus, feed_wake).await
        }
        Feed::Inline => {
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
    let mut last_underruns = shared.lock(|s| s.mixer.underruns());
    let mut last_underrun_samples = shared.lock(|s| s.mixer.underrun_samples());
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
                PlaybackCommand::SetVolume(percent) => {
                    log::info!("[PLAY] volume {percent}%");
                    match set_volume(shared, percent) {
                        Ok(()) => {
                            report(intent_bus, PlaybackAction::Volume(percent.min(100))).await;
                        }
                        Err(error) => {
                            log::error!("[PLAY] volume refused: {error}");
                            report(intent_bus, PlaybackAction::Refused(error.reason)).await;
                        }
                    }
                }
            }
        }
        if shared.lock(|s| s.take_finished()) {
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
            let (underruns, underrun_samples) =
                shared.lock(|s| (s.mixer.underruns(), s.mixer.underrun_samples()));
            let new_underruns = underruns.wrapping_sub(last_underruns);
            let new_underrun_ms = underrun_samples.wrapping_sub(last_underrun_samples) / 16;
            last_underruns = underruns;
            last_underrun_samples = underrun_samples;
            let expected = (window_ms / u64::from(FEED_MS)).max(1) as u32;
            let percent = u64::from(feeds) * 100 / u64::from(expected);
            let late = late_gaps > 0 || new_underruns > 0 || percent < 95;
            log::log!(
                if late {
                    log::Level::Warn
                } else {
                    log::Level::Debug
                },
                "[PLAY] cadence {feeds} feeds in {window_ms} ms ({percent}% of nominal), \
                 {late_gaps} gaps over {} ms, worst gap {worst_gap_ms} ms, worst work {worst_work_us} us, \
                 PCM underruns {new_underruns} ({new_underrun_ms} ms)",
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
mod tests;
