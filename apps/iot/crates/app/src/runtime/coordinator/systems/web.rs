//! The browser's side of a frame: republish the device state whenever it differs, so the
//! network task answers from a copy it owns rather than borrowing the coordinator's.

use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::system::System;
use crate::runtime::workers::Web;
use crate::shared::snapshot::WebState;
use crate::state::DeviceManager;

pub(crate) struct WebSystem {
    web: &'static Web,
    speaker: Option<&'static Shared>,
    seen: Option<WebState>,
}

impl WebSystem {
    pub(crate) fn new(web: &'static Web, speaker: Option<&'static Shared>) -> Self {
        Self {
            web,
            speaker,
            seen: None,
        }
    }
}

impl System for WebSystem {
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        let mut state = WebState::snapshot(manager.state_ref());
        state.health.uptime = now_ms / 1_000;
        state.volume = self.speaker.map_or(0, playback::volume);
        if self.seen != Some(state) {
            self.web.state.publish(&state);
            self.seen = Some(state);
        }
    }
}
