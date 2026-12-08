//! The HTTP worker's handle and request loop. The transport is injected, so a host test answers
//! without a radio; the ESP client lives in the network feature.

use crate::shared::model::{FetchReport, HttpCommand};
#[cfg(any(feature = "wifi", test))]
use embassy_futures::select::{Either, select};
#[cfg(any(feature = "wifi", test))]
use iot_core::drivers::http::{Client, HttpError, Request, Response};

use super::inbox::{Inbox, Retained};

/// How many requests may wait: a tap is one at a time, so two cover the edge a fast finger
/// makes before the worker answers the first.
pub const COMMAND_SLOTS: usize = 2;

/// The coordinator's handle on the HTTP worker, owned by [`crate::runtime::Runtime`] so the
/// channels live in one place.
pub struct Http {
    /// Coordinator → worker: the request the page asked for.
    pub commands: Inbox<HttpCommand, COMMAND_SLOTS>,
    /// Worker → coordinator: what the last request ended as.
    pub report: Retained<FetchReport>,
}

impl Http {
    pub(crate) const fn new() -> Self {
        Self {
            commands: Inbox::new(),
            report: Retained::new(),
        }
    }
}

/// One request against `client`, bounded by the transport's own timeout and the caller's
/// buffer, as a report the page can draw.
#[cfg(any(feature = "wifi", test))]
pub async fn fetch<C: Client>(client: &mut C, request: &Request, body: &mut [u8]) -> FetchReport {
    match client.execute(request, body).await {
        Ok(Response { status, body }) => FetchReport::Done {
            status: status.0,
            bytes: body.len() as u32,
        },
        Err(error) => FetchReport::Failed(error),
    }
}

/// Serves requests until the link ends: one at a time, and a cancel drops the one in flight.
#[cfg(any(feature = "wifi", test))]
pub async fn run<C: Client>(
    commands: &Inbox<HttpCommand, COMMAND_SLOTS>,
    reports: &Retained<FetchReport>,
    client: &mut C,
    body: &mut [u8],
    linked: impl Fn() -> bool,
) -> ! {
    let mut queued = None;
    loop {
        let command = match queued.take() {
            Some(command) => command,
            None => commands.receive().await,
        };
        let HttpCommand::Get { url } = command else {
            continue;
        };
        let request = Request::get(url.as_str());
        let report = if linked() {
            match select(fetch(client, &request, body), commands.receive()).await {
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
        match report {
            FetchReport::Done { status, bytes } => log::info!("[HTTP] {status} {bytes} B"),
            FetchReport::Failed(error) => log::warn!("[HTTP] failed: {error:?}"),
        }
        reports.publish(&report);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn drive(fake: &mut Fake, body: &mut [u8]) -> FetchReport {
        let request = Request::new(Method::Get, "http://example.com/");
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
        http.commands.publish(HttpCommand::Get {
            url: Url::parse("http://example.com/").expect("a plain URL"),
        });
        http.commands.publish(HttpCommand::Cancel);
        let mut client = Never;
        let mut body = [0u8; 8];
        let mut future = core::pin::pin!(run(
            &http.commands,
            &http.report,
            &mut client,
            &mut body,
            || true
        ));
        poll_once(&mut future);
        assert_eq!(
            http.report.take(),
            Some(FetchReport::Failed(HttpError::Cancelled))
        );
    }

    #[test]
    fn a_cancel_leaves_the_worker_ready_for_the_next_request() {
        let http = Http::new();
        let url = Url::parse("http://example.com/").expect("a plain URL");
        http.commands.publish(HttpCommand::Get { url });
        http.commands.publish(HttpCommand::Cancel);
        let mut client = OncePending { calls: 0 };
        let mut body = [0u8; 8];
        let mut future = core::pin::pin!(run(
            &http.commands,
            &http.report,
            &mut client,
            &mut body,
            || true
        ));
        poll_once(&mut future);
        assert_eq!(
            http.report.take(),
            Some(FetchReport::Failed(HttpError::Cancelled))
        );

        http.commands.publish(HttpCommand::Get { url });
        poll_once(&mut future);
        assert_eq!(
            http.report.take(),
            Some(FetchReport::Done {
                status: 200,
                bytes: 2
            })
        );
    }
}
