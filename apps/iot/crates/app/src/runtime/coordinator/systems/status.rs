//! Footer timing, advanced from the wall clock before every frame paints.

use crate::runtime::system::System;
use crate::state::DeviceManager;

pub(crate) struct StatusSystem;

impl System for StatusSystem {
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        manager.tick_status(now_ms);
    }
}
