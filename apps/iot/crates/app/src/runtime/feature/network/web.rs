//! The HTTP page on either host: one serve loop, one socket count, and the routes the SPA uses.
//! The station's sockets speak TLS; the setup access point's stay plain.

use crate::assets::AP_PREFIX;
use crate::shared::intent::{BusinessIntent, Intent, NetworkIntent};
use crate::shared::snapshot::STATE_BYTES;
use crate::web::route::{Action, RequestFacts, route};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use embassy_futures::join::join_array;
use embassy_futures::select::{Either, select};
use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use iot_core::drivers::network::{ApList, Ssid};
use iot_core::provision::{
    PIECE_BYTES, ParseError, Piece, Request, Response, ScanJson, Status, scan_json_row,
    setup_ap_ssid,
};
use iot_core::web::{HTTP_PORT, HTTPS_PORT, Method, WebConfig};

use super::LinkWatch;
use super::close::{self, settled};
use super::is_reboot;
use super::limits::{STA_PAGE_SOCKETS, STA_RX_BYTES, STA_TX_BYTES};
#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
use super::remote;
use super::request_reboot;
use super::tls::{self, Stream};
use super::ws::{self, Lane};
#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
use crate::runtime::feature::remote::hub::Form;

pub(super) const REQUEST_BYTES: usize = 2_048;
/// A probe that sends nothing must not own a socket for long; closing at 1 s cut real requests
/// under a burst (`curl`: `Empty reply from server`).
pub(super) const FIRST_REQUEST: Duration = Duration::from_secs(3);
/// Chrome preconnects while the address is typed and reuses that socket for the navigation, so
/// a first request can land seconds after the accept (`[实测]` 2.9 s; the 3 s close left the
/// phone with `ERR_EMPTY_RESPONSE`). The access point has the sockets to hold them.
const SETUP_FIRST_REQUEST: Duration = Duration::from_secs(10);
/// Longer than the SPA's state stream, so a socket is reused rather than reopened.
const KEEP_ALIVE_IDLE: Duration = Duration::from_secs(2);
/// A peer that stops reading still ACKs and one that stops ACKing blocks `write` forever, so
/// the answer gets its own cap (`[实测]` 30 s completes two rounds of six bundles 12/12). A
/// socket timeout would also abort idle connections and RST them (`@/records/iot/webui.md`).
const ANSWER_BUDGET: Duration = Duration::from_secs(30);
/// A handshake that misses this window is dropped so the listener comes back.
pub(super) const ARM_WINDOW: Duration = Duration::from_secs(4);
/// The TLS handshake is two round trips and a P-256 signature on the part; the request that
/// follows it keeps the short guard.
const HANDSHAKE_BUDGET: Duration = Duration::from_secs(10);
pub(super) const SUSPEND_POLL: Duration = Duration::from_millis(250);
const LEAVE_GRACE: Duration = Duration::from_secs(2);
/// The state document plus the hello and session bodies; recording entries can take the
/// worst-case state up to `STATE_BYTES`.
const SCRATCH_BYTES: usize = STATE_BYTES;

/// Created per mount: a read from an earlier access point must not fire the next one's idle
/// timeout.
pub struct PageRead(Signal<CriticalSectionRawMutex, ()>);

impl PageRead {
    pub const fn new() -> Self {
        Self(Signal::new())
    }

    pub async fn wait(&self) {
        self.0.wait().await;
    }

    fn signal(&self) {
        self.0.signal(());
    }
}

impl Default for PageRead {
    fn default() -> Self {
        Self::new()
    }
}

/// The socket buffers outlive one mount: a link that re-associates rebuilds the page server,
/// and allocating them again would leak a socket's worth per reconnect.
pub(super) struct PageBuffers<const N: usize, const RX: usize, const TX: usize> {
    rx: Vec<Box<[u8]>>,
    tx: Vec<Box<[u8]>>,
}

pub(super) type StationBuffers =
    PageBuffers<{ STA_PAGE_SOCKETS }, { STA_RX_BYTES }, { STA_TX_BYTES }>;

impl<const N: usize, const RX: usize, const TX: usize> PageBuffers<N, RX, TX> {
    pub(super) fn new() -> Self {
        Self {
            rx: (0..N)
                .map(|_| alloc::vec![0u8; RX].into_boxed_slice())
                .collect(),
            tx: (0..N)
                .map(|_| alloc::vec![0u8; TX].into_boxed_slice())
                .collect(),
        }
    }
}

/// Which ports and stream kinds a page pool listens on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Site {
    Setup,
    Station(WebConfig),
}

impl Site {
    fn is_setup(self) -> bool {
        matches!(self, Self::Setup)
    }

    fn listener(self, index: usize) -> (u16, bool) {
        match self {
            Self::Setup => (HTTP_PORT, false),
            Self::Station(web) if web.http && web.https && !web.redirect => {
                if index.is_multiple_of(2) {
                    (HTTPS_PORT, true)
                } else {
                    (HTTP_PORT, false)
                }
            }
            Self::Station(web) if web.https => (HTTPS_PORT, true),
            Self::Station(_) => (HTTP_PORT, false),
        }
    }
}

/// `site` names the setup access point or the station listeners.
pub(super) async fn serve<const N: usize, const RX: usize, const TX: usize>(
    buffers: &mut PageBuffers<N, RX, TX>,
    stack: Stack<'_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    page_read: Option<&PageRead>,
    site: Site,
) -> ! {
    let setup = site.is_setup();
    let name = setup_ap_ssid(AP_PREFIX, mac);
    // Every buffer is heap-backed: sixteen sockets of this size would otherwise sit in the
    // network task's static pool, which is counted against the main stack.
    let mut sockets: [TcpSocket<'_>; N] = {
        let slots: Vec<TcpSocket<'_>> = buffers
            .rx
            .iter_mut()
            .zip(buffers.tx.iter_mut())
            .map(|(rx, tx)| {
                let mut socket = TcpSocket::new(stack, &mut rx[..], &mut tx[..]);
                // The answer is written as fast as the part can encrypt it; waiting for a
                // full segment only adds a flight of round trips to every turn.
                socket.set_nagle_enabled(false);
                socket
            })
            .collect();
        match slots.try_into() {
            Ok(sockets) => sockets,
            Err(_) => unreachable!("the socket count is a constant"),
        }
    };

    // One future per socket: a serial loop lets smoltcp reset the SYNs that arrive while the
    // only listener answers. Each is boxed: sixteen of them inline are ~125 KB of the main
    // stack in the caller's frame, which is more than this part has.
    let mut index = 0;
    let lanes: [Pin<Box<dyn Future<Output = ()> + '_>>; N] = sockets.each_mut().map(|socket| {
        let (port, tls_on) = site.listener(index);
        index += 1;
        Box::pin(serve_socket(
            socket, mac, watch, &name, page_read, setup, port, tls_on,
        )) as Pin<Box<dyn Future<Output = ()> + '_>>
    });
    let _ = join_array(lanes).await;
    unreachable!("a page server only ends when the caller drops it")
}

#[allow(clippy::too_many_arguments)]
async fn serve_socket(
    socket: &mut TcpSocket<'_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    name: &Ssid,
    page_read: Option<&PageRead>,
    setup: bool,
    port: u16,
    tls_on: bool,
) {
    loop {
        // The page can stop the server without touching the radio; the answer in flight
        // finishes first.
        if !watch.serving() {
            if !settled(socket.state()) {
                socket.abort();
            }
            Timer::after(SUSPEND_POLL).await;
            continue;
        }
        // A lost SYN-ACK leaves the socket in `SynReceived`, where smoltcp ignores the
        // retransmitted SYN and `listen` answers `InvalidState`.
        if !settled(socket.state()) {
            log::debug!(
                "[WEB] a socket left in {:?} is reset so it can listen again",
                socket.state()
            );
            socket.abort();
        }
        match select(Timer::after(ARM_WINDOW), socket.accept(port)).await {
            Either::First(()) | Either::Second(Err(_)) => continue,
            Either::Second(Ok(())) => {
                log::debug!("[WEB] accepted from {:?}", socket.remote_endpoint());
            }
        }
        // The read timeouts below close gracefully; only a peer that stops acknowledging data
        // reaches `ANSWER_BUDGET`.
        let mut served = 0;
        let mut intent = None;
        let mut reboot = false;
        let secure = tls::secure_config(watch, tls_on);
        let Some(mut stream) = Stream::new(socket, secure.as_ref()) else {
            log::warn!("[WEB] a TLS session would not start; the socket is dropped");
            socket.abort();
            continue;
        };
        loop {
            // A WebSocket session outlives any answer budget, so the bound lives inside the
            // request path, around the writes only.
            let Some(answered) =
                answer(&mut stream, mac, watch, name, page_read, setup, served).await
            else {
                break;
            };
            served += 1;
            intent = answered.intent;
            reboot = answered.reboot;
            if intent.is_some() || reboot || !answered.keep || !watch.serving() {
                break;
            }
        }
        match close::settle(socket).await {
            Ok(()) => log::debug!("[WEB] the connection settled"),
            Err(error) => log::warn!("[WEB] an answer did not finish: {error:?}"),
        }
        if let Some(intent) = intent {
            let join = matches!(intent, BusinessIntent::Network(NetworkIntent::Join(_)));
            if join {
                log::info!("[WEB] the page named a network, so the link is joining it");
                Timer::after(LEAVE_GRACE).await;
            }
            watch.bus().send(Intent::Remote(intent)).await;
            if join {
                core::future::pending::<()>().await;
            }
        }
        if reboot {
            request_reboot(watch.bus()).await;
        }
    }
}

/// `intent` is a network join deferred until the answer settles; `reboot` asks the system
/// boundary to reset only after that settle too.
struct Answered {
    keep: bool,
    intent: Option<BusinessIntent>,
    reboot: bool,
}

async fn answer(
    stream: &mut Stream<'_, '_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    name: &Ssid,
    page_read: Option<&PageRead>,
    setup: bool,
    served: usize,
) -> Option<Answered> {
    // Behind a box because every socket's `answer` future lives in the same static pool.
    let mut bytes = alloc::vec![0u8; REQUEST_BYTES];
    let mut piece = alloc::vec![0u8; PIECE_BYTES];
    let mut scratch = alloc::vec![0u8; SCRATCH_BYTES];
    // The access point's first request waits for a phone that preconnected; the console keeps the
    // short guard so a silent probe cannot hold one of its sockets. A TLS handshake runs inside
    // the first read and gets its own, longer budget.
    let idle = match (served, setup, stream.is_handshaking()) {
        (0, _, true) => HANDSHAKE_BUDGET,
        (0, true, _) => SETUP_FIRST_REQUEST,
        (0, false, _) => FIRST_REQUEST,
        _ => KEEP_ALIVE_IDLE,
    };
    let deadline = Instant::now() + idle;
    let mut filled = 0;
    let picked = Instant::now();
    let request = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.as_ticks() == 0 {
            log::debug!(
                "[WEB] no request within {idle:?} on the connection from {:?}",
                stream.remote()
            );
            return None;
        }
        match with_timeout(left, stream.read(&mut bytes[filled..])).await {
            Err(_) => {
                log::debug!(
                    "[WEB] no request within {idle:?} on the connection from {:?}",
                    stream.remote()
                );
                return None;
            }
            Ok(Ok(0)) => {
                log::debug!(
                    "[WEB] the peer closed before sending a request, from {:?}",
                    stream.remote()
                );
                return None;
            }
            Ok(Ok(read)) => filled += read,
            Ok(Err(())) => {
                log::debug!(
                    "[WEB] a request would not be read after {} ms from {:?}",
                    picked.elapsed().as_millis(),
                    stream.remote()
                );
                return None;
            }
        }

        match Request::parse(&bytes[..filled]) {
            Ok(request) => break request,
            Err(ParseError::Incomplete) => {
                if filled == bytes.len() {
                    log::warn!("[WEB] a request filled the buffer without ending");
                    return None;
                }
            }
            Err(ParseError::Malformed) => {
                log::warn!("[WEB] a request line did not parse, so it was refused");
                watch.note_served();
                let refused = Response::text(Status::BadRequest, "malformed request");
                let size = send_answer(stream, &refused, &mut piece, true).await;
                log::debug!(
                    "[WEB] a malformed request -> {:?}, {} B, {} ms, close, from {:?}",
                    Status::BadRequest,
                    size,
                    picked.elapsed().as_millis(),
                    stream.remote(),
                );
                return Some(Answered {
                    keep: false,
                    intent: None,
                    reboot: false,
                });
            }
        }
    };
    let read_ms = picked.elapsed().as_millis();
    watch.note_served();

    // The generation is read before the list: `complete()` happens after `publish()`, so a
    // generation of N promises a list from round N or later, never an older one.
    let generation = watch.network().scan.generation();
    let scanned = watch.network().scan.peek();
    let aps = scanned.unwrap_or_default();
    let state = watch.state();
    let keep_open = request.keep_alive(served);
    let cert = state.as_ref().and_then(|state| state.cert);
    let context = RequestFacts {
        setup,
        key: watch.key(),
        name: name.as_bytes(),
        mac,
        device: watch.device(),
        state: state.as_ref(),
        scan: scanned.as_ref(),
        scan_generation: generation,
        heap_free: watch.heap_free(),
        cert,
        web: tls::effective_web(watch.web()),
        tls: cfg!(feature = "tls"),
    };
    if request.method == Method::Get && request.path == "/ws" {
        watch.note_served();
        ws::serve(stream, &request, watch, &context, Lane::Control).await;
        return None;
    }
    #[cfg(any(
        feature = "remote-mirror",
        feature = "remote-semantic",
        feature = "remote-scene"
    ))]
    if request.method == Method::Get
        && let Some(form) = remote_form(request.path)
    {
        watch.note_served();
        remote::serve(stream, &request, watch, form).await;
        return None;
    }
    // The camera rides its own connection: a JPEG write must never queue in front of a sample.
    if request.method == Method::Get && request.path == "/ws/video" {
        watch.note_served();
        ws::serve(stream, &request, watch, &context, Lane::Video).await;
        return None;
    }
    if request.method == Method::Get
        && request.path == "/ca.der"
        && let Some(anchor) = watch.anchor()
    {
        // The page explains that `getUserMedia` needs the anchor; the bytes are the CA this
        // boot is serving, so a regenerated anchor downloads without a rebuild.
        let response = Response::bytes("application/x-x509-ca-cert", &anchor);
        let size = send_answer(stream, &response, &mut piece, !keep_open).await;
        log::debug!(
            "[WEB] the certificate anchor -> {} B, from {:?}",
            size,
            stream.remote()
        );
        return Some(Answered {
            keep: keep_open,
            intent: None,
            reboot: false,
        });
    }
    let mut reboot = false;
    let (keep, intent, status, size) = match route(&request, &mut scratch, &context) {
        Action::Reply(reply) => {
            let mut deferred = None;
            if let Some(intent) = reply.intent {
                if is_reboot(&intent) {
                    reboot = true;
                } else if matches!(intent, BusinessIntent::Network(NetworkIntent::Join(_))) {
                    deferred = Some(intent);
                } else {
                    watch.bus().send(Intent::Remote(intent)).await;
                }
            }
            let size = match with_timeout(
                ANSWER_BUDGET,
                send_answer(stream, &reply.response, &mut piece, !keep_open),
            )
            .await
            {
                Ok(size) => size,
                Err(_) => {
                    log::warn!("[WEB] a write overran {ANSWER_BUDGET:?}, so the socket was reset");
                    stream.abort();
                    return None;
                }
            };
            (keep_open, deferred, reply.response.status, size)
        }
        Action::Scan(response) => {
            let scanned = with_timeout(ANSWER_BUDGET, async {
                match send_head(stream, &response, &mut piece, true).await {
                    Some(head) => head + send_scan(stream, &aps, &mut piece).await,
                    None => 0,
                }
            })
            .await;
            let size = match scanned {
                Ok(size) => size,
                Err(_) => {
                    log::warn!("[WEB] a scan stream overran {ANSWER_BUDGET:?}");
                    stream.abort();
                    return None;
                }
            };
            // The scan stream is written with `Connection: close`.
            (false, None, response.status, size)
        }
    };
    log::debug!(
        "[WEB] {:?} {} -> {:?}, {} B, {} ms (request in {} ms), {}, from {:?}",
        request.method,
        request.path,
        status,
        size,
        picked.elapsed().as_millis(),
        read_ms,
        if keep { "keep-alive" } else { "close" },
        stream.remote(),
    );
    if let Some(page_read) = page_read {
        page_read.signal();
    }
    Some(Answered {
        keep,
        intent,
        reboot,
    })
}

pub(super) async fn send_answer(
    stream: &mut Stream<'_, '_>,
    response: &Response<'_>,
    piece: &mut [u8],
    close: bool,
) -> usize {
    let Some(head) = send_head(stream, response, piece, close).await else {
        return 0;
    };
    head + send(stream, response.body()).await
}

async fn send_head(
    stream: &mut Stream<'_, '_>,
    response: &Response<'_>,
    piece: &mut [u8],
    close: bool,
) -> Option<usize> {
    let Some(head) = response.write_head(piece, close) else {
        log::warn!("[WEB] a response head did not fit {PIECE_BYTES} B");
        return None;
    };
    let sent = send(stream, &piece[..head]).await;
    (sent == head).then_some(sent)
}

async fn send_scan(stream: &mut Stream<'_, '_>, aps: &ApList, piece: &mut [u8]) -> usize {
    let mut sent = 0;
    for next in ScanJson::new(aps) {
        match next {
            Piece::Static(bytes) => sent += send(stream, bytes).await,
            Piece::Row { ap, saved } => {
                let Some(row) = scan_json_row(&ap, saved, piece) else {
                    log::warn!("[WEB] a scan row did not fit {PIECE_BYTES} B");
                    return sent;
                };
                sent += send(stream, &piece[..row]).await;
            }
        }
    }
    sent
}

async fn send(stream: &mut Stream<'_, '_>, mut bytes: &[u8]) -> usize {
    let mut sent = 0;
    while !bytes.is_empty() {
        match stream.write(bytes).await {
            Ok(0) => {
                log::warn!("[WEB] an answer stopped {} B short", bytes.len());
                break;
            }
            Ok(written) => {
                bytes = &bytes[written..];
                sent += written;
            }
            Err(()) => {
                log::warn!("[WEB] an answer stopped {} B short", bytes.len());
                break;
            }
        }
    }
    sent
}

#[cfg(any(
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
fn remote_form(path: &str) -> Option<Form> {
    match path {
        #[cfg(feature = "remote-mirror")]
        "/ws/mirror" => Some(Form::Mirror),
        #[cfg(feature = "remote-semantic")]
        "/ws/semantic" => Some(Form::Semantic),
        #[cfg(feature = "remote-scene")]
        "/ws/scene" => Some(Form::Scene),
        _ => None,
    }
}

#[cfg(all(
    test,
    any(
        feature = "remote-mirror",
        feature = "remote-semantic",
        feature = "remote-scene"
    )
))]
mod tests {
    use super::*;

    #[test]
    fn the_legacy_websocket_stays_on_its_control_lane_and_remote_paths_are_exact() {
        assert!(remote_form("/ws").is_none());
        assert!(remote_form("/ws/").is_none());
        assert!(remote_form("/ws/mirror/").is_none());
        assert!(remote_form("/ws/scene?x=1").is_none());
        assert_eq!(
            cfg!(feature = "remote-mirror"),
            remote_form("/ws/mirror").is_some()
        );
        assert_eq!(
            cfg!(feature = "remote-semantic"),
            remote_form("/ws/semantic").is_some()
        );
        assert_eq!(
            cfg!(feature = "remote-scene"),
            remote_form("/ws/scene").is_some()
        );
    }
}
