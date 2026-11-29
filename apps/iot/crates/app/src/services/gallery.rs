//! The gallery pages' shared input: their wire id, their scroll host, and the order every
//! gesture is read in.
//!
//! A page answers three questions — is a layer modal, does a finger already own a control, and
//! what does a fresh hit mean — and the framework runs them in one fixed order. The scroll box
//! is the fallback, so a page never spells its own wire id or its own hit test.

use crate::shared::intent::{BusinessIntent, GalleryIntent, InputIntent};
use crate::shared::route::PageId;
use crate::shared::scroll::Scroller;
use crate::shared::ui::target::Target;

/// Who reads the next event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// A modal layer owns the whole panel.
    Modal,
    /// A control already has this finger.
    Held,
    /// Nobody does: hit-test it.
    Fresh,
}

/// A page whose input is [`GalleryIntent`].
pub trait GalleryPage: super::LocalPage {
    const PAGE: PageId;

    fn scroll(&self) -> &Scroller;

    fn gallery(intent: GalleryIntent) -> Option<BusinessIntent> {
        Some(BusinessIntent::Gallery {
            wire: Self::PAGE.code(),
            intent,
        })
    }

    /// The page's share of an intent, or `None` when another owner's.
    fn gallery_intent(intent: &BusinessIntent) -> Option<GalleryIntent> {
        match intent {
            BusinessIntent::Gallery { wire, intent } if *wire == Self::PAGE.code() => Some(*intent),
            _ => None,
        }
    }

    fn scroll_bind(&self, op: &InputIntent, target: &Target) -> Option<BusinessIntent> {
        self.scroll().bind(op, Self::PAGE.code(), target.layout())
    }
}

/// The order: a modal layer, then the control holding the finger, then a fresh hit, then the
/// scroll box. A page that claims an event stops the chain; only a fresh miss falls through.
pub trait GesturePage: GalleryPage {
    fn modal(&self) -> bool {
        false
    }

    fn held(&self, _id: u8) -> bool {
        false
    }

    fn modal_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GalleryIntent> {
        None
    }

    fn held_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GalleryIntent> {
        None
    }

    fn fresh_bind(&self, _op: &InputIntent, _target: &Target) -> Option<GalleryIntent> {
        None
    }

    fn stage(&self, op: &InputIntent) -> Stage {
        match (self.modal(), op.id()) {
            (true, _) => Stage::Modal,
            (false, Some(id)) if self.held(id) => Stage::Held,
            _ => Stage::Fresh,
        }
    }

    fn route(&self, op: &InputIntent, target: &Target) -> Option<BusinessIntent> {
        match self.stage(op) {
            Stage::Modal => self.modal_bind(op, target).and_then(Self::gallery),
            Stage::Held => self.held_bind(op, target).and_then(Self::gallery),
            Stage::Fresh => match self.fresh_bind(op, target) {
                Some(intent) => Self::gallery(intent),
                None => self.scroll_bind(op, target),
            },
        }
    }
}
