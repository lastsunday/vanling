//! The page's gesture layers: the overlay that owns the panel, the control holding the finger,
//! the page's own controls, then the scroll box. The order is written once.

use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::scroll::Scroller;
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;

/// The layers a page answers a gesture with, from the top down. A page that is its own only
/// source keeps the default [`Self::sources`]; a page of widgets lists them instead.
pub trait GestureLayers: GestureSource + Sized {
    /// The sources in drawing order, the one drawn on top first.
    fn sources(&self) -> impl Iterator<Item = &dyn GestureSource> {
        core::iter::once(self as &dyn GestureSource)
    }

    /// The sample this page's layers claim: a modal layer, the control holding the finger, a
    /// fresh hit, then the scroll box. A page that answers its own gestures keeps this side of
    /// the wire; the rest wrap it with [`Self::route`].
    fn sample(
        &self,
        op: &InputIntent,
        target: &Target,
        scroll: Option<&Scroller>,
    ) -> Option<GestureIntent> {
        if self.sources().any(GestureSource::overlay) {
            return self
                .sources()
                .filter(|source| source.overlay())
                .find_map(|source| source.modal(op, target));
        }
        if let Some(id) = op.id().filter(|id| self.sources().any(|s| s.captured(*id))) {
            return self
                .sources()
                .filter(|source| source.captured(id))
                .find_map(|source| source.held(op, target));
        }
        match self.sources().find_map(|source| source.fresh(op, target)) {
            Some(intent) => Some(intent),
            None => scroll?.sample(op, target.layout()),
        }
    }

    /// [`Self::sample`] as a business intent, for the pages that answer it in `apply`.
    fn route(
        &self,
        op: &InputIntent,
        target: &Target,
        wire: u8,
        scroll: Option<&Scroller>,
    ) -> Option<BusinessIntent> {
        let intent = self.sample(op, target, scroll)?;
        Some(BusinessIntent::Gesture { wire, intent })
    }
}

/// The page's own action tag under a tap: the message `apply` answers by tag alone.
pub fn action_tap<A: Tag>(target: &Target) -> Option<GestureIntent> {
    let tag = target.tag()?;
    A::from_tag(tag)?;
    Some(GestureIntent::Tap { tag, value: 0 })
}
