use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::runtime::workers::Input;
use crate::shared::intent::{BusinessIntent, Intent, NavigationIntent, recognize};
use crate::shared::ui::interaction::recognize::TouchGestures;
use crate::state::PageId;
use core::sync::atomic::{AtomicU32, Ordering};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::{Channel, ReceiveReadyFuture, TryReceiveError};
use embassy_time::{Duration, Instant, Ticker};
use iot_core::demand::{EffectiveDemand, MAX_SINGLE_HOLD_MS, PollPlan, plan_poll};
#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
use iot_core::drivers::input::ButtonRecognizer;
#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
use iot_core::drivers::input::remote::RemoteArbiter;
use iot_core::drivers::input::{EventAggregator, INPUT_BASE_MS, InputEvent, PollEntry};
#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
use iot_core::ui::MAX_SCREENS;

use iot_core::config::{Configuration, Configurator, Unreachable};

pub const INTENT_SLOTS: usize = 8;

/// Most events one source can resolve from one sample: the event the poll returns plus the
/// four the aggregator may still hold.
const EVENT_BATCH: usize = 5;

/// The ring between the workers and the coordinator, and the count of what it refused: a full
/// ring cannot refuse silently, and a test sees only the drops it caused.
pub struct IntentBus {
    ring: Channel<CriticalSectionRawMutex, Intent, INTENT_SLOTS>,
    /// Refused intents since boot, saturating at [`u32::MAX`].
    dropped: AtomicU32,
}

/// The ring had no room; the intent is the ring's own copy, so the answer names only the
/// refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

impl IntentBus {
    pub const fn new() -> Self {
        Self {
            ring: Channel::new(),
            dropped: AtomicU32::new(0),
        }
    }

    /// Queues one intent, waiting for room: the one copy a retry cannot replace.
    pub async fn send(&self, intent: Intent) {
        self.ring.send(intent).await;
    }

    /// Queues one intent if there is room, counting the refusal when there is not. The dropped
    /// intent is the ring's own copy, so the answer says only whether it fit.
    pub fn try_send(&self, intent: Intent) -> Result<(), Full> {
        let queued = self.ring.try_send(intent);
        if queued.is_err() {
            let _ = self
                .dropped
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                    (count < u32::MAX).then(|| count + 1)
                });
        }
        queued.map_err(|_| Full)
    }

    pub fn try_receive(&self) -> Result<Intent, TryReceiveError> {
        self.ring.try_receive()
    }

    /// Resolves when an intent is waiting.
    pub fn ready_to_receive(
        &self,
    ) -> ReceiveReadyFuture<'_, CriticalSectionRawMutex, Intent, INTENT_SLOTS> {
        self.ring.ready_to_receive()
    }

    /// How many intents this ring refused since boot.
    pub fn dropped_count(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed)
    }
}

impl Default for IntentBus {
    fn default() -> Self {
        Self::new()
    }
}

const HOLD_REPORT_MS: u64 = 5_000;

/// How long the boot transient stays up, read from its route so the timer and the page cannot
/// disagree. A splash that stops being transient fails the build here rather than hanging.
const SPLASH_TIMEOUT_MS: u64 = PageId::Splash
    .timeout_ms()
    .expect("the splash route is a transient with a lifetime");

/// The lock-side half of a tick: reads the demand and works out what each source should do.
/// It touches no driver, logs nothing, and allocates nothing — the feed interrupt takes the
/// same lock, so anything slow here delays the ring.
fn decide(
    sources: &[PollEntry],
    demand: &EffectiveDemand,
    configurator: &Configurator,
    plans: &mut Vec<PollPlan>,
) -> Result<Configuration, Unreachable> {
    let configuration = configurator.configuration_for(demand);
    plans.clear();
    plans.extend(sources.iter().map(|entry| {
        plan_poll(
            entry.key(),
            demand,
            entry.board_cadence_ms(),
            entry.accepts_slower_poll(),
        )
    }));
    configuration
}

/// Carries a decision to the drivers: the I2C configuration, the schedule bookkeeping, and
/// the one log line a change is worth. This runs outside the lock.
fn apply_decision(
    sources: &mut [PollEntry],
    decision: Result<Configuration, Unreachable>,
    plans: &[PollPlan],
    now_ms: u64,
) -> bool {
    debug_assert_eq!(
        plans.len(),
        sources.len(),
        "a plan per source, no more, no less"
    );
    let configuration = match decision {
        Ok(configuration) => configuration,
        Err(refusal) => {
            log::warn!(
                "[CONFIG] {refusal} on {}, so the part stays where it is",
                refusal.key
            );
            Configuration::default()
        }
    };
    for entry in sources.iter_mut() {
        let _ = entry.configure_for(configuration.for_kind(entry.key().kind()));
    }
    let mut moved = false;
    for (entry, plan) in sources.iter_mut().zip(plans.iter().copied()) {
        let before = (entry.is_active(), entry.cadence_ms());
        entry.set_collecting(now_ms, plan.active);
        entry.set_active(plan.active);
        entry.set_cadence_ms(plan.cadence_ms);
        moved |= (entry.is_active(), entry.cadence_ms()) != before;
    }
    if moved {
        use core::fmt::Write;
        let mut report = String::new();
        for (index, entry) in sources.iter().enumerate() {
            let separator = if index == 0 { "" } else { ", " };
            let name = entry.name();
            if entry.is_active() {
                let _ = write!(report, "{separator}{name} on {} ms", entry.cadence_ms());
            } else {
                let _ = write!(report, "{separator}{name} off");
            }
        }
        let motion_config = match configuration.motion {
            Some(config) => format!("{config:?}"),
            None => String::from("none"),
        };
        log::info!("[DEMAND] schedule: {report} | motion config {motion_config}");
    }
    moved
}

#[cfg(test)]
fn apply(
    sources: &mut [PollEntry],
    demand: &EffectiveDemand,
    configurator: &Configurator,
    now_ms: u64,
) -> bool {
    let mut plans = Vec::with_capacity(sources.len());
    let decision = decide(sources, demand, configurator, &mut plans);
    apply_decision(sources, decision, &plans, now_ms)
}

/// Drains every input source at the shared base tick and forwards recognized operations.
#[cfg_attr(
    not(any(
        feature = "remote-mirror",
        feature = "remote-semantic",
        feature = "remote-scene"
    )),
    allow(unused_variables)
)]
pub async fn input_task(
    intent_bus: &'static IntentBus,
    mut sources: Vec<PollEntry>,
    configurator: &Configurator,
    input: Input<'_>,
    second_core_peak: fn() -> Option<(usize, usize)>,
    remote: &'static crate::runtime::feature::remote::hub::RemoteHub,
) -> ! {
    let mut ticker = Ticker::every(Duration::from_millis(INPUT_BASE_MS));
    let mut now_ms: u64 = 0;
    let mut worst_us = alloc::vec![0u64; sources.len()];
    let mut polled = alloc::vec![false; sources.len()];
    let mut window_hold_us: u64 = 0;
    let mut window_worst_hold_ms: u64 = 0;
    let mut window_ticks: u32 = 0;
    let mut window_base_dropped = intent_bus.dropped_count();
    let mut last_report = Instant::now();
    let mut stack_peak = 0usize;
    let mut splash_open = true;
    let mut plans: Vec<PollPlan> = Vec::with_capacity(sources.len());
    // Recognition belongs to the product, not the board: the driver hands over contacts and the
    // one box that turns them into taps, drags and swipes lives here. Boxed once so the input
    // future does not carry it on the executor's stack.
    let mut gestures = alloc::boxed::Box::new(TouchGestures::new());
    #[cfg(any(
        feature = "remote-mirror",
        feature = "remote-semantic",
        feature = "remote-scene"
    ))]
    let mut remote_arbiters: [Option<RemoteArbiter>; MAX_SCREENS] = [None; MAX_SCREENS];
    #[cfg(any(
        feature = "remote-mirror",
        feature = "remote-semantic",
        feature = "remote-scene"
    ))]
    let mut remote_buttons: Vec<RemoteButtonState> = Vec::new();
    loop {
        ticker.next().await;
        now_ms = now_ms.wrapping_add(INPUT_BASE_MS);
        let loop_start = Instant::now();
        let decision = input
            .to
            .lock(|current| decide(&sources, &current.get(), configurator, &mut plans));
        apply_decision(&mut sources, decision, &plans, now_ms);
        for (index, entry) in sources.iter_mut().enumerate() {
            if !entry.is_active() || entry.next_at_ms() > now_ms {
                continue;
            }
            let poll_start = Instant::now();
            // One sample can resolve more than one gesture: two fingers move together, so
            // both drags belong to this tick rather than to the next one.
            let mut batch = [None; EVENT_BATCH];
            let mut len = 0;
            entry.poll_all(now_ms, &mut |event| {
                if let Some(slot) = batch.get_mut(len) {
                    *slot = Some(event);
                    len += 1;
                }
            });
            for event in batch.into_iter().flatten() {
                #[cfg(any(
                    feature = "remote-mirror",
                    feature = "remote-semantic",
                    feature = "remote-scene"
                ))]
                for arbiter in remote_arbiters.iter_mut().flatten() {
                    if let Some(cancel) = arbiter.note_physical(&event) {
                        dispatch_input(&mut gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms)
                            .await;
                    }
                }
                let mut resolved = [None; EVENT_BATCH];
                let mut len = 0;
                resolve(&mut gestures, event, now_ms, &mut |event| {
                    if let Some(slot) = resolved.get_mut(len) {
                        *slot = Some(event);
                        len += 1;
                    }
                });
                for event in resolved.into_iter().flatten() {
                    let intent = Intent::Input(recognize(event, entry.source_id()));
                    // A press or a lift is a transition the page cannot reconstruct from a
                    // later sample, so it waits for room; a drag or a raw sample is superseded
                    // by the next poll and may be refused.
                    if event.is_lifecycle() {
                        intent_bus.send(intent).await;
                    } else {
                        let _ = intent_bus.try_send(intent);
                    }
                }
            }
            entry.advance_past(now_ms);
            let took_us = poll_start.elapsed().as_micros();
            if let Some(slot) = worst_us.get_mut(index) {
                *slot = (*slot).max(took_us);
            }
            if let Some(seen) = polled.get_mut(index) {
                *seen = true;
            }
        }
        #[cfg(any(
            feature = "remote-mirror",
            feature = "remote-semantic",
            feature = "remote-scene"
        ))]
        {
            let remote_hub = remote;
            let mut physical_buttons = 0u64;
            for entry in sources.iter() {
                if let Some(info) = entry.button_info()
                    && entry.held()
                    && info.id < 64
                {
                    physical_buttons |= 1u64 << info.id;
                }
            }
            if remote_hub.take_remote_cancel() {
                for arbiter in remote_arbiters.iter_mut().flatten() {
                    let mask = arbiter.release_buttons();
                    if mask != 0 {
                        cancel_remote_buttons(&mut remote_buttons, arbiter.screen_id(), mask);
                    }
                    if let Some(cancel) = arbiter.release_all() {
                        dispatch_input(&mut gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms)
                            .await;
                    }
                }
            }
            for arbiter in remote_arbiters.iter_mut().flatten() {
                let Some(current) = remote_hub.current_generations(arbiter.screen_id()) else {
                    continue;
                };
                if !arbiter.versions_match(
                    current.screen_id,
                    current.topology_gen,
                    current.viewport_gen,
                    current.layout_gen,
                    current.state_epoch,
                ) {
                    let mask = arbiter.held_buttons();
                    if mask != 0 {
                        cancel_remote_buttons(&mut remote_buttons, arbiter.screen_id(), mask);
                    }
                }
                if let Some(cancel) = arbiter.set_versions(
                    current.screen_id,
                    current.topology_gen,
                    current.viewport_gen,
                    current.layout_gen,
                    current.state_epoch,
                ) {
                    dispatch_input(&mut gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
                }
                let mask = arbiter.note_physical_buttons(physical_buttons);
                if mask != 0 {
                    cancel_remote_buttons(&mut remote_buttons, arbiter.screen_id(), mask);
                }
            }
            while let Some(event) = remote_hub.next_semantic() {
                use crate::runtime::feature::remote::wire::InputEvent as SemanticInput;
                match event {
                    SemanticInput::Focus { tag, focused } => {
                        let op = crate::shared::intent::SemanticIntent::focus(tag, focused);
                        intent_bus.send(Intent::Semantic(op)).await;
                    }
                    SemanticInput::Ime { tag, bytes } => {
                        let op = crate::shared::intent::SemanticIntent::text(tag, &bytes);
                        intent_bus.send(Intent::Semantic(op)).await;
                    }
                    SemanticInput::Semantic(op) => {
                        intent_bus.send(Intent::Semantic(op)).await;
                    }
                    SemanticInput::Pointer(_) => {}
                    SemanticInput::Cancelled { id } => {
                        for arbiter in remote_arbiters.iter_mut().flatten() {
                            if let Some(cancel) = arbiter.release(id) {
                                dispatch_input(
                                    &mut gestures,
                                    intent_bus,
                                    REMOTE_SOURCE,
                                    cancel,
                                    now_ms,
                                )
                                .await;
                            }
                        }
                    }
                }
            }
            while let Some(remote) = remote_hub.next_remote() {
                let Some(current) = remote_hub.current_generations(remote.screen_id) else {
                    continue;
                };
                let slot = usize::from(remote.screen_id);
                let Some(arbiter) = remote_arbiters.get_mut(slot) else {
                    continue;
                };
                let arbiter = arbiter.get_or_insert_with(|| {
                    RemoteArbiter::new(
                        remote.screen_id,
                        remote.topology_gen,
                        remote.viewport_gen,
                        remote.layout_gen,
                        remote.state_epoch,
                    )
                });
                if let Some(cancel) = arbiter.set_versions(
                    current.screen_id,
                    current.topology_gen,
                    current.viewport_gen,
                    current.layout_gen,
                    current.state_epoch,
                ) {
                    dispatch_input(&mut gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
                }
                if let Some(event) = arbiter.accept(remote, now_ms) {
                    dispatch_input(&mut gestures, intent_bus, REMOTE_SOURCE, event, now_ms).await;
                }
            }
            while let Some(remote) = remote_hub.next_remote_button() {
                let Some(current) = remote_hub.current_generations(remote.screen_id) else {
                    continue;
                };
                let slot = usize::from(remote.screen_id);
                let Some(arbiter) = remote_arbiters.get_mut(slot) else {
                    continue;
                };
                let arbiter = arbiter.get_or_insert_with(|| {
                    RemoteArbiter::new(
                        remote.screen_id,
                        remote.topology_gen,
                        remote.viewport_gen,
                        remote.layout_gen,
                        remote.state_epoch,
                    )
                });
                if let Some(cancel) = arbiter.set_versions(
                    current.screen_id,
                    current.topology_gen,
                    current.viewport_gen,
                    current.layout_gen,
                    current.state_epoch,
                ) {
                    dispatch_input(&mut gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
                }
                let Some((id, pressed)) = arbiter.accept_button(remote, now_ms) else {
                    continue;
                };
                let mut batch = [None; EVENT_BATCH];
                let mut len = 0;
                let state = remote_button_state(&mut remote_buttons, remote.screen_id, id);
                if pressed {
                    state.recognizer.press(now_ms);
                } else {
                    state.recognizer.release(now_ms, &mut |event| {
                        if let Some(slot) = batch.get_mut(len) {
                            *slot = Some(event);
                            len += 1;
                        }
                    });
                }
                for event in batch.into_iter().flatten() {
                    dispatch_input(&mut gestures, intent_bus, id, event, now_ms).await;
                }
            }
            let mut button_index = 0;
            while button_index < remote_buttons.len() {
                let id = remote_buttons[button_index].id;
                let mut batch = [None; EVENT_BATCH];
                let mut len = 0;
                remote_buttons[button_index]
                    .recognizer
                    .tick(now_ms, &mut |event| {
                        if let Some(slot) = batch.get_mut(len) {
                            *slot = Some(event);
                            len += 1;
                        }
                    });
                for event in batch.into_iter().flatten() {
                    dispatch_input(&mut gestures, intent_bus, id, event, now_ms).await;
                }
                button_index += 1;
            }
        }
        if splash_open
            && now_ms >= SPLASH_TIMEOUT_MS
            && !sources.iter().any(|entry| entry.held())
            && intent_bus
                .try_send(Intent::Business(BusinessIntent::Navigation(
                    NavigationIntent::SplashOver,
                )))
                .is_ok()
        {
            splash_open = false;
        }
        let loop_hold_us = loop_start.elapsed().as_micros();
        window_hold_us += loop_hold_us;
        window_worst_hold_ms = window_worst_hold_ms.max(loop_hold_us / 1_000);
        window_ticks += 1;

        let now = Instant::now();
        let window_ms = now.saturating_duration_since(last_report).as_millis();
        if window_ms >= HOLD_REPORT_MS {
            let mut parts = String::new();
            use core::fmt::Write;
            for (entry, (seen, worst)) in sources.iter().zip(polled.iter().zip(worst_us.iter())) {
                if !seen {
                    continue;
                }
                let _ = write!(
                    parts,
                    "{}{} {} ms",
                    if parts.is_empty() { "" } else { ", " },
                    entry.name(),
                    worst / 1_000,
                );
            }
            let over_bound = window_worst_hold_ms >= u64::from(MAX_SINGLE_HOLD_MS);
            let window_dropped = intent_bus.dropped_count() - window_base_dropped;
            log::log!(
                if over_bound {
                    log::Level::Warn
                } else {
                    log::Level::Debug
                },
                "[INPUT] held the executor {} ms of {} ms over {} ticks; worst single hold {} ms (bound {} ms); worst source: {}; dropped {} intents",
                window_hold_us / 1_000,
                window_ms,
                window_ticks,
                window_worst_hold_ms,
                MAX_SINGLE_HOLD_MS,
                parts,
                window_dropped
            );
            window_hold_us = 0;
            window_worst_hold_ms = 0;
            window_ticks = 0;
            window_base_dropped = intent_bus.dropped_count();
            worst_us.fill(0);
            polled.fill(false);
            last_report = now;
            report_second_core_stack(&mut stack_peak, second_core_peak);
        }
    }
}

#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
const REMOTE_SOURCE: u8 = 0x80;

#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
struct RemoteButtonState {
    screen_id: u8,
    id: u8,
    recognizer: ButtonRecognizer,
}

#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
fn remote_button_state(
    states: &mut Vec<RemoteButtonState>,
    screen_id: u8,
    id: u8,
) -> &mut RemoteButtonState {
    if let Some(index) = states
        .iter()
        .position(|state| state.screen_id == screen_id && state.id == id)
    {
        return &mut states[index];
    }
    states.push(RemoteButtonState {
        screen_id,
        id,
        recognizer: ButtonRecognizer::new(),
    });
    let last = states.len() - 1;
    &mut states[last]
}

#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
fn cancel_remote_buttons(states: &mut [RemoteButtonState], screen_id: u8, mut mask: u64) {
    while mask != 0 {
        let id = mask.trailing_zeros() as u8;
        mask &= mask - 1;
        if let Some(state) = states
            .iter_mut()
            .find(|state| state.screen_id == screen_id && state.id == id)
        {
            state.recognizer.cancel();
        }
    }
}

/// Feeds one event (remote or synthetic cancellation) through the existing recognizer and
/// forwards its output to the intent ring unchanged.
#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
async fn dispatch_input(
    gestures: &mut TouchGestures,
    intent_bus: &'static IntentBus,
    source: u8,
    event: InputEvent,
    now_ms: u64,
) {
    let mut resolved = [None; EVENT_BATCH];
    let mut len = 0;
    resolve(gestures, event, now_ms, &mut |event| {
        if let Some(slot) = resolved.get_mut(len) {
            *slot = Some(event);
            len += 1;
        }
    });
    for event in resolved.into_iter().flatten() {
        let intent = Intent::Input(recognize(event, source));
        if event.is_lifecycle() {
            intent_bus.send(intent).await;
        } else {
            let _ = intent_bus.try_send(intent);
        }
    }
}

/// Folds one polled event through the product's recognizer. A contact sample can resolve more
/// than one gesture (two fingers move together); everything else passes through untouched, so a
/// button click never enters the touch state.
fn resolve(
    gestures: &mut TouchGestures,
    event: InputEvent,
    now_ms: u64,
    emit: &mut dyn FnMut(InputEvent),
) {
    if !matches!(event, InputEvent::Touch(_)) {
        emit(event);
        return;
    }
    if let Some(first) = gestures.feed(event, now_ms) {
        emit(first);
    }
    gestures.drain(emit);
}

/// One line per window, at info only when the peak moved a kilobyte or more: the number is
/// monotone, so repeating it at debug is enough and an info line means "look at the budget".
fn report_second_core_stack(peak: &mut usize, second_core_peak: fn() -> Option<(usize, usize)>) {
    let Some((high, total)) = second_core_peak() else {
        return;
    };
    let grew = high >= *peak + 1_024;
    log::log!(
        if grew {
            log::Level::Info
        } else {
            log::Level::Debug
        },
        "[STACK] core 1 peak {high} B of {total} B",
    );
    *peak = high;
}

#[cfg(test)]
mod tests;
