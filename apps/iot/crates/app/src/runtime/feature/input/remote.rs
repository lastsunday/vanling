//! Remote pointer and button arbitration kept out of the shared input loop.

use alloc::vec::Vec;

use iot_core::drivers::input::remote::RemoteArbiter;
use iot_core::drivers::input::{ButtonRecognizer, InputEvent, PollEntry};
use iot_core::remote::Generations;
use iot_core::ui::MAX_SCREENS;

use super::{EVENT_BATCH, IntentBus, resolve};
use crate::runtime::feature::remote::RemoteHub;
use crate::runtime::feature::remote::wire::InputEvent as SemanticInput;
use crate::shared::intent::{Intent, SemanticIntent};
use crate::shared::ui::interaction::recognize::TouchGestures;

const REMOTE_SOURCE: u8 = 0x80;

struct RemoteButtonState {
    screen_id: u8,
    id: u8,
    recognizer: ButtonRecognizer,
}

pub(super) struct RemoteInputs {
    arbiters: [Option<RemoteArbiter>; MAX_SCREENS],
    buttons: Vec<RemoteButtonState>,
}

impl RemoteInputs {
    pub(super) const fn new() -> Self {
        Self {
            arbiters: [None; MAX_SCREENS],
            buttons: Vec::new(),
        }
    }

    pub(super) async fn note_physical(
        &mut self,
        event: &InputEvent,
        gestures: &mut TouchGestures,
        intent_bus: &'static IntentBus,
        now_ms: u64,
    ) {
        for arbiter in self.arbiters.iter_mut().flatten() {
            if let Some(cancel) = arbiter.note_physical(event) {
                dispatch_input(gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
            }
        }
    }

    pub(super) async fn tick(
        &mut self,
        remote_hub: &RemoteHub,
        sources: &[PollEntry],
        gestures: &mut TouchGestures,
        intent_bus: &'static IntentBus,
        now_ms: u64,
    ) {
        let mut physical_buttons = 0u64;
        for entry in sources {
            if let Some(info) = entry.button_info()
                && entry.held()
                && info.id < 64
            {
                physical_buttons |= 1u64 << info.id;
            }
        }
        if remote_hub.take_remote_cancel() {
            for arbiter in self.arbiters.iter_mut().flatten() {
                let mask = arbiter.release_buttons();
                if mask != 0 {
                    cancel_remote_buttons(&mut self.buttons, arbiter.screen_id(), mask);
                }
                if let Some(cancel) = arbiter.release_all() {
                    dispatch_input(gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
                }
            }
        }
        for arbiter in self.arbiters.iter_mut().flatten() {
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
                    cancel_remote_buttons(&mut self.buttons, arbiter.screen_id(), mask);
                }
            }
            if let Some(cancel) = arbiter.set_versions(
                current.screen_id,
                current.topology_gen,
                current.viewport_gen,
                current.layout_gen,
                current.state_epoch,
            ) {
                dispatch_input(gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
            }
            let mask = arbiter.note_physical_buttons(physical_buttons);
            if mask != 0 {
                cancel_remote_buttons(&mut self.buttons, arbiter.screen_id(), mask);
            }
        }
        while let Some(event) = remote_hub.next_semantic() {
            match event {
                SemanticInput::Focus { tag, focused } => {
                    let op = SemanticIntent::focus(tag, focused);
                    intent_bus.send(Intent::Semantic(op)).await;
                }
                SemanticInput::Ime { tag, bytes } => {
                    let op = SemanticIntent::text(tag, &bytes);
                    intent_bus.send(Intent::Semantic(op)).await;
                }
                SemanticInput::Semantic(op) => {
                    intent_bus.send(Intent::Semantic(op)).await;
                }
                SemanticInput::Pointer(_) => {}
                SemanticInput::Cancelled { id } => {
                    for arbiter in self.arbiters.iter_mut().flatten() {
                        if let Some(cancel) = arbiter.release(id) {
                            dispatch_input(gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms)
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
            let Some((arbiter, cancel)) = arbiter_for_generations(&mut self.arbiters, current)
            else {
                continue;
            };
            if let Some(cancel) = cancel {
                dispatch_input(gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
            }
            if let Some(event) = arbiter.accept(remote, now_ms) {
                dispatch_input(gestures, intent_bus, REMOTE_SOURCE, event, now_ms).await;
            }
        }
        while let Some(remote) = remote_hub.next_remote_button() {
            let Some(current) = remote_hub.current_generations(remote.screen_id) else {
                continue;
            };
            let Some((arbiter, cancel)) = arbiter_for_generations(&mut self.arbiters, current)
            else {
                continue;
            };
            if let Some(cancel) = cancel {
                dispatch_input(gestures, intent_bus, REMOTE_SOURCE, cancel, now_ms).await;
            }
            let Some((id, pressed)) = arbiter.accept_button(remote, now_ms) else {
                continue;
            };
            let mut batch = [None; EVENT_BATCH];
            let mut len = 0;
            let state = remote_button_state(&mut self.buttons, remote.screen_id, id);
            if pressed {
                state.recognizer.press(now_ms);
            } else {
                state
                    .recognizer
                    .release(now_ms, &mut |event| push_event(&mut batch, &mut len, event));
            }
            for event in batch.into_iter().flatten() {
                dispatch_input(gestures, intent_bus, id, event, now_ms).await;
            }
        }
        for state in &mut self.buttons {
            let id = state.id;
            let mut batch = [None; EVENT_BATCH];
            let mut len = 0;
            state
                .recognizer
                .tick(now_ms, &mut |event| push_event(&mut batch, &mut len, event));
            for event in batch.into_iter().flatten() {
                dispatch_input(gestures, intent_bus, id, event, now_ms).await;
            }
        }
    }
}

fn arbiter_for_generations(
    arbiters: &mut [Option<RemoteArbiter>; MAX_SCREENS],
    current: Generations,
) -> Option<(&mut RemoteArbiter, Option<InputEvent>)> {
    let arbiter = arbiter_for(arbiters, current.screen_id, || {
        RemoteArbiter::new(
            current.screen_id,
            current.topology_gen,
            current.viewport_gen,
            current.layout_gen,
            current.state_epoch,
        )
    })?;
    let cancel = arbiter.set_versions(
        current.screen_id,
        current.topology_gen,
        current.viewport_gen,
        current.layout_gen,
        current.state_epoch,
    );
    Some((arbiter, cancel))
}

fn push_event(batch: &mut [Option<InputEvent>; EVENT_BATCH], len: &mut usize, event: InputEvent) {
    if let Some(slot) = batch.get_mut(*len) {
        *slot = Some(event);
        *len += 1;
    }
}

fn arbiter_for(
    arbiters: &mut [Option<RemoteArbiter>; MAX_SCREENS],
    screen_id: u8,
    make: impl FnOnce() -> RemoteArbiter,
) -> Option<&mut RemoteArbiter> {
    let slot = usize::from(screen_id);
    Some(arbiters.get_mut(slot)?.get_or_insert_with(make))
}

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
        push_event(&mut resolved, &mut len, event);
    });
    for event in resolved.into_iter().flatten() {
        let intent = Intent::Input(crate::shared::intent::recognize(event, source));
        if event.is_lifecycle() {
            intent_bus.send(intent).await;
        } else {
            let _ = intent_bus.try_send(intent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::intent::Intent;
    use iot_core::drivers::input::ButtonEvent;

    fn run(future: impl core::future::Future<Output = ()>) {
        let waker = core::task::Waker::noop();
        let mut cx = core::task::Context::from_waker(waker);
        let mut future = core::pin::pin!(future);
        assert!(
            matches!(
                core::future::Future::poll(future.as_mut(), &mut cx),
                core::task::Poll::Ready(())
            ),
            "dispatch resolves immediately"
        );
    }

    #[test]
    fn remote_button_events_never_emit_the_local_display_wake() {
        let bus: &'static IntentBus =
            alloc::boxed::Box::leak(alloc::boxed::Box::new(IntentBus::new()));
        let mut gestures = TouchGestures::new();
        run(dispatch_input(
            &mut gestures,
            bus,
            0,
            InputEvent::Button(ButtonEvent::Click),
            10,
        ));
        assert!(
            matches!(bus.try_receive(), Ok(Intent::Input(_))),
            "the remote button still reaches the page"
        );
        assert!(
            bus.try_receive().is_err(),
            "the remote button does not wake the local display"
        );
    }
}
