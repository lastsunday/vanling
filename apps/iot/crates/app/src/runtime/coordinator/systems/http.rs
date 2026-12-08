//! The HTTP worker's side of a frame: the request the page asked for out, the report back.

use core::any::TypeId;

use crate::runtime::system::System;
use crate::runtime::workers::Http;
use crate::shared::model::HttpCommand;
use crate::state::{Command, DeviceManager};

/// The handle the coordinator drives the HTTP worker through.
pub(crate) struct HttpSystem {
    http: &'static Http,
}

impl HttpSystem {
    pub(crate) const fn new(http: &'static Http) -> Self {
        Self { http }
    }
}

impl System for HttpSystem {
    /// Takes the worker's newest report, if one arrived since the last frame.
    fn tick(&mut self, manager: &mut DeviceManager, now_ms: u32) {
        manager.mark_http_started(now_ms);
        if let Some(report) = self.http.report.take()
            && let Some(url) = manager.apply_http(report, now_ms)
        {
            self.http.commands.publish(HttpCommand::Get { url });
        }
    }

    fn takes(&self) -> Option<TypeId> {
        Some(TypeId::of::<HttpCommand>())
    }

    fn take(&mut self, command: &mut Option<Command>) {
        match command.take() {
            Some(Command::Http(command)) => self.http.commands.publish(command),
            other => *command = other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::intent::{BusinessIntent, HttpIntent};
    use crate::shared::model::{FetchReport, Tested};
    use alloc::boxed::Box;
    use iot_core::drivers::http::Url;
    use iot_core::drivers::network::Ipv4;

    #[test]
    fn a_test_command_reaches_the_worker_and_a_report_lands_in_state() {
        let http = Box::leak(Box::new(Http::new()));
        let mut system = HttpSystem::new(http);
        let mut manager = DeviceManager::new();

        let command_body = HttpCommand::Get { url: Url::empty() };
        let mut command = Some(Command::Http(command_body));
        system.take(&mut command);
        assert!(
            command.is_none(),
            "the system takes the command it declared"
        );
        assert_eq!(
            http.commands.try_receive(),
            Some(command_body),
            "and hands it to the worker"
        );

        let report = FetchReport::Done {
            status: 200,
            bytes: 3,
        };
        http.report.publish(&report);
        system.tick(&mut manager, 0);
        assert_eq!(
            manager.state_ref().http.last,
            Some(Tested { report, ms: 0 }),
            "the report the worker published is what the header draws"
        );
    }

    #[test]
    fn a_batch_report_asks_the_worker_for_the_next_row() {
        let http = Box::leak(Box::new(Http::new()));
        let mut system = HttpSystem::new(http);
        let mut manager = DeviceManager::new();
        manager.apply_gateway(Ipv4::from_octets([192, 168, 1, 1]));
        for text in ["http://a.test/", "http://b.test/"] {
            manager.apply_business(BusinessIntent::Http(HttpIntent::Add(
                Url::parse(text).expect("a plain URL"),
            )));
        }

        let first = manager.state_ref().http.candidates[0];
        let second = manager.state_ref().http.candidates[1];
        let started = manager.apply_business(BusinessIntent::Http(HttpIntent::CheckAll));
        assert_eq!(
            started,
            Some(Command::Http(HttpCommand::Get { url: first }))
        );

        http.report.publish(&FetchReport::Done {
            status: 200,
            bytes: 0,
        });
        system.tick(&mut manager, 5);
        assert_eq!(
            http.commands.try_receive(),
            Some(HttpCommand::Get { url: second }),
            "the next row only leaves after the previous report landed"
        );
    }
}
