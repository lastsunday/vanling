//! Drains the chip log ring to storage on the coordinator tick.

use iot_core::drivers::log_ring::LogDrain;

use crate::runtime::feature::files::FilesHub;
use crate::runtime::feature::storage::SharedStorage;
use crate::runtime::feature::system_log::SystemLogWriter;
use crate::runtime::system::System;
use crate::state::DeviceManager;

pub(crate) struct SystemLogSystem {
    writer: SystemLogWriter,
}

impl SystemLogSystem {
    pub(crate) fn new(source: LogDrain, storage: SharedStorage, files: &'static FilesHub) -> Self {
        Self {
            writer: SystemLogWriter::new(source, storage, files),
        }
    }
}

impl System for SystemLogSystem {
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        let state = manager.state_ref();
        let clock = state.local_clock();
        let config = state.log_config;
        self.writer.tick(now_ms, clock, config);
    }
}
