//! The board with no panel: the button and the lamp are the whole interface.

use crate::shared::intent::{BusinessIntent, InputIntent, LightAction, NavigationIntent};
use crate::shared::model::DeviceState;
use crate::shared::route::PageId;
use iot_core::drivers::input::{ButtonEvent, GestureEvent, InputEvent};

use super::Service;

#[cfg(feature = "page-model")]
mod localpage;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadlessService;

impl Service for HeadlessService {}

impl HeadlessService {
    /// The button's meaning when no page view owns it.
    pub(super) fn buttons(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
    ) -> Option<BusinessIntent> {
        // The boot transient is the one state the button asks for setup in.
        if state.page() == PageId::Splash {
            return matches!(op.event, InputEvent::Button(ButtonEvent::LongPress))
                .then_some(BusinessIntent::Navigation(NavigationIntent::RequestSetup));
        }
        // No page to turn here, so the click stays on the lamp.
        match op.event {
            InputEvent::Button(ButtonEvent::Click)
            | InputEvent::Gesture(GestureEvent::Tap { .. }) => {
                state.light_intent(op, LightAction::NextEffect)
            }
            InputEvent::Button(ButtonEvent::DoubleClick) => {
                state.light_intent(op, LightAction::NextColor { forward: true })
            }
            InputEvent::Button(ButtonEvent::TripleClick) => {
                state.light_intent(op, LightAction::Brightness { up: true })
            }
            InputEvent::Button(ButtonEvent::LongPress)
            | InputEvent::Gesture(GestureEvent::LongPress { .. }) => {
                state.light_intent(op, LightAction::Brightness { up: true })
            }
            InputEvent::Gesture(GestureEvent::Swipe { direction, .. }) => {
                state.light_swipe(op, direction)
            }
            _ => None,
        }
    }
}
