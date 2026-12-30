//! The board's control surface: takes the system command an intent earned and executes it.

use core::any::TypeId;

use iot_core::drivers::board::DeviceControl;

use crate::runtime::system::System;
use crate::runtime::workers::sensors::SensorClock;
use crate::state::{Command, DeviceManager, SystemCommand};

pub(crate) struct SystemSystem {
    control: Option<&'static dyn DeviceControl>,
    clock: Option<&'static SensorClock>,
}

impl SystemSystem {
    pub(crate) fn new(control: Option<&'static dyn DeviceControl>) -> Self {
        Self {
            control,
            clock: None,
        }
    }

    pub(crate) fn with_clock(mut self, clock: &'static SensorClock) -> Self {
        self.clock = Some(clock);
        self
    }
}

impl System for SystemSystem {
    fn tick(&mut self, _manager: &mut DeviceManager, _now_ms: u32) {}

    fn takes(&self) -> Option<TypeId> {
        Some(TypeId::of::<SystemCommand>())
    }

    fn take(&mut self, command: &mut Option<Command>) {
        match command.take() {
            Some(Command::System(SystemCommand::Reboot)) => {
                if let Some(control) = self.control {
                    log::info!("[SYS] rebooting at the console's request");
                    control.reboot();
                }
            }
            Some(Command::System(SystemCommand::SetClock(time))) => {
                if let Some(clock) = self.clock {
                    if !clock.request(time) {
                        log::warn!("[SENSOR] clock command queue full");
                    }
                } else {
                    log::warn!("[SENSOR] clock write requested without a sensor worker");
                }
            }
            other => *command = other,
        }
    }
}
