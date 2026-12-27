//! The business-service boundary shared by page and page-less builds.

use crate::shared::intent::BusinessIntent;
use crate::shared::model::{Command, DeviceState, Effects};

/// One intent's owner: its own record settles first, then the answer says what the rest of the
/// device owes.
pub trait Service {
    /// Settles one business intent. No geometry: a value that came from the picture is already
    /// in the intent, and a box the page holds was measured in `LocalPage::remeasure`.
    fn apply(
        &mut self,
        _intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        (None, Effects::NONE)
    }
}
