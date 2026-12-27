//! No-remote build: the input task keeps the same call shape with an inert state.

use super::IntentBus;
use crate::runtime::feature::remote::RemoteHub;
use crate::shared::ui::interaction::recognize::TouchGestures;
use iot_core::drivers::input::{InputEvent, PollEntry};

pub(super) struct RemoteInputs;

impl RemoteInputs {
    pub(super) const fn new() -> Self {
        Self
    }

    pub(super) async fn note_physical(
        &mut self,
        _event: &InputEvent,
        _gestures: &mut TouchGestures,
        _intent_bus: &'static IntentBus,
        _now_ms: u64,
    ) {
    }

    pub(super) async fn tick(
        &mut self,
        _remote_hub: &RemoteHub,
        _sources: &[PollEntry],
        _gestures: &mut TouchGestures,
        _intent_bus: &'static IntentBus,
        _now_ms: u64,
    ) {
    }
}
