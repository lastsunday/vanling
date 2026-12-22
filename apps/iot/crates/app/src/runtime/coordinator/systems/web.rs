//! The browser's side of a frame: republish the device state whenever it differs, so the
//! network task answers from a copy it owns rather than borrowing the coordinator's.

use alloc::boxed::Box;

use iot_core::drivers::board::DeviceDiagnostics;

use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::system::System;
use crate::runtime::workers::Web;
use crate::shared::snapshot::WebState;
use crate::state::DeviceManager;

/// How often the web state refreshes chip diagnostics; the sensor needs no faster.
const DIAGNOSTICS_INTERVAL_MS: u32 = 2_000;

pub(crate) struct WebSystem {
    web: &'static Web,
    speaker: Option<&'static Shared>,
    diagnostics: Option<Box<dyn DeviceDiagnostics>>,
    diagnostics_sampled_ms: Option<u32>,
    seen: Option<WebState>,
}

impl WebSystem {
    pub(crate) fn new(
        web: &'static Web,
        speaker: Option<&'static Shared>,
        diagnostics: Option<Box<dyn DeviceDiagnostics>>,
    ) -> Self {
        Self {
            web,
            speaker,
            diagnostics,
            diagnostics_sampled_ms: None,
            seen: None,
        }
    }

    fn refresh_diagnostics(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        let due = self
            .diagnostics_sampled_ms
            .is_none_or(|last| now_ms.wrapping_sub(last) >= DIAGNOSTICS_INTERVAL_MS);
        if !due {
            return;
        }
        let Some(diagnostics) = self.diagnostics.as_mut() else {
            return;
        };
        manager.observe_diagnostics(diagnostics.sample());
        self.diagnostics_sampled_ms = Some(now_ms);
    }
}

impl System for WebSystem {
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        self.refresh_diagnostics(manager, now_ms);
        let mut state = WebState::snapshot(manager.state_ref());
        state.health.uptime = now_ms / 1_000;
        state.volume = self.speaker.map_or(0, playback::volume);
        if self.seen != Some(state) {
            self.web.state.publish(&state);
            self.seen = Some(state);
        }
    }
}
