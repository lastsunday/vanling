//! One lane's request loop: one request at a time, and a cancel drops the one in flight. The
//! transport is injected, so a host test answers without a radio.

use alloc::boxed::Box;

use embassy_futures::select::{Either, select};
use embassy_time::Instant;
use iot_core::drivers::http::{Client, HttpError, Request, Response};

use crate::shared::model::{Answer, FetchReport, HttpCommand, Report};

use super::http::COMMAND_SLOTS;
use super::inbox::{Inbox, Retained};

/// A lane's connection and the buffer its answer lands in, opened when a page first asks: a
/// part with no page never pays for lanes it never uses.
pub struct LaneSession<C> {
    pub client: C,
    pub body: Box<[u8]>,
}

/// One request as the worker sends it: a fresh connection for every answer, so a stale socket
/// from the last run cannot make a reachable host look down.
fn get(url: &str) -> Request {
    Request::get(url).header("Connection", "close")
}

/// One request against `client`, bounded by the transport's own timeout and the caller's
/// buffer, as a report the page can draw.
pub async fn fetch<C: Client>(client: &mut C, request: &Request, body: &mut [u8]) -> FetchReport {
    match client.execute(request, body).await {
        Ok(Response { status, body }) => FetchReport::Done {
            status: status.0,
            bytes: body.len() as u32,
        },
        Err(error) => FetchReport::Failed(error),
    }
}

/// Serves one lane until the link ends: one request at a time, and a cancel drops the one in
/// flight.
pub async fn run_lane<C: Client>(
    commands: &Inbox<HttpCommand, COMMAND_SLOTS>,
    reports: &Retained<Report>,
    open: impl FnOnce() -> LaneSession<C>,
    linked: impl Fn() -> bool,
) -> ! {
    let mut session: Option<LaneSession<C>> = None;
    let mut open = Some(open);
    let mut queued = None;
    loop {
        let command = match queued.take() {
            Some(command) => command,
            None => commands.receive().await,
        };
        let HttpCommand::Get { row, url } = command else {
            continue;
        };
        let request = get(url.as_str());
        let started = Instant::now();
        let outcome = if linked() {
            let session =
                session.get_or_insert_with(|| (open.take().expect("one client per lane"))());
            match select(
                fetch(&mut session.client, &request, &mut session.body),
                commands.receive(),
            )
            .await
            {
                Either::First(report) => report,
                Either::Second(HttpCommand::Cancel) => FetchReport::Failed(HttpError::Cancelled),
                Either::Second(next) => {
                    queued = Some(next);
                    FetchReport::Failed(HttpError::Cancelled)
                }
            }
        } else {
            FetchReport::Failed(HttpError::NoLink)
        };
        let ms = started.elapsed().as_millis().min(u32::MAX as u64) as u32;
        match outcome {
            FetchReport::Done { status, bytes } => log::info!("[HTTP] {status} {bytes} B"),
            FetchReport::Failed(error) => log::warn!("[HTTP] failed: {error:?}"),
        }
        reports.publish(&Report {
            row,
            answer: Answer::new(outcome, ms),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::workers::Http;
    use core::future::Future;
    use core::task::{Context, Poll, Waker};
    use iot_core::drivers::http::{HttpError, Method, Status, Url};

    /// Answers on the first poll with whatever the test gave it.
    struct Fake(Result<u16, HttpError>);

    impl Client for Fake {
        async fn execute<'a>(
            &'a mut self,
            _request: &'a Request,
            body: &'a mut [u8],
        ) -> Result<Response<'a>, HttpError> {
            match self.0 {
                Ok(status) => {
                    let (head, _) = body.split_at_mut(2);
                    head.copy_from_slice(b"ok");
                    Ok(Response {
                        status: Status(status),
                        body: head,
                    })
                }
                Err(error) => Err(error),
            }
        }
    }

    /// Never answers, so a cancel is the only thing that can end the request.
    struct Never;

    impl Client for Never {
        async fn execute<'a>(
            &'a mut self,
            _request: &'a Request,
            _body: &'a mut [u8],
        ) -> Result<Response<'a>, HttpError> {
            core::future::pending().await
        }
    }

    /// Hangs on the first request so it can be cancelled; answers the next one.
    struct OncePending {
        calls: u8,
    }

    impl Client for OncePending {
        async fn execute<'a>(
            &'a mut self,
            _request: &'a Request,
            body: &'a mut [u8],
        ) -> Result<Response<'a>, HttpError> {
            self.calls += 1;
            if self.calls == 1 {
                core::future::pending().await
            }
            let (head, _) = body.split_at_mut(2);
            head.copy_from_slice(b"ok");
            Ok(Response {
                status: Status(200),
                body: head,
            })
        }
    }

    fn body() -> Box<[u8]> {
        alloc::vec![0u8; 8].into_boxed_slice()
    }

    #[test]
    fn a_request_asks_the_server_to_close_the_connection() {
        assert_eq!(
            get("http://a.test/").headers,
            [("Connection".into(), "close".into())]
        );
    }

    fn drive(fake: &mut Fake, body: &mut [u8]) -> FetchReport {
        let request = Request::new(Method::Get, "http://a.test/");
        let mut future = core::pin::pin!(fetch(fake, &request, body));
        let mut cx = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(report) => report,
            Poll::Pending => panic!("the fake answers on the first poll"),
        }
    }

    fn poll_once<F: Future>(future: &mut core::pin::Pin<&mut F>) {
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(future.as_mut().poll(&mut cx), Poll::Pending));
    }

    fn lands(landed: Option<Report>, row: u8, outcome: FetchReport) {
        let report = landed.expect("a report landed");
        assert_eq!(report.row, row);
        assert_eq!(report.answer.outcome, outcome);
    }

    #[test]
    fn a_done_report_carries_the_status_and_the_bytes_read() {
        let mut fake = Fake(Ok(200));
        assert_eq!(
            drive(&mut fake, &mut [0u8; 8]),
            FetchReport::Done {
                status: 200,
                bytes: 2
            }
        );
    }

    #[test]
    fn a_refusal_keeps_the_reason_the_transport_gave() {
        let mut fake = Fake(Err(HttpError::Connect));
        assert_eq!(
            drive(&mut fake, &mut [0u8; 8]),
            FetchReport::Failed(HttpError::Connect)
        );
    }

    #[test]
    fn a_cancel_drops_the_request_in_flight() {
        let http = Http::new();
        let lane = &http.lanes[0];
        lane.commands.publish(HttpCommand::Get {
            row: 1,
            url: Url::parse("http://a.test/").expect("a plain URL"),
        });
        lane.commands.publish(HttpCommand::Cancel);
        let mut future = core::pin::pin!(run_lane(
            &lane.commands,
            &lane.report,
            || LaneSession {
                client: Never,
                body: body()
            },
            || true
        ));
        poll_once(&mut future);
        lands(
            lane.report.take(),
            1,
            FetchReport::Failed(HttpError::Cancelled),
        );
    }

    #[test]
    fn a_cancel_leaves_the_lane_ready_for_the_next_request() {
        let http = Http::new();
        let lane = &http.lanes[0];
        let url = Url::parse("http://a.test/").expect("a plain URL");
        lane.commands.publish(HttpCommand::Get { row: 0, url });
        lane.commands.publish(HttpCommand::Cancel);
        let mut future = core::pin::pin!(run_lane(
            &lane.commands,
            &lane.report,
            || LaneSession {
                client: OncePending { calls: 0 },
                body: body()
            },
            || true
        ));
        poll_once(&mut future);
        lands(
            lane.report.take(),
            0,
            FetchReport::Failed(HttpError::Cancelled),
        );

        lane.commands.publish(HttpCommand::Get { row: 2, url });
        poll_once(&mut future);
        lands(
            lane.report.take(),
            2,
            FetchReport::Done {
                status: 200,
                bytes: 2,
            },
        );
    }

    #[test]
    fn a_lane_with_no_link_answers_without_opening_its_client() {
        let http = Http::new();
        let lane = &http.lanes[0];
        lane.commands.publish(HttpCommand::Get {
            row: 3,
            url: Url::empty(),
        });
        let mut future = core::pin::pin!(run_lane(
            &lane.commands,
            &lane.report,
            || -> LaneSession<Never> { panic!("opened without a link") },
            || false
        ));
        poll_once(&mut future);
        lands(
            lane.report.take(),
            3,
            FetchReport::Failed(HttpError::NoLink),
        );
    }
}
