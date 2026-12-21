//! The board's control surface: takes the system command an intent earned and executes it.

use core::any::TypeId;

use iot_core::drivers::board::DeviceControl;

use crate::runtime::system::System;
use crate::state::{Command, DeviceManager, SystemCommand};

pub(crate) struct SystemSystem {
    control: Option<&'static dyn DeviceControl>,
}

impl SystemSystem {
    pub(crate) fn new(control: Option<&'static dyn DeviceControl>) -> Self {
        Self { control }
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
            other => *command = other,
        }
    }
}
