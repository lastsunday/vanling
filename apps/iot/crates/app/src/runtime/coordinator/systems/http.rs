//! The HTTP worker's side of a frame: the rows a run still wants out, and the reports back.

use crate::runtime::system::System;
use crate::runtime::workers::Http;
use crate::shared::model::HttpCommand;
use crate::state::DeviceManager;

/// The handle the coordinator drives the HTTP worker through.
pub(crate) struct HttpSystem {
    http: &'static Http,
    seen: u32,
}

impl HttpSystem {
    pub(crate) fn new(http: &'static Http) -> Self {
        Self {
            http,
            seen: http.evicted(),
        }
    }

    /// Nothing on a lane may outlive the frame unnoticed: the count is read where the queue is.
    fn note_evicted(&mut self) {
        let evicted = self.http.evicted();
        if evicted != self.seen {
            log::warn!(
                "[HTTP] the worker was behind: {} command(s) gave up",
                evicted - self.seen
            );
            self.seen = evicted;
        }
    }
}

impl System for HttpSystem {
    /// Lands what came back, then lets every free lane take the next row.
    fn tick(&mut self, manager: &mut DeviceManager, _now_ms: u32) {
        for (lane, handle) in self.http.lanes.iter().enumerate() {
            if let Some(report) = handle.report.take() {
                manager.apply_http(lane as u8, report);
            }
        }
        // Before the dispatch loop: a row asked for again in the frame its predecessor was
        // stopped must not share a lane with the request on its way out.
        if manager.take_http_cancel() {
            for lane in &self.http.lanes {
                lane.commands.publish(HttpCommand::Cancel);
            }
        }
        while let Some(dispatch) = manager.next_http() {
            self.http.lanes[usize::from(dispatch.lane)]
                .commands
                .publish(HttpCommand::Get {
                    row: dispatch.row,
                    url: dispatch.url,
                });
        }
        self.note_evicted();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::intent::{BusinessIntent, HttpIntent};
    use crate::shared::model::{Answer, FetchReport, HTTP_CANDIDATES, HTTP_LANES, Report};
    use alloc::boxed::Box;
    use alloc::vec::Vec;
    use iot_core::drivers::http::Url;
    use iot_core::drivers::network::Ipv4;

    /// A seeded manager with the gateway filled, and the worker behind it.
    fn bench(hosts: &[&str]) -> (&'static Http, HttpSystem, DeviceManager) {
        let http: &'static Http = Box::leak(Box::new(Http::new()));
        let system = HttpSystem::new(http);
        let mut manager = DeviceManager::new();
        manager.apply_gateway(Ipv4::from_octets([192, 168, 1, 1]));
        for text in hosts {
            manager.apply_business(BusinessIntent::Http(HttpIntent::Add(
                Url::parse(text).expect("a plain URL"),
            )));
        }
        (http, system, manager)
    }

    fn sent(http: &Http) -> Vec<HttpCommand> {
        (0..HTTP_LANES)
            .filter_map(|lane| http.lanes[lane].commands.try_receive())
            .collect()
    }

    #[test]
    fn a_check_all_fills_every_free_lane_in_one_frame() {
        let (_, mut system, mut manager) = bench(&[]);
        let http = system.http;
        manager.apply_business(BusinessIntent::Http(HttpIntent::CheckAll));
        system.tick(&mut manager, 5);

        assert_eq!(
            sent(http),
            alloc::vec![
                HttpCommand::Get {
                    row: 0,
                    url: Url::from_ipv4([192, 168, 1, 1]),
                },
                HttpCommand::Get {
                    row: 1,
                    url: Url::parse("http://detectportal.firefox.com/success.txt").expect("seeded"),
                },
                HttpCommand::Get {
                    row: 2,
                    url: Url::parse("http://github.com/").expect("seeded"),
                },
            ],
            "the gateway and the two hosts leave together, lowest row on the lowest lane"
        );
        assert!(manager.state_ref().http.is_batch());
    }

    #[test]
    fn the_rows_beyond_the_lanes_wait_for_one_to_finish() {
        let (_, mut system, mut manager) =
            bench(&["http://a.test/", "http://b.test/", "http://c.test/"]);
        let http = system.http;
        assert_eq!(usize::from(manager.state_ref().http.count), HTTP_CANDIDATES);
        manager.apply_business(BusinessIntent::Http(HttpIntent::CheckAll));
        system.tick(&mut manager, 5);
        assert_eq!(sent(http).len(), HTTP_LANES, "every lane is taken");

        http.lanes[1].report.publish(&Report {
            row: 1,
            answer: Answer::new(
                FetchReport::Done {
                    status: 200,
                    bytes: 4,
                },
                4,
            ),
        });
        system.tick(&mut manager, 9);
        assert_eq!(
            sent(http),
            alloc::vec![HttpCommand::Get {
                row: 4,
                url: Url::parse("http://b.test/").expect("added"),
            }],
            "the lane that landed takes the row that was still waiting"
        );
    }

    #[test]
    fn a_report_lands_in_the_row_its_command_named() {
        let (_, mut system, mut manager) = bench(&["http://a.test/"]);
        let http = system.http;
        manager.apply_business(BusinessIntent::Http(HttpIntent::CheckAll));
        system.tick(&mut manager, 5);

        http.lanes[1].report.publish(&Report {
            row: 1,
            answer: Answer::new(
                FetchReport::Done {
                    status: 200,
                    bytes: 4,
                },
                4,
            ),
        });
        system.tick(&mut manager, 9);

        assert_eq!(
            manager.state_ref().http.results[1].expect("landed").ms,
            4,
            "the row keeps the time the worker measured"
        );
        assert_eq!(manager.state_ref().http.results[0], None);
    }

    #[test]
    fn a_stop_reaches_every_lane_once() {
        let (_, mut system, mut manager) = bench(&["http://a.test/"]);
        let http = system.http;
        manager.apply_business(BusinessIntent::Http(HttpIntent::Get(Url::from_ipv4([
            10, 0, 0, 1,
        ]))));
        system.tick(&mut manager, 1);
        let _ = sent(http);

        manager.apply_business(BusinessIntent::Http(HttpIntent::Stop));
        system.tick(&mut manager, 2);
        assert_eq!(
            sent(http),
            alloc::vec![HttpCommand::Cancel; HTTP_LANES],
            "every lane hears the stop, and an idle one drops it"
        );

        system.tick(&mut manager, 3);
        assert!(sent(http).is_empty(), "the flag is taken once");
    }

    #[test]
    fn a_get_in_the_frame_its_predecessor_is_stopped_waits_for_a_lane_to_clear() {
        let (_, mut system, mut manager) = bench(&[]);
        let http = system.http;
        manager.apply_business(BusinessIntent::Http(HttpIntent::Get(Url::from_ipv4([
            10, 0, 0, 1,
        ]))));
        system.tick(&mut manager, 1);
        let commands = sent(http);
        assert_eq!(commands.len(), 1, "one row, one lane");
        let HttpCommand::Get { row, .. } = commands[0] else {
            panic!("the only request is a get");
        };
        let lane = 0u8;

        manager.apply_business(BusinessIntent::Http(HttpIntent::Stop));
        manager.apply_business(BusinessIntent::Http(HttpIntent::Get(Url::from_ipv4([
            10, 0, 0, 2,
        ]))));
        system.tick(&mut manager, 2);
        assert_eq!(
            sent(http),
            alloc::vec![HttpCommand::Cancel; HTTP_LANES],
            "the new get cannot start while the stopped one is still in the air"
        );

        http.lanes[usize::from(lane)].report.publish(&Report {
            row,
            answer: Answer::new(
                FetchReport::Failed(iot_core::drivers::http::HttpError::Cancelled),
                1,
            ),
        });
        system.tick(&mut manager, 3);
        assert!(
            sent(http).is_empty(),
            "the cancel landed, so the next frame is idle again"
        );
    }
}
