use super::*;
use alloc::boxed::Box;
use alloc::sync::Arc;
use core::cell::RefCell;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use iot_core::config::MotionConfig;
use iot_core::demand::{Claim, DemandKey, EffectiveDemand, Mode, Priority};
use iot_core::drivers::audio::CAPTURE_MS;
use iot_core::drivers::input::{
    ButtonEvent, GestureEvent, InputEvent, InputSource, MAX_TOUCH_POINTS, PassThrough, TouchEvent,
    TouchPoint, TouchStatus,
};
use iot_core::drivers::motion::MOTION_SCAN_MS;

/// The shared cell a double needs now that `InputSource` carries `Send`: an `Rc`/`RefCell`
/// pair would make the stand-in ineligible for the same bundle as a real driver.
type Shared<T> = Arc<Mutex<CriticalSectionRawMutex, RefCell<Option<T>>>>;

struct Recording {
    collecting: Option<bool>,
    polls: u32,
    batchable: bool,
    told: Shared<MotionConfig>,
}

impl Recording {
    fn new(batchable: bool) -> Self {
        Self::with_tell_to(batchable, Arc::new(Mutex::new(RefCell::new(None))))
    }

    fn told_to(told: &Shared<MotionConfig>) -> Self {
        Self::with_tell_to(true, Arc::clone(told))
    }

    fn with_tell_to(batchable: bool, told: Shared<MotionConfig>) -> Self {
        Self {
            collecting: None,
            polls: 0,
            batchable,
            told,
        }
    }
}

impl InputSource for Recording {
    fn name(&self) -> &'static str {
        "recording"
    }

    fn poll(&mut self, _now_ms: u64) -> Option<InputEvent> {
        self.polls += 1;
        None
    }

    fn set_demand_collecting(&mut self, _now_ms: u64, collecting: bool) {
        self.collecting = Some(collecting);
    }

    fn accepts_slower_poll(&self) -> bool {
        self.batchable
    }

    fn configure_for(
        &mut self,
        wanted: Option<MotionConfig>,
    ) -> Result<Option<MotionConfig>, MotionConfig> {
        self.told.lock(|told| *told.borrow_mut() = wanted);
        Ok(wanted)
    }
}

fn configurable_entry(key: DemandKey, cadence_ms: u64) -> (PollEntry, Shared<MotionConfig>) {
    let told = Arc::new(Mutex::new(RefCell::new(None)));
    let entry = PollEntry::new(
        0,
        key,
        Box::new(Recording::told_to(&told)),
        Box::new(PassThrough),
        cadence_ms,
    );
    (entry, told)
}

fn entry(key: DemandKey, cadence_ms: u64) -> PollEntry {
    entry_with(key, cadence_ms, true)
}

fn entry_with(key: DemandKey, cadence_ms: u64, batchable: bool) -> PollEntry {
    PollEntry::new(
        0,
        key,
        Box::new(Recording::new(batchable)),
        Box::new(PassThrough),
        cadence_ms,
    )
}

fn configurator() -> Configurator {
    Configurator::new(&[MotionConfig::PolledRegisters])
}

fn demand_on_period(period_ms: u32) -> EffectiveDemand {
    let mut demand = EffectiveDemand::none();
    for key in [DemandKey::MOTION, DemandKey::AUDIO] {
        demand.set(
            key,
            Claim::new(Mode::Continuous, period_ms, Priority::Secondary),
        );
    }
    demand
}

fn contact(status: TouchStatus, x: u16, y: u16) -> InputEvent {
    let mut points = [TouchPoint {
        status: TouchStatus::Release,
        id: 0,
        x: 0,
        y: 0,
    }; MAX_TOUCH_POINTS];
    points[0] = TouchPoint {
        status,
        id: 0,
        x,
        y,
    };
    InputEvent::Touch(TouchEvent { points, len: 1 })
}

#[test]
fn a_contact_sample_is_classified_before_it_reaches_the_page() {
    let mut gestures = TouchGestures::new();
    let mut out = alloc::vec::Vec::new();
    resolve(
        &mut gestures,
        contact(TouchStatus::Down, 10, 10),
        0,
        &mut |event| out.push(event),
    );
    assert_eq!(
        out,
        [InputEvent::Gesture(GestureEvent::Press {
            id: 0,
            x: 10,
            y: 10
        })]
    );

    out.clear();
    resolve(
        &mut gestures,
        contact(TouchStatus::Release, 10, 10),
        20,
        &mut |event| out.push(event),
    );
    assert_eq!(
        out,
        [InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: 10,
            y: 10,
            held_ms: 20,
            at_ms: 20,
        })]
    );
}

#[test]
fn a_button_never_enters_the_touch_recognizer() {
    let mut gestures = TouchGestures::new();
    let mut out = alloc::vec::Vec::new();
    resolve(
        &mut gestures,
        InputEvent::Button(ButtonEvent::Click),
        0,
        &mut |event| out.push(event),
    );
    assert_eq!(out, [InputEvent::Button(ButtonEvent::Click)]);
}

#[test]
fn the_configuration_the_configurator_decides_reaches_the_part() {
    let (entry, told) = configurable_entry(DemandKey::MOTION, MOTION_CADENCE_MS);
    let mut sources = alloc::vec![entry];

    apply(&mut sources, &demand_on_period(30_000), &configurator(), 0);

    assert_eq!(
        told.lock(|told| *told.borrow()),
        Some(MotionConfig::PolledRegisters),
        "a configuration that never reaches the part has configured nothing"
    );
}

#[test]
fn a_device_with_no_configuration_is_not_told_about_one() {
    let (entry, told) = configurable_entry(DemandKey::AUDIO, CAPTURE_CADENCE_MS);
    let mut sources = alloc::vec![entry];

    apply(&mut sources, &demand_on_period(30_000), &configurator(), 0);

    assert_eq!(told.lock(|told| *told.borrow()), None);
}

#[test]
fn a_board_that_cannot_enter_what_a_mode_needs_keeps_the_part_where_it_is() {
    let (entry, told) = configurable_entry(DemandKey::MOTION, MOTION_CADENCE_MS);
    let mut sources = alloc::vec![entry];

    apply(
        &mut sources,
        &demand_on_period(30_000),
        &Configurator::new(&[]),
        0,
    );

    assert_eq!(
        told.lock(|told| *told.borrow()),
        None,
        "a part that could not enter the configuration must not be moved to it"
    );
}

#[test]
fn an_unchanged_demand_moves_nothing_and_so_says_nothing() {
    let mut sources = alloc::vec![entry(DemandKey::MOTION, MOTION_CADENCE_MS)];
    let demand = demand_on_period(30_000);

    assert!(
        apply(&mut sources, &demand, &configurator(), 0),
        "the first application moves the cadence and is worth reporting"
    );
    assert!(
        !apply(&mut sources, &demand, &configurator(), 10),
        "the same demand again moves nothing, so there is nothing new to say"
    );
}

#[test]
fn a_demand_that_relaxes_moves_the_schedule_again() {
    let mut sources = alloc::vec![entry(DemandKey::MOTION, MOTION_CADENCE_MS)];

    assert!(apply(
        &mut sources,
        &demand_on_period(30_000),
        &configurator(),
        0
    ));
    assert!(
        apply(&mut sources, &demand_on_period(0), &configurator(), 10),
        "giving the period back is a real change even though the demand was heard before"
    );
}

#[test]
fn a_requested_period_actually_stretches_the_poll_schedule() {
    let mut sources = alloc::vec![entry(DemandKey::MOTION, MOTION_CADENCE_MS)];

    apply(&mut sources, &demand_on_period(30_000), &configurator(), 0);

    assert_eq!(
        sources[0].cadence_ms(),
        30_000,
        "the period the claim asked for is what the loop now polls at"
    );
    assert_eq!(
        sources[0].board_cadence_ms(),
        MOTION_CADENCE_MS,
        "and the board's own cadence is the floor it came from"
    );
}

#[test]
fn dropping_the_period_puts_the_cadence_back_in_one_update() {
    let mut sources = alloc::vec![entry(DemandKey::MOTION, MOTION_CADENCE_MS)];

    apply(&mut sources, &demand_on_period(30_000), &configurator(), 0);
    apply(&mut sources, &demand_on_period(0), &configurator(), 0);

    assert_eq!(
        sources[0].cadence_ms(),
        MOTION_CADENCE_MS,
        "a device asked for no period of its own is read at the board's rate again"
    );
}

#[test]
fn a_device_the_demand_drops_is_stopped_both_as_a_schedule_and_at_the_driver() {
    let mut sources = alloc::vec![entry(DemandKey::MOTION, MOTION_CADENCE_MS)];

    apply(&mut sources, &demand_on_period(30_000), &configurator(), 0);
    assert!(sources[0].is_active());

    apply(&mut sources, &EffectiveDemand::none(), &configurator(), 0);

    assert!(!sources[0].is_active(), "the loop stops asking");
    assert_eq!(
        sources[0].cadence_ms(),
        MOTION_CADENCE_MS,
        "and its cadence is left where the board wired it, not zeroed"
    );
}

#[test]
fn a_device_whose_driver_needs_its_poll_is_not_stretched() {
    let mut sources = alloc::vec![entry_with(DemandKey::AUDIO, CAPTURE_CADENCE_MS, false)];

    apply(&mut sources, &demand_on_period(30_000), &configurator(), 0);

    assert_eq!(
        sources[0].cadence_ms(),
        CAPTURE_CADENCE_MS,
        "the board's cadence is the only one this source can take"
    );
    assert!(
        sources[0].is_active(),
        "and it stays on: this device may be off, never rare"
    );
}

#[test]
fn the_interaction_path_takes_no_plan_at_all() {
    let mut sources = alloc::vec![entry(DemandKey::INTERACTION, 10)];

    for demand in [EffectiveDemand::none(), demand_on_period(30_000)] {
        apply(&mut sources, &demand, &configurator(), 0);
        assert!(sources[0].is_active(), "the input path was gated");
        assert_eq!(sources[0].cadence_ms(), 10, "the input path was stretched");
    }
}

#[test]
fn a_full_ring_counts_what_it_refuses_and_the_count_saturates() {
    let bus = IntentBus::new();
    for _ in 0..INTENT_SLOTS {
        assert!(
            bus.try_send(Intent::Business(BusinessIntent::Navigation(
                NavigationIntent::NextPage
            )))
            .is_ok(),
            "the empty ring takes a full pass"
        );
    }

    assert!(
        bus.try_send(Intent::Business(BusinessIntent::Navigation(
            NavigationIntent::NextPage
        )))
        .is_err(),
        "the full ring refuses the next one"
    );
    assert_eq!(
        bus.dropped_count(),
        1,
        "a refused intent is counted, not lost silently"
    );

    bus.dropped.store(u32::MAX, Ordering::Relaxed);
    let _ = bus.try_send(Intent::Business(BusinessIntent::Navigation(
        NavigationIntent::NextPage,
    )));
    assert_eq!(
        bus.dropped_count(),
        u32::MAX,
        "a count that reached the ceiling stays there instead of wrapping to zero"
    );
}

#[test]
fn a_transition_waits_for_room_while_a_position_may_be_refused() {
    use iot_core::drivers::input::{
        ButtonEvent, SwipeDirection, TouchEvent, TouchPoint, TouchStatus,
    };

    for event in [
        InputEvent::Button(ButtonEvent::Click),
        InputEvent::Gesture(GestureEvent::Press { id: 0, x: 1, y: 2 }),
        InputEvent::Gesture(GestureEvent::Swipe {
            id: 0,
            direction: SwipeDirection::Up,
            x: 0,
            y: 0,
            end_x: 0,
            end_y: 60,
            held_ms: 100,
            distance_px: 60,
            at_ms: 100,
        }),
        InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: 0,
            y: 0,
            held_ms: 10,
            at_ms: 10,
        }),
        InputEvent::Gesture(GestureEvent::LongPress {
            id: 0,
            x: 0,
            y: 0,
            held_ms: 600,
        }),
    ] {
        assert!(event.is_lifecycle(), "{event:?} may not be dropped");
    }

    let touch = TouchEvent {
        points: [TouchPoint {
            id: 0,
            x: 0,
            y: 0,
            status: TouchStatus::Contact,
        }; MAX_TOUCH_POINTS],
        len: 1,
    };
    for event in [
        InputEvent::Touch(touch),
        InputEvent::Gesture(GestureEvent::Drag {
            id: 0,
            x: 0,
            y: 0,
            at_ms: 10,
        }),
        InputEvent::Gesture(GestureEvent::Ghost),
        InputEvent::ChipGesture(0x10),
    ] {
        assert!(
            !event.is_lifecycle(),
            "{event:?} is superseded by the next poll"
        );
    }
}

const MOTION_CADENCE_MS: u64 = MOTION_SCAN_MS;

const CAPTURE_CADENCE_MS: u64 = CAPTURE_MS;

/// A full ring delays the hand-over rather than refusing it: a panel question is asked once,
/// and a refusal would leave it unanswered.
#[test]
fn a_full_ring_delays_a_send_instead_of_losing_it() {
    let bus = IntentBus::new();
    for _ in 0..INTENT_SLOTS {
        assert!(
            bus.try_send(Intent::Business(BusinessIntent::Navigation(
                NavigationIntent::NextPage
            )))
            .is_ok(),
            "the ring takes a full pass"
        );
    }

    let mut waiting = Box::pin(bus.send(Intent::Business(BusinessIntent::Navigation(
        NavigationIntent::NextPage,
    ))));
    assert!(
        poll_once(waiting.as_mut()).is_pending(),
        "a full ring must wait, not refuse"
    );

    assert!(bus.try_receive().is_ok(), "the ring is still full");
    assert!(
        poll_once(waiting.as_mut()).is_ready(),
        "the freed slot takes the waiting intent"
    );
    assert!(
        bus.try_receive().is_ok(),
        "and the intent is the one that was waiting"
    );
}

fn poll_once<F: core::future::Future + ?Sized>(
    future: core::pin::Pin<&mut F>,
) -> core::task::Poll<F::Output> {
    let waker = core::task::Waker::noop();
    future.poll(&mut core::task::Context::from_waker(waker))
}

#[test]
fn physical_button_events_emit_the_display_wake_intent_only() {
    for event in [
        ButtonEvent::Click,
        ButtonEvent::DoubleClick,
        ButtonEvent::TripleClick,
        ButtonEvent::LongPress,
    ] {
        assert_eq!(
            button_wake(InputEvent::Button(event)),
            Some(Intent::Business(BusinessIntent::Display(
                DisplayIntent::Wake
            ))),
            "{event:?}"
        );
    }
    for event in [
        contact(TouchStatus::Down, 10, 10),
        contact(TouchStatus::Release, 10, 10),
        InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: 10,
            y: 10,
            held_ms: 20,
            at_ms: 20,
        }),
        InputEvent::ChipGesture(1),
    ] {
        assert_eq!(button_wake(event), None, "{event:?}");
    }
}
