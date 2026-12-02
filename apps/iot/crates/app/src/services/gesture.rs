//! The page's gesture layers, in one order: the source already holding the finger, then a
//! fresh hit read through whatever is on top. The scroll box takes what no source claims.

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Hit;

/// A tap's hit and the point inside it: the read every page's `fresh` starts with.
pub fn tap_point(target: &Target<'_>, op: &InputIntent) -> Option<(Hit, i32, i32)> {
    let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
        return None;
    };
    Some((target.hit()?, i32::from(x), i32::from(y)))
}

/// One page's sources, drawn topmost first. A held finger only reaches the sources that hold
/// it, so a second finger cannot answer for the first one's drag.
pub fn sample_layers(
    sources: &[&dyn GestureSource],
    op: &InputIntent,
    target: &Target,
) -> Option<GestureIntent> {
    if let Some(id) = op
        .id()
        .filter(|id| sources.iter().any(|source| source.captured(*id)))
    {
        return sources
            .iter()
            .filter(|source| source.captured(id))
            .find_map(|source| source.held(op, target));
    }
    sources.iter().find_map(|source| source.fresh(op, target))
}

/// The same order for a page with one source.
pub fn sample(
    source: &dyn GestureSource,
    op: &InputIntent,
    target: &Target,
) -> Option<GestureIntent> {
    sample_layers(&[source], op, target)
}

/// The page's own action tag under a tap: the message `apply` answers by tag alone.
pub fn action_tap<A: Tag>(target: &Target) -> Option<GestureIntent> {
    let tag = target.tag()?;
    A::from_tag(tag)?;
    Some(GestureIntent::Tap { tag, value: 0 })
}
