//! One gesture source: a widget or a page that owns a layer of the input and answers it.

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::target::Target;

/// A layer of the page's input. A page lists its sources in drawing order; the route asks
/// them from the top down and stops at the first that claims the gesture.
pub trait GestureSource {
    /// The source covers the panel and answers every gesture while it is up.
    fn overlay(&self) -> bool {
        false
    }

    /// The source holds this finger already.
    fn captured(&self, _id: u8) -> bool {
        false
    }

    /// What a gesture means while [`Self::overlay`] is up.
    fn modal(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }

    /// What the held finger's next sample means.
    fn held(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }

    /// What a fresh finger on this source means; `None` hands it to the next source.
    fn fresh(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }
}
