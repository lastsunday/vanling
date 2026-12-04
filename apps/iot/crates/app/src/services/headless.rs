//! The board with no panel: the button and the lamp are the whole interface.

use iot_core::drivers::input::{ButtonEvent, GestureEvent, InputEvent};
use iot_core::ui::Children;

use crate::shared::intent::{BusinessIntent, InputIntent, LightAction};
use crate::shared::model::DeviceState;
use crate::shared::snapshot::PageContext;

use super::PageDescriptor;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadlessPage;

impl super::Service for HeadlessPage {}

impl super::LocalPage for HeadlessPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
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

    fn root<'a>(_: &'a PageContext<'a>) -> impl Children + 'a {}

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view)
    }
}
