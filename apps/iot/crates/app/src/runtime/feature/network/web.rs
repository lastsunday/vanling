//! The HTTP page on either host: one serve loop, one socket count, and the routes the SPA uses.
//! The station's sockets speak TLS; the setup access point's stay plain.

use crate::shared::intent::Intent;
use crate::state::NetworkCommand;
#[cfg(feature = "tls")]
use crate::web::route::CertInfo;
use crate::web::route::{Action, RequestFacts, route};
use alloc::boxed::Box;
use core::future::Future;
use core::pin::Pin;
use embassy_futures::join::join_array;
use embassy_futures::select::{Either, select};
use embassy_net::Stack;
use embassy_net::tcp::TcpSocket;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use iot_core::drivers::network::ApList;
use iot_core::provision::{
    PIECE_BYTES, ParseError, Piece, Request, Response, ScanJson, Status, scan_json_row,
};
use iot_core::web::HTTP_PORT;

use super::LinkWatch;
use super::close::{self, settled};

#[cfg(feature = "tls")]
use super::tls;

const REQUEST_BYTES: usize = 2_048;
/// A probe that sends nothing must not own a socket for long; closing at 1 s cut real requests
/// under a burst (`curl`: `Empty reply from server`).
const FIRST_REQUEST: Duration = Duration::from_secs(3);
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
const ARM_WINDOW: Duration = Duration::from_secs(4);
/// The TLS handshake is two round trips and an ECDSA signature on the part; the request that
/// follows it keeps the short guard.
const HANDSHAKE_BUDGET: Duration = Duration::from_secs(10);
const SUSPEND_POLL: Duration = Duration::from_millis(250);
const LEAVE_GRACE: Duration = Duration::from_secs(2);
/// The state document plus the hello and session bodies.
const SCRATCH_BYTES: usize = 1_024;
/// Chrome opens six connections per host, and the phone's captive probe lands here too;
/// smoltcp has no accept backlog, so a SYN without a free listener is an RST. Thirteen is what
/// esp-idf's captive portal example runs.
#[cfg(feature = "esp32s3")]
pub(super) const PAGE_SOCKETS: usize = 13;
/// Three TLS connections is what the C6's 184 KiB heap carries beside the drivers.
#[cfg(feature = "esp32c6")]
pub(super) const PAGE_SOCKETS: usize = 3;
/// Sixteen sockets are the S3's burst allowance: every buffer comes from the 6 MiB PSRAM heap,
/// and a console load plus its state stream never needs more than a handful at once.
#[cfg(feature = "esp32s3")]
pub(super) const STA_PAGE_SOCKETS: usize = 16;
/// Three TLS connections is what the C6's 184 KiB heap carries beside the drivers.
#[cfg(feature = "esp32c6")]
pub(super) const STA_PAGE_SOCKETS: usize = 3;
pub(super) const PAGE_RX_BYTES: usize = 1_460;
/// The setup entry is one 3.5 KB document with its script inlined, so one segment is enough.
pub(super) const PAGE_TX_BYTES: usize = 1_460;
/// A TLS record may be up to one fragment, so the socket buffer has to hold a whole one: the
/// page's own answer and the peer's ACK window both ride on this size
/// (`@/records/iot/https-ws.md`).
#[cfg(all(feature = "tls", feature = "esp32s3"))]
pub(super) const STA_RX_BYTES: usize = 12 * 1_024;
/// The C6's records are 4 KiB and its heap is DRAM, so the socket keeps only a record's worth.
#[cfg(all(feature = "tls", feature = "esp32c6"))]
pub(super) const STA_RX_BYTES: usize = 4 * 1_024;
#[cfg(not(feature = "tls"))]
pub(super) const STA_RX_BYTES: usize = 1_460;
/// Both the delayed-ACK stall and the record count scale with this: four 4 KiB buffers gave
/// 35-46 KB/s, and a TLS record does not fit one 4 KiB buffer at all.
#[cfg(all(feature = "tls", feature = "esp32s3"))]
pub(super) const STA_TX_BYTES: usize = 24 * 1_024;
#[cfg(all(feature = "tls", feature = "esp32c6"))]
pub(super) const STA_TX_BYTES: usize = 6 * 1_024;
#[cfg(not(feature = "tls"))]
pub(super) const STA_TX_BYTES: usize = 4 * 1_460;

#[cfg(feature = "tls")]
type SecureConfig = alloc::sync::Arc<rustls::ServerConfig>;
/// A build with no TLS has nothing to hand the stream, but the serve loop stays one shape.
#[cfg(not(feature = "tls"))]
type SecureConfig = ();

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

/// One accepted connection, before and after the TLS handshake.
pub(super) enum Stream<'s, 'b> {
    Plain(&'s mut TcpSocket<'b>),
    #[cfg(feature = "tls")]
    Tls(tls::TlsStream<'s, 'b>),
}

impl<'s, 'b> Stream<'s, 'b> {
    fn new(socket: &'s mut TcpSocket<'b>, secure: Option<&SecureConfig>) -> Option<Self> {
        #[cfg(feature = "tls")]
        if let Some(config) = secure {
            return tls::TlsStream::new(socket, config).ok().map(Stream::Tls);
        }
        #[cfg(not(feature = "tls"))]
        let _ = secure;
        Some(Stream::Plain(socket))
    }

    pub(super) async fn read(&mut self, out: &mut [u8]) -> Result<usize, ()> {
        match self {
            Self::Plain(socket) => socket.read(out).await.map_err(|_| ()),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.read(out).await.map_err(|_| ()),
        }
    }

    pub(super) async fn write(&mut self, bytes: &[u8]) -> Result<usize, ()> {
        match self {
            Self::Plain(socket) => socket.write(bytes).await.map_err(|_| ()),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.write(bytes).await.map_err(|_| ()),
        }
    }

    fn abort(&mut self) {
        match self {
            Self::Plain(socket) => socket.abort(),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.abort(),
        }
    }

    fn remote(&self) -> Option<embassy_net::IpEndpoint> {
        match self {
            Self::Plain(socket) => socket.remote_endpoint(),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.remote_endpoint(),
        }
    }

    /// Bytes the peer has not acknowledged yet.
    pub(super) fn send_queue(&self) -> usize {
        match self {
            Self::Plain(socket) => socket.send_queue(),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.send_queue(),
        }
    }

    /// Free room in the socket's send buffer, which is what a write can enqueue without
    /// waiting for an acknowledgement.
    pub(super) fn send_capacity(&self) -> usize {
        match self {
            Self::Plain(socket) => socket.send_capacity(),
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.send_capacity(),
        }
    }

    /// Only a TLS stream has one; a plain connection is past its handshake by definition.
    fn is_handshaking(&self) -> bool {
        match self {
            Self::Plain(_) => false,
            #[cfg(feature = "tls")]
            Self::Tls(stream) => stream.is_handshaking(),
        }
    }
}

/// The socket buffers outlive one mount: a link that re-associates rebuilds the page server,
/// and allocating them again would leak a socket's worth per reconnect.
pub(super) struct PageBuffers<const N: usize, const RX: usize, const TX: usize> {
    rx: alloc::vec::Vec<alloc::boxed::Box<[u8]>>,
    tx: alloc::vec::Vec<alloc::boxed::Box<[u8]>>,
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

/// `setup` is the access point: it may open a session and browse the scan list.
pub(super) async fn serve<const N: usize, const RX: usize, const TX: usize>(
    buffers: &mut PageBuffers<N, RX, TX>,
    stack: Stack<'_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    page_read: Option<&PageRead>,
    setup: bool,
) -> ! {
    let name = iot_core::provision::setup_ap_ssid(crate::assets::AP_PREFIX, mac);
    // Every buffer is heap-backed: sixteen sockets of this size would otherwise sit in the
    // network task's static pool, which is counted against the main stack.
    let mut sockets: [TcpSocket<'_>; N] = {
        let slots: alloc::vec::Vec<TcpSocket<'_>> = buffers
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
    let lanes: [Pin<Box<dyn Future<Output = ()> + '_>>; N] = sockets.each_mut().map(|socket| {
        Box::pin(serve_socket(socket, mac, watch, &name, page_read, setup))
            as Pin<Box<dyn Future<Output = ()> + '_>>
    });
    let _ = join_array(lanes).await;
    unreachable!("a page server only ends when the caller drops it")
}

#[cfg(feature = "tls")]
fn secure_config(watch: &LinkWatch, setup: bool) -> Option<alloc::sync::Arc<rustls::ServerConfig>> {
    if setup { None } else { watch.secure() }
}

#[cfg(not(feature = "tls"))]
fn secure_config(_watch: &LinkWatch, _setup: bool) -> Option<()> {
    None
}

/// Port 80 on the station: every request but `/ca.der` is a 301 to the HTTPS page, so a typed
/// bare address and a captive probe both land somewhere useful.
#[cfg(feature = "tls")]
pub(super) async fn redirect(stack: Stack<'_>, watch: &LinkWatch) -> ! {
    let mut rx = [0u8; PAGE_RX_BYTES];
    let mut tx = [0u8; PAGE_TX_BYTES];
    let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
    socket.set_nagle_enabled(false);
    let mut bytes = alloc::vec![0u8; REQUEST_BYTES];
    let mut piece = alloc::vec![0u8; PIECE_BYTES];
    loop {
        if !settled(socket.state()) {
            socket.abort();
        }
        match select(Timer::after(ARM_WINDOW), socket.accept(HTTP_PORT)).await {
            Either::First(()) | Either::Second(Err(_)) => continue,
            Either::Second(Ok(())) => {
                log::debug!("[WEB] a plain request from {:?}", socket.remote_endpoint())
            }
        }
        if let Some(request) = read_plain(&mut socket, &mut bytes).await {
            let mut stream = Stream::Plain(&mut socket);
            let sent = match plain_answer(&request, watch) {
                PlainAnswer::Anchor(anchor) => {
                    let response = Response::bytes("application/x-x509-ca-cert", &anchor);
                    send_answer(&mut stream, &response, &mut piece, true).await
                }
                PlainAnswer::Redirect(location) => {
                    let response = Response {
                        location: Some(&location),
                        ..Response::text(Status::MovedPermanently, "use https")
                    };
                    send_answer(&mut stream, &response, &mut piece, true).await
                }
            };
            log::debug!("[WEB] a plain request answered with {sent} B");
        }
        let _ = close::settle(&mut socket).await;
        if !watch.serving() {
            Timer::after(SUSPEND_POLL).await;
        }
    }
}

#[cfg(feature = "tls")]
enum PlainAnswer {
    /// The CA's DER, for the browser that is fetching the anchor.
    Anchor(alloc::vec::Vec<u8>),
    /// The HTTPS URL of the same path.
    Redirect(alloc::string::String),
}

#[cfg(feature = "tls")]
fn plain_answer(request: &Request<'_>, watch: &LinkWatch) -> PlainAnswer {
    if request.method == iot_core::web::Method::Get
        && request.path == "/ca.der"
        && let Some(anchor) = watch.anchor()
    {
        return PlainAnswer::Anchor(anchor);
    }
    let host = request
        .header("host")
        .and_then(|host| host.split(':').next())
        .filter(|host| !host.is_empty())
        .map(alloc::string::ToString::to_string)
        .or_else(|| {
            watch
                .address()
                .map(|[a, b, c, d]| alloc::format!("{a}.{b}.{c}.{d}"))
        })
        .unwrap_or_default();
    PlainAnswer::Redirect(alloc::format!("https://{host}{}", request.path))
}

#[cfg(feature = "tls")]
async fn read_plain<'a>(socket: &mut TcpSocket<'_>, bytes: &'a mut [u8]) -> Option<Request<'a>> {
    let mut filled = 0;
    let deadline = Instant::now() + FIRST_REQUEST;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.as_ticks() == 0 {
            return None;
        }
        match with_timeout(left, socket.read(&mut bytes[filled..])).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return None,
            Ok(Ok(read)) => filled += read,
        }
        match Request::parse(&bytes[..filled]) {
            Ok(_) => break,
            Err(ParseError::Incomplete) if filled < bytes.len() => {}
            Err(_) => return None,
        }
    }
    Request::parse(&bytes[..filled]).ok()
}

/// The port a socket's listener is bound to: the station's page is TLS-only.
fn port(setup: bool) -> u16 {
    #[cfg(feature = "tls")]
    if !setup {
        return iot_core::web::HTTPS_PORT;
    }
    let _ = setup;
    HTTP_PORT
}

async fn serve_socket(
    socket: &mut TcpSocket<'_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    name: &iot_core::drivers::network::Ssid,
    page_read: Option<&PageRead>,
    setup: bool,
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
        match select(Timer::after(ARM_WINDOW), socket.accept(port(setup))).await {
            Either::First(()) | Either::Second(Err(_)) => continue,
            Either::Second(Ok(())) => {
                log::debug!("[WEB] accepted from {:?}", socket.remote_endpoint());
            }
        }
        // The read timeouts below close gracefully; only a peer that stops acknowledging data
        // reaches `ANSWER_BUDGET`.
        let mut served = 0;
        let mut command = None;
        let secure = secure_config(watch, setup);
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
            command = answered.command;
            if command.is_some() || !answered.keep || !watch.serving() {
                break;
            }
        }
        match close::settle(socket).await {
            Ok(()) => log::debug!("[WEB] the connection settled"),
            Err(error) => log::warn!("[WEB] an answer did not finish: {error:?}"),
        }
        if let Some(command) = command {
            let join = matches!(command, NetworkCommand::Join(_));
            if join {
                log::info!("[WEB] the page named a network, so the link is joining it");
                Timer::after(LEAVE_GRACE).await;
            }
            watch.network().commands.send(command).await;
            if join {
                core::future::pending::<()>().await;
            }
        }
    }
}

/// `command` is the link verb the answer carried; it is sent after the answer settles.
struct Answered {
    keep: bool,
    command: Option<NetworkCommand>,
}

async fn answer(
    stream: &mut Stream<'_, '_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    name: &iot_core::drivers::network::Ssid,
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
                    command: None,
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
    #[cfg(feature = "tls")]
    let cert = watch
        .cert()
        .map(|(fingerprint, names)| CertInfo { fingerprint, names });
    #[cfg(not(feature = "tls"))]
    let cert = None;
    let context = RequestFacts {
        setup,
        key: watch.key(),
        name: name.as_bytes(),
        mac,
        chip: watch.chip(),
        state: state.as_ref(),
        scan: scanned.as_ref(),
        scan_generation: generation,
        heap_free: watch.heap_free(),
        heap_total: watch.heap_total(),
        cert,
    };
    if request.method == iot_core::web::Method::Get && request.path == "/ws" {
        watch.note_served();
        super::ws::serve(stream, &request, watch, &context).await;
        // The board stops packing frames nobody is watching.
        iot_core::drivers::media::want(0);
        return None;
    }
    #[cfg(feature = "tls")]
    if request.method == iot_core::web::Method::Get && request.path == "/ca.der" {
        // The page explains that `getUserMedia` needs the anchor; the bytes are the CA this
        // boot is serving, so a regenerated anchor downloads without a rebuild.
        let Some(anchor) = watch.anchor() else {
            return Some(Answered {
                keep: false,
                command: None,
            });
        };
        let response = Response::bytes("application/x-x509-ca-cert", &anchor);
        let size = send_answer(stream, &response, &mut piece, !keep_open).await;
        log::debug!(
            "[WEB] the certificate anchor -> {} B, from {:?}",
            size,
            stream.remote()
        );
        return Some(Answered {
            keep: keep_open,
            command: None,
        });
    }
    let (keep, command, status, size) = match route(&request, &mut scratch, &context) {
        Action::Reply(reply) => {
            if let Some(NetworkCommand::SetKey(key)) = &reply.network {
                watch.note_key(*key);
            }
            if let Some(intent) = reply.intent {
                watch.bus().send(Intent::Business(intent)).await;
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
            (keep_open, reply.network, reply.response.status, size)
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
    Some(Answered { keep, command })
}

async fn send_answer(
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
