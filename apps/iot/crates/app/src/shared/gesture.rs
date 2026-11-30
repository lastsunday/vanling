//! The gesture layers, in one order: the overlay that owns the panel, the control holding the
//! finger, the box that already owns this finger, the page's own controls, then the scroll box.

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::scroll::Scroller;
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;

/// The sample `sources` claim, top down: a modal layer, the control holding the finger, a
/// fresh hit, then the scroll box. `sources` is drawn with the topmost first.
pub fn sample(
    sources: &[&dyn GestureSource],
    op: &InputIntent,
    target: &Target,
    scroll: Option<&Scroller>,
) -> Option<GestureIntent> {
    // A frame with a modal layer reads every point through it: the overlay answers, or the
    // point belongs to nothing.
    if target.layout().modal().is_some() {
        return sources.iter().find_map(|source| source.modal(op, target));
    }
    if let Some(id) = op
        .id()
        .filter(|id| sources.iter().any(|source| source.captured(*id)))
    {
        return sources
            .iter()
            .filter(|source| source.captured(id))
            .find_map(|source| source.held(op, target));
    }
    // The box that already claimed this finger answers its lift: a drag that ended on another
    // row, or the touch that stopped a glide, is not a tap on what happens to be there now.
    if let Some(id) = op.id()
        && let Some(scroll) = scroll
        && scroll.owns(id)
    {
        return scroll.sample(op, target.layout());
    }
    match sources.iter().find_map(|source| source.fresh(op, target)) {
        Some(intent) => Some(intent),
        None => scroll?.sample(op, target.layout()),
    }
}

/// The page's own action tag under a tap: the message `apply` answers by tag alone.
pub fn action_tap<A: Tag>(target: &Target) -> Option<GestureIntent> {
    let tag = target.tag()?;
    A::from_tag(tag)?;
    Some(GestureIntent::Tap { tag, value: 0 })
}
