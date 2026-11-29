//! The page's gesture layers: an overlay that owns the panel, a control that captured the
//! finger, the page's own controls, then the scroll box. The order is written once.

use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::scroll::Scroller;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;

/// The layers a page answers a gesture with, from the top down.
pub trait GestureLayers {
    /// A modal layer owns the whole panel.
    fn overlay(&self) -> bool {
        false
    }

    /// A control already has this finger.
    fn captured(&self, _id: u8) -> bool {
        false
    }

    fn modal_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }

    fn held_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }

    /// A fresh finger: the page's own controls, and nothing else. The scroll box answers only
    /// what this returns `None` for.
    fn fresh_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }

    /// A modal layer, the control holding the finger, a fresh hit, then the scroll box.
    fn route(
        &self,
        op: &InputIntent,
        target: &Target,
        wire: u8,
        scroll: Option<&Scroller>,
    ) -> Option<BusinessIntent> {
        let claimed = match (self.overlay(), op.id()) {
            (true, _) => self.modal_bind(op, target),
            (false, Some(id)) if self.captured(id) => self.held_bind(op, target),
            _ => match self.fresh_bind(op, target) {
                Some(intent) => Some(intent),
                None => return scroll?.bind(op, wire, target.layout()),
            },
        };
        claimed.map(|intent| BusinessIntent::Gesture { wire, intent })
    }
}

/// The page's own action tag under a tap: the message `apply` answers by tag alone.
pub fn action_tap<A: Tag>(target: &Target) -> Option<GestureIntent> {
    let tag = target.tag()?;
    A::from_tag(tag)?;
    Some(GestureIntent::Tap { tag, value: 0 })
}
