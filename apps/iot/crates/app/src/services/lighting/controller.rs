//! What one gesture means on the Lighting page: the control a finger has, and how far along a
//! slider it sits.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Layout;

use crate::shared::intent::{BusinessIntent, InputIntent, LightingControl, LightingIntent};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::interaction::grip::Grip;
use crate::shared::ui::widgets::slider::pct_at;

/// The press, slide, tap or let-go a gesture asks for; a finger that holds no control asks for
/// nothing and drops the last hold. The grip moves here because it is the page's own state.
pub(crate) fn bind(
    op: &InputIntent,
    grip: &mut Grip,
    slid: &mut bool,
    layout: &Layout,
) -> Option<BusinessIntent> {
    let intent = match op.event {
        InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
            let Some(control) = layout
                .at(i32::from(x), i32::from(y))
                .and_then(LightingControl::from_tag)
            else {
                grip.clear();
                *slid = false;
                return None;
            };
            grip.press(id, control.tag());
            *slid = false;
            LightingIntent::Press { id, control }
        }
        InputEvent::Gesture(GestureEvent::Drag { id, x, .. }) => {
            let tag = grip.held(id)?;
            let control = LightingControl::from_tag(tag)?;
            if !control.slider() {
                return None;
            }
            *slid = true;
            LightingIntent::Slide {
                control,
                pct: travel(layout, control, x)?,
            }
        }
        InputEvent::Gesture(GestureEvent::Tap { id, x, y, .. }) => {
            let held = grip.held(id);
            grip.clear();
            let was_slid = core::mem::replace(slid, false);
            if was_slid {
                return None;
            }
            let control = match held {
                Some(tag) => LightingControl::from_tag(tag)?,
                None => LightingControl::from_tag(layout.at(i32::from(x), i32::from(y))?)?,
            };
            LightingIntent::Tap {
                control,
                pct: travel(layout, control, x)?,
            }
        }
        InputEvent::Gesture(
            GestureEvent::Swipe { .. } | GestureEvent::Ghost | GestureEvent::LongPress { .. },
        ) => {
            if !grip.any() {
                return None;
            }
            grip.clear();
            *slid = false;
            LightingIntent::LetGo
        }
        _ => return None,
    };
    Some(BusinessIntent::Lighting(intent))
}

/// How far along its track a finger sits: the only place a lighting intent learns a pixel.
fn travel(layout: &Layout, control: LightingControl, x: u16) -> Option<u8> {
    if !control.slider() {
        return Some(0);
    }
    Some(pct_at(layout.rect(control.tag())?, i32::from(x)))
}
