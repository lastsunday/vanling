//! The browser's side of a frame: republish the device state whenever it differs, so the
//! network task answers from a copy it owns rather than borrowing the coordinator's.

use crate::runtime::system::System;
use crate::runtime::workers::Web;
use crate::shared::snapshot::WebState;
use crate::state::DeviceManager;

pub(crate) struct WebSystem {
    web: &'static Web,
    seen: Option<WebState>,
}

impl WebSystem {
    pub(crate) fn new(web: &'static Web) -> Self {
        Self { web, seen: None }
    }
}

impl System for WebSystem {
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        let mut state = WebState::snapshot(manager.state_ref());
        state.health.uptime = now_ms / 1_000;
        if self.seen != Some(state) {
            self.web.state.publish(&state);
            self.seen = Some(state);
        }
    }
}
