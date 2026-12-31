//! The network worker's side of a frame: the page it watches, the scan list coming back, and
//! the changes worth a log line.

use core::any::TypeId;

use crate::state::{
    Command, DeviceManager, DeviceState, LampLine, LightState, NetworkCommand, PageId,
};
use iot_core::drivers::network::SetupHost;

use crate::runtime::workers::Network;

use crate::runtime::system::System;

/// What the coordinator observes about the network boundary, and the handle it drives it
/// through, in the order a frame sees them.
pub(crate) struct NetworkSystem {
    network: &'static Network,
    page: PageId,
    front: Option<SetupHost>,
    lamp: Option<LightState>,
    seen: u32,
}

impl NetworkSystem {
    pub(crate) fn new(state: &DeviceState, network: &'static Network) -> Self {
        Self {
            network,
            page: state.page(),
            front: state.network.link.mode.host(),
            lamp: state.link_notice(),
            seen: network.commands.evicted(),
        }
    }

    /// Runs once per frame: the page goes out, and the page it changed to, the setup host and
    /// the lamp say so once.
    fn observe(&mut self, state: &DeviceState) {
        let evicted = self.network.commands.evicted();
        if evicted != self.seen {
            log::warn!(
                "[WIFI] the worker was behind: {} command(s) gave up",
                evicted - self.seen
            );
            self.seen = evicted;
        }
        let page = state.page();
        self.network.page.publish(page);
        if page != self.page {
            log::info!("[INPUT] page is now {page:?}");
            self.page = page;
        }
        let front = state.network.link.mode.host();
        if front != self.front {
            self.front = front;
            if let Some(host) = front {
                log::info!("[WIFI] setup mode is offered on the {host:?} host");
            }
        }
        let lamp = state.link_notice();
        if lamp != self.lamp {
            log::info!("{}", LampLine(lamp));
            self.lamp = lamp;
        }
    }

    /// Hands the worker's newest scan list and gateway to state, when it published one.
    fn drain(&mut self, manager: &mut DeviceManager) {
        if let Some(list) = self.network.scan.take() {
            manager.apply_scan(list);
        }
        if let Some(Some(gateway)) = self.network.gateway.take() {
            manager.apply_gateway(gateway);
        }
    }
}

impl System for NetworkSystem {
    fn tick(&mut self, manager: &mut DeviceManager, _now_ms: u32) {
        self.observe(manager.state_ref());
        self.drain(manager);
    }

    fn takes(&self) -> Option<TypeId> {
        Some(TypeId::of::<NetworkCommand>())
    }

    fn take(&mut self, command: &mut Option<Command>) {
        match command.take() {
            Some(Command::Network(NetworkCommand::SetSntpServer(server))) => {
                self.network.sntp.set_server(server);
                self.network
                    .commands
                    .publish(NetworkCommand::SetSntpServer(server));
            }
            Some(Command::Network(NetworkCommand::SyncSntp)) => {
                self.network.sntp.request_sync();
            }
            Some(Command::Network(command)) => self.network.commands.publish(command),
            other => *command = other,
        }
    }
}
