//! The HTTP page on either host: one serve loop, one socket count, and the routes the SPA uses.

use crate::shared::intent::Intent;
use crate::state::NetworkCommand;
use crate::web::route::{Action, RequestFacts, route};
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

const REQUEST_BYTES: usize = 2_048;
/// A probe that sends nothing must not own a socket for long; closing at 1 s cut real requests
/// under a burst (`curl`: `Empty reply from server`).
const FIRST_REQUEST: Duration = Duration::from_secs(3);
/// Chrome preconnects while the address is typed and reuses that socket for the navigation, so
/// a first request can land seconds after the accept (`[实测]` 2.9 s; the 3 s close left the
/// phone with `ERR_EMPTY_RESPONSE`). The access point has the sockets to hold them.
const SETUP_FIRST_REQUEST: Duration = Duration::from_secs(10);
/// Longer than the SPA's 1.2 s poll, so a poll reuses the socket instead of opening one.
const KEEP_ALIVE_IDLE: Duration = Duration::from_secs(2);
/// A peer that stops reading still ACKs and one that stops ACKing blocks `write` forever, so
/// the answer gets its own cap (`[实测]` 30 s completes two rounds of six bundles 12/12). A
/// socket timeout would also abort idle connections and RST them (`@/records/iot/webui.md`).
const ANSWER_BUDGET: Duration = Duration::from_secs(30);
/// A handshake that misses this window is dropped so the listener comes back.
const ARM_WINDOW: Duration = Duration::from_secs(4);
const SUSPEND_POLL: Duration = Duration::from_millis(250);
const LEAVE_GRACE: Duration = Duration::from_secs(2);
/// The state document plus the hello and session bodies.
const SCRATCH_BYTES: usize = 1_024;
/// Chrome opens six connections per host, and the phone's captive probe lands here too;
/// smoltcp has no accept backlog, so a SYN without a free listener is an RST. Thirteen is what
/// esp-idf's captive portal example runs.
#[cfg(feature = "esp32s3")]
pub(super) const PAGE_SOCKETS: usize = 13;
/// The C6's whole general-purpose heap is 128 KiB and each socket costs about 14 KB of it
/// (buffers plus the request scratch its future carries, four segments), so it gets three.
#[cfg(feature = "esp32c6")]
pub(super) const PAGE_SOCKETS: usize = 3;
/// The console needs six for a first load; the setup page has its own count.
#[cfg(feature = "esp32s3")]
pub(super) const STA_PAGE_SOCKETS: usize = 6;
#[cfg(feature = "esp32c6")]
pub(super) const STA_PAGE_SOCKETS: usize = 3;
const PAGE_RX_BYTES: usize = 1_460;
/// The setup entry is one 3.5 KB document with its script inlined, so one segment is enough.
pub(super) const PAGE_TX_BYTES: usize = 1_460;
/// `[实测]` rate follows this buffer through the peer's delayed ACK: one segment gave 13 KB/s
/// (12 s for the 160 KB console bundle), four 35-46 KB/s.
pub(super) const STA_TX_BYTES: usize = 4 * 1_460;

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

/// `setup` is the access point: it may open a session and browse the scan list.
pub(super) async fn serve<const N: usize, const TX: usize>(
    stack: Stack<'_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    page_read: Option<&PageRead>,
    setup: bool,
) -> ! {
    let name = iot_core::provision::setup_ap_ssid(crate::assets::AP_PREFIX, mac);
    let mut rx = [[0u8; PAGE_RX_BYTES]; N];
    let mut tx = [[0u8; TX]; N];
    let mut sockets: [TcpSocket<'_>; N] = {
        let slots: alloc::vec::Vec<TcpSocket<'_>> = rx
            .each_mut()
            .into_iter()
            .zip(tx.each_mut())
            .map(|(rx, tx)| TcpSocket::new(stack, rx, tx))
            .collect();
        match slots.try_into() {
            Ok(sockets) => sockets,
            Err(_) => unreachable!("the socket count is a constant"),
        }
    };

    // One future per socket: a serial loop lets smoltcp reset the SYNs that arrive while the
    // only listener answers.
    let _ = join_array(
        sockets
            .each_mut()
            .map(|socket| serve_socket(socket, mac, watch, &name, page_read, setup)),
    )
    .await;
    unreachable!("a page server only ends when the caller drops it")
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
        match select(Timer::after(ARM_WINDOW), socket.accept(HTTP_PORT)).await {
            Either::First(()) | Either::Second(Err(_)) => continue,
            Either::Second(Ok(())) => {
                log::debug!("[WEB] accepted from {:?}", socket.remote_endpoint());
            }
        }
        // The read timeouts below close gracefully; only a peer that stops acknowledging data
        // reaches `ANSWER_BUDGET`.
        let mut served = 0;
        let mut command = None;
        loop {
            let answered = match with_timeout(
                ANSWER_BUDGET,
                answer(socket, mac, watch, name, page_read, setup, served),
            )
            .await
            {
                Ok(answered) => answered,
                Err(_) => {
                    log::warn!(
                        "[WEB] an answer overran {ANSWER_BUDGET:?}, so the socket was reset"
                    );
                    socket.abort();
                    None
                }
            };
            let Some(answered) = answered else {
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
    socket: &mut TcpSocket<'_>,
    mac: [u8; 6],
    watch: &LinkWatch,
    name: &iot_core::drivers::network::Ssid,
    page_read: Option<&PageRead>,
    setup: bool,
    served: usize,
) -> Option<Answered> {
    let mut bytes = [0u8; REQUEST_BYTES];
    let mut piece = [0u8; PIECE_BYTES];
    let mut scratch = [0u8; SCRATCH_BYTES];
    // The access point's first request waits for a phone that preconnected; the console keeps the
    // short guard so a silent probe cannot hold one of its six sockets.
    let idle = match (served, setup) {
        (0, true) => SETUP_FIRST_REQUEST,
        (0, false) => FIRST_REQUEST,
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
                socket.remote_endpoint()
            );
            return None;
        }
        match with_timeout(left, socket.read(&mut bytes[filled..])).await {
            Err(_) => {
                log::debug!(
                    "[WEB] no request within {idle:?} on the connection from {:?}",
                    socket.remote_endpoint()
                );
                return None;
            }
            Ok(Ok(0)) => {
                log::debug!(
                    "[WEB] the peer closed before sending a request, from {:?}",
                    socket.remote_endpoint()
                );
                return None;
            }
            Ok(Ok(read)) => filled += read,
            Ok(Err(error)) => {
                log::debug!(
                    "[WEB] a request would not be read after {} ms: {error:?} ({:?} {:?} -> {:?})",
                    picked.elapsed().as_millis(),
                    socket.state(),
                    socket.local_endpoint(),
                    socket.remote_endpoint()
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
                let size = send_answer(socket, &refused, &mut piece, true).await;
                log::debug!(
                    "[WEB] a malformed request -> {:?}, {} B, {} ms, close, from {:?}",
                    Status::BadRequest,
                    size,
                    picked.elapsed().as_millis(),
                    socket.remote_endpoint(),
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
    };
    let (keep, command, status, size) = match route(&request, &mut scratch, &context) {
        Action::Reply(reply) => {
            if let Some(NetworkCommand::SetKey(key)) = &reply.network {
                watch.note_key(*key);
            }
            if let Some(intent) = reply.intent {
                watch.bus().send(Intent::Business(intent)).await;
            }
            let size = send_answer(socket, &reply.response, &mut piece, !keep_open).await;
            (keep_open, reply.network, reply.response.status, size)
        }
        Action::Scan(response) => {
            let size = match send_head(socket, &response, &mut piece, true).await {
                Some(head) => head + send_scan(socket, &aps, &mut piece).await,
                None => 0,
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
        socket.remote_endpoint(),
    );
    if let Some(page_read) = page_read {
        page_read.signal();
    }
    Some(Answered { keep, command })
}

async fn send_answer(
    socket: &mut TcpSocket<'_>,
    response: &Response<'_>,
    piece: &mut [u8; PIECE_BYTES],
    close: bool,
) -> usize {
    let Some(head) = send_head(socket, response, piece, close).await else {
        return 0;
    };
    head + send(socket, response.body()).await
}

async fn send_head(
    socket: &mut TcpSocket<'_>,
    response: &Response<'_>,
    piece: &mut [u8; PIECE_BYTES],
    close: bool,
) -> Option<usize> {
    let Some(head) = response.write_head(piece, close) else {
        log::warn!("[WEB] a response head did not fit {PIECE_BYTES} B");
        return None;
    };
    let sent = send(socket, &piece[..head]).await;
    (sent == head).then_some(sent)
}

async fn send_scan(
    socket: &mut TcpSocket<'_>,
    aps: &ApList,
    piece: &mut [u8; PIECE_BYTES],
) -> usize {
    let mut sent = 0;
    for next in ScanJson::new(aps) {
        match next {
            Piece::Static(bytes) => sent += send(socket, bytes).await,
            Piece::Row { ap, saved } => {
                let Some(row) = scan_json_row(&ap, saved, piece) else {
                    log::warn!("[WEB] a scan row did not fit {PIECE_BYTES} B");
                    return sent;
                };
                sent += send(socket, &piece[..row]).await;
            }
        }
    }
    sent
}

async fn send(socket: &mut TcpSocket<'_>, mut bytes: &[u8]) -> usize {
    let mut sent = 0;
    while !bytes.is_empty() {
        match socket.write(bytes).await {
            Ok(0) => {
                log::warn!("[WEB] an answer stopped {} B short", bytes.len());
                break;
            }
            Ok(written) => {
                bytes = &bytes[written..];
                sent += written;
            }
            Err(error) => {
                log::warn!("[WEB] an answer stopped {} B short: {error:?}", bytes.len());
                break;
            }
        }
    }
    sent
}
