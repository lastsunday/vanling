//! The HTTP client the link's stack carries: one connection per lane, plain HTTP only. The
//! request vocabulary is `iot_core::drivers::http`; this file is where `reqwless` lives.

use alloc::boxed::Box;
use alloc::vec::Vec;

use embassy_futures::join::join_array;
use embassy_net::Stack;
use embassy_net::dns::DnsSocket;
use embassy_net::tcp::client::{TcpClient, TcpClientState};
use embassy_time::{Duration, with_timeout};
use iot_core::drivers::http::{Client, HttpError, Method, Request, Response, Status};
use reqwless::Error as WireError;
use reqwless::client::HttpClient;
use reqwless::request::{Method as WireMethod, RequestBuilder};

use crate::runtime::workers::http_lane::{LaneSession, run_lane};
use crate::runtime::workers::{HttpLane, Network};
use crate::shared::model::HTTP_LANES;

/// Header and body share this buffer: the answer cannot grow past it.
const RESPONSE_BYTES: usize = 1536;

/// One request, connection and answer included. Four lanes make two waves at worst, so a
/// check-all gives up in about twice this.
const TIMEOUT: Duration = Duration::from_secs(5);

const TX_BYTES: usize = 1024;
const RX_BYTES: usize = 1024;

/// Serves the page's requests on the link's stack: one lane per request that may be in flight,
/// each opening its connection when a page first asks it for one.
pub(super) async fn serve(stack: Stack<'static>, network: &'static Network) -> ! {
    let lanes: [_; HTTP_LANES] =
        core::array::from_fn(|index| lane(stack, &network.http.lanes[index]));
    join_array(lanes).await;
    unreachable!("a lane loops until the link ends")
}

async fn lane(stack: Stack<'static>, handle: &'static HttpLane) {
    run_lane(
        &handle.commands,
        &handle.report,
        || Transport::open(stack),
        || stack.config_v4().is_some(),
    )
    .await
}

/// The link's transport, as the request layer sees it.
struct Transport {
    tcp: TcpClient<'static, 1, TX_BYTES, RX_BYTES>,
    dns: DnsSocket<'static>,
}

impl Transport {
    /// One connection slot and one answer buffer, leaked once per lane. The first command opens
    /// them, so a part with no page never pays for four sockets it never uses.
    fn open(stack: Stack<'static>) -> LaneSession<Self> {
        let state: &'static TcpClientState<1, TX_BYTES, RX_BYTES> =
            Box::leak(Box::new(TcpClientState::new()));
        LaneSession {
            client: Self {
                tcp: TcpClient::new(stack, state),
                dns: DnsSocket::new(stack),
            },
            body: alloc::vec![0u8; RESPONSE_BYTES].into_boxed_slice(),
        }
    }
}

impl Client for Transport {
    async fn execute<'a>(
        &'a mut self,
        request: &'a Request,
        body: &'a mut [u8],
    ) -> Result<Response<'a>, HttpError> {
        with_timeout(TIMEOUT, self.request(request, body))
            .await
            .unwrap_or(Err(HttpError::Timeout))
    }
}

impl Transport {
    async fn request<'a>(
        &'a mut self,
        request: &'a Request,
        body: &'a mut [u8],
    ) -> Result<Response<'a>, HttpError> {
        // Declared before the client so the header slice outlives the connection borrow.
        let mut headers = Vec::with_capacity(request.headers.len());
        for (name, value) in &request.headers {
            headers.push((name.as_str(), value.as_str()));
        }
        let mut client = HttpClient::new(&self.tcp, &self.dns);
        let mut handle = client
            .request(method(request.method), &request.url)
            .await
            .map_err(map_error)?;
        if !headers.is_empty() {
            handle = handle.headers(&headers);
        }
        let (status, body) = if request.body.is_empty() {
            let response = handle.send(body).await.map_err(map_error)?;
            let status = Status(response.status.0);
            let body = response.body().read_to_end().await.map_err(map_error)?;
            (status, body)
        } else {
            let mut builder = handle.body(&request.body[..]);
            let response = builder.send(body).await.map_err(map_error)?;
            let status = Status(response.status.0);
            let body = response.body().read_to_end().await.map_err(map_error)?;
            (status, body)
        };
        Ok(Response { status, body })
    }
}

const fn method(method: Method) -> WireMethod {
    match method {
        Method::Get => WireMethod::GET,
        Method::Post => WireMethod::POST,
        Method::Put => WireMethod::PUT,
        Method::Patch => WireMethod::PATCH,
        Method::Delete => WireMethod::DELETE,
        Method::Head => WireMethod::HEAD,
    }
}

fn map_error(error: WireError) -> HttpError {
    match error {
        WireError::Dns => HttpError::Dns,
        WireError::InvalidUrl(_) => HttpError::BadUrl,
        WireError::BufferTooSmall => HttpError::TooSmall,
        WireError::Network(_) => HttpError::Connect,
        _ => HttpError::Io,
    }
}
