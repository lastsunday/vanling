//! The browser's side of a frame: the device state it serves, kept as a retained value. The
//! web task itself lives with the network worker, because that is the stack it answers on.

use crate::shared::snapshot::WebState;

use super::inbox::Retained;

pub struct Web {
    /// Coordinator → network task: the newest state, published when it differs.
    pub state: Retained<WebState>,
}

impl Web {
    pub(crate) const fn new() -> Self {
        Self {
            state: Retained::new(),
        }
    }
}
