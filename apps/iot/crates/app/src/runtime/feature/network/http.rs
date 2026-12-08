//! The HTTP client the link's stack carries: one request at a time, plain HTTP only. The
//! request vocabulary is `iot_core::drivers::http`; this file is where `reqwless` lives.

use alloc::boxed::Box;
use alloc::vec::Vec;

use embassy_net::Stack;
use embassy_net::dns::DnsSocket;
use embassy_net::tcp::client::{TcpClient, TcpClientState};
use embassy_time::{Duration, with_timeout};
use iot_core::drivers::http::{Client, HttpError, Method, Request, Response, Status};
use reqwless::Error as WireError;
use reqwless::client::HttpClient;
use reqwless::request::{Method as WireMethod, RequestBuilder};

use crate::runtime::workers::Network;
use crate::runtime::workers::run;

/// Header and body share this buffer: the answer cannot grow past it.
const RESPONSE_BYTES: usize = 1536;

/// One request, connection and answer included.
const TIMEOUT: Duration = Duration::from_secs(15);

/// The link's own sockets: one request at a time, so one connection is enough.
const CONNECTIONS: usize = 1;
const TX_BYTES: usize = 1024;
const RX_BYTES: usize = 1024;

/// Serves the page's requests on the link's stack until the link ends.
pub(super) async fn serve(stack: Stack<'static>, network: &'static Network) -> ! {
    let state: &'static TcpClientState<CONNECTIONS, TX_BYTES, RX_BYTES> =
        Box::leak(Box::new(TcpClientState::new()));
    let mut client = EspHttp {
        tcp: TcpClient::new(stack, state),
        dns: DnsSocket::new(stack),
    };
    let body: &'static mut [u8] = Box::leak(Box::new([0u8; RESPONSE_BYTES]));
    run(
        &network.http.commands,
        &network.http.report,
        &mut client,
        &mut *body,
        || stack.config_v4().is_some(),
    )
    .await
}

/// The link's transport, as the request layer sees it.
struct EspHttp {
    tcp: TcpClient<'static, CONNECTIONS, TX_BYTES, RX_BYTES>,
    dns: DnsSocket<'static>,
}

impl Client for EspHttp {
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

impl EspHttp {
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
