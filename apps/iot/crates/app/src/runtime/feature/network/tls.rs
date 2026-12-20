//! TLS 1.3 over one accepted socket, through rustls' unbuffered API. The caller owns the TCP
//! socket; every buffer a record needs lives in this struct so the future on the network task's
//! stack only carries pointers.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::future::Future;
use core::time::Duration as CoreDuration;

use embassy_futures::select::{Either, select};
use embassy_net::tcp::TcpSocket;
use embassy_net::{IpEndpoint, Stack};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Instant, Timer, with_timeout};
use iot_core::drivers::credentials::{CertNames, FlashRegion, Store};
use iot_core::provision::{PIECE_BYTES, ParseError, Request, Response, Status};
use iot_core::web::cert::Ca;
use iot_core::web::session::Sessions;
use iot_core::web::{HTTP_PORT, Method, WebConfig};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, UnixTime};
use rustls::server::{ServerConfig, StoresServerSessions, UnbufferedServerConnection};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::ConnectionState;

use super::LinkWatch;
use super::close::{self, settled};
use super::limits::{
    PAGE_RX_BYTES, PAGE_TX_BYTES, TLS_IN_BYTES, TLS_MAX_FRAGMENT, TLS_PLAIN_BYTES,
};
use super::web;

/// A fixed wall clock: the server signs, it does not validate its own chain. Ticket age only
/// gates early data, which is off.
const NOW: CoreDuration = CoreDuration::from_secs(1_767_225_600);
/// Resumption secrets kept at once: a browser's parallel burst spends one ticket per socket and
/// each resumed socket issues six more, so a page load and the reload after it both fit.
const SESSIONS: usize = 64;
const OUT_BYTES: usize = TLS_MAX_FRAGMENT + 512;

/// The leaf covers the address the page is reached at; a renewing DHCP lease or a move to
/// another network changes it, and the caller rebuilds rather than serving a stale SAN.
pub(super) fn config(ca: &Ca, address: Option<[u8; 4]>) -> Option<Arc<ServerConfig>> {
    let (leaf, key) = ca.leaf(address, entropy)?;
    let time: Arc<dyn TimeProvider> = Arc::new(FixedTime);
    let provider = {
        // X25519 costs ~30 M cycles here against ~220 M for P-384, and a client that offers
        // only a NIST curve is asked again for X25519 (`records/iot/https-ws.md`).
        let mut provider = rustls_rustcrypto::provider();
        provider
            .kx_groups
            .retain(|group| group.name() == rustls::NamedGroup::X25519);
        // SHA-384 runs at ~6,400 cycles a byte on this core against ~120 for SHA-256, and every
        // handshake hashes its transcript with the suite's hash (`records/iot/https-ws.md`).
        provider.cipher_suites.retain(|suite| {
            suite.suite() == rustls::CipherSuite::TLS13_AES_128_GCM_SHA256
                || suite.suite() == rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256
        });
        provider
    };
    let mut config = ServerConfig::builder_with_details(Arc::new(provider), time)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_no_client_auth()
        .with_single_cert(
            alloc::vec![
                CertificateDer::from(leaf),
                CertificateDer::from(ca.der().to_vec())
            ],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
        )
        .ok()?;
    config.max_fragment_size = Some(TLS_MAX_FRAGMENT);
    // A reload or a re-established lane resumes with a stored secret, skipping the key
    // exchange and the certificate signature: ~90 ms against ~240 on this core
    // (`records/iot/https-ws.md`).
    config.session_storage = Arc::new(SessionStore::new());
    // A browser opens about six sockets to one origin at once, and each spends one ticket: issue
    // that many, or the extra sockets pay a fresh handshake and stop audio for ~350 ms each
    // (`records/iot/https-ws.md`).
    config.send_tls13_tickets = 6;
    config.alpn_protocols = alloc::vec![b"http/1.1".to_vec()];
    Some(Arc::new(config))
}

/// The resumption store rustls consults between tickets. It lives on the one network task, so a
/// critical section around the slots is enough; no thread ever waits on another.
struct SessionStore {
    slots: Mutex<CriticalSectionRawMutex, RefCell<Sessions<SESSIONS>>>,
}

impl SessionStore {
    fn new() -> Self {
        Self {
            slots: Mutex::new(RefCell::new(Sessions::new())),
        }
    }
}

impl core::fmt::Debug for SessionStore {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SessionStore")
    }
}

impl StoresServerSessions for SessionStore {
    fn put(&self, key: Vec<u8>, value: Vec<u8>) -> bool {
        self.slots.lock(|slots| slots.borrow_mut().put(key, value));
        true
    }

    fn get(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.slots.lock(|slots| slots.borrow().get(key))
    }

    fn take(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.slots.lock(|slots| slots.borrow_mut().take(key))
    }

    fn can_cache(&self) -> bool {
        true
    }
}

pub(super) fn entropy(buffer: &mut [u8]) {
    if getrandom::fill(buffer).is_err() {
        log::error!("[TLS] the chip gave no entropy for a certificate key");
    }
}

#[derive(Debug)]
struct FixedTime;

impl TimeProvider for FixedTime {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(NOW))
    }
}

/// The config built for one address; a renewing lease or a new network changes it.
struct BuiltConfig {
    address: Option<[u8; 4]>,
    config: Arc<ServerConfig>,
}

/// The device's CA and the server config built for the link's address.
pub(super) struct Tls {
    address: Cell<Option<[u8; 4]>>,
    ca: RefCell<Option<Ca>>,
    secure: RefCell<Option<BuiltConfig>>,
}

impl Tls {
    pub(super) fn new() -> Self {
        Self {
            address: Cell::new(None),
            ca: RefCell::new(None),
            secure: RefCell::new(None),
        }
    }

    /// The last address the link held, so the leaf can name it.
    pub(super) fn note_address(&self, address: Option<[u8; 4]>) {
        self.address.set(address);
        // Build the leaf now, while no audio is running: the first page load otherwise pays the
        // key generation and its CA signature (~360 ms) on top of the handshake.
        let _ = self.secure();
    }

    pub(super) fn address(&self) -> Option<[u8; 4]> {
        self.address.get()
    }

    pub(super) fn set_ca(&self, ca: Ca) {
        self.ca.replace(Some(ca));
        self.secure.replace(None);
    }

    /// The anchor's fingerprint and the extra names, for the page.
    pub(super) fn cert(&self) -> Option<([u8; 32], CertNames)> {
        self.ca
            .borrow()
            .as_ref()
            .map(|ca| (ca.fingerprint(), *ca.names()))
    }

    /// The DER a browser installs, copied so the answer outlives this borrow.
    pub(super) fn anchor(&self) -> Option<Vec<u8>> {
        self.ca.borrow().as_ref().map(|ca| ca.der().to_vec())
    }

    /// Built once per address; a renewing lease or a new network rebuilds it against the same
    /// CA, so the anchor a browser installed keeps working.
    pub(super) fn secure(&self) -> Option<Arc<ServerConfig>> {
        let address = self.address.get();
        let mut secure = self.secure.borrow_mut();
        if let Some(built) = secure.as_ref()
            && built.address == address
        {
            return Some(built.config.clone());
        }
        let ca = self.ca.borrow();
        let config = config(ca.as_ref()?, address)?;
        *secure = Some(BuiltConfig {
            address,
            config: config.clone(),
        });
        Some(config)
    }
}

/// The CA the record holds, made and written once when this part has none. A board with no
/// store keeps the CA for this boot only.
pub(super) fn ensure_ca<R: FlashRegion>(saved: Option<&mut Store<R>>) -> Option<Ca> {
    let store = saved?;
    if let Some(scalar) = store.ca().copied()
        && let Some(ca) = Ca::from_scalar(&scalar, *store.names())
    {
        return Some(ca);
    }
    let (ca, scalar) = Ca::generate(entropy, *store.names())?;
    match store.set_ca(Some(scalar)) {
        Ok(_) => {
            log::info!("[TLS] this part has a new certificate authority; install its anchor once")
        }
        Err(error) => log::warn!(
            "[TLS] the part would not keep the CA ({error:?}); the anchor changes next boot"
        ),
    }
    Some(ca)
}

/// Rebuilds the CA with the names the page just named.
pub(super) fn set_cert_names<R: FlashRegion>(
    saved: Option<&mut Store<R>>,
    names: CertNames,
) -> Option<Ca> {
    let store = saved?;
    match store.set_names(names) {
        Ok(true) => log::info!("[TLS] the leaf will carry the names this page named"),
        Ok(false) => {}
        Err(error) => log::warn!("[TLS] the part would not keep the certificate names ({error:?})"),
    }
    Ca::from_scalar(store.ca()?, names)
}

/// Replaces the CA: the old anchor stops matching, and every browser installs the new one.
pub(super) fn regenerate_ca<R: FlashRegion>(saved: Option<&mut Store<R>>) -> Option<Ca> {
    let store = saved?;
    let (ca, scalar) = Ca::generate(entropy, *store.names())?;
    match store.set_ca(Some(scalar)) {
        Ok(_) => log::info!("[TLS] the page replaced the certificate authority"),
        Err(error) => log::warn!("[TLS] the part would not keep the new CA ({error:?})"),
    }
    Some(ca)
}

pub(super) type SecureConfig = Arc<ServerConfig>;

pub(super) fn secure_config(watch: &LinkWatch, tls_on: bool) -> Option<SecureConfig> {
    if tls_on { watch.tls.secure() } else { None }
}

pub(super) fn effective_web(web: WebConfig) -> WebConfig {
    web
}

/// One accepted connection, before and after the TLS handshake.
pub(super) enum Stream<'s, 'b> {
    Plain(&'s mut TcpSocket<'b>),
    Tls(TlsStream<'s, 'b>),
}

impl<'s, 'b> Stream<'s, 'b> {
    pub(super) fn new(
        socket: &'s mut TcpSocket<'b>,
        secure: Option<&SecureConfig>,
    ) -> Option<Self> {
        if let Some(config) = secure {
            return TlsStream::new(socket, config).ok().map(Stream::Tls);
        }
        Some(Stream::Plain(socket))
    }

    pub(super) async fn read(&mut self, out: &mut [u8]) -> Result<usize, ()> {
        match self {
            Self::Plain(socket) => socket.read(out).await.map_err(|_| ()),
            Self::Tls(stream) => stream.read(out).await.map_err(|_| ()),
        }
    }

    pub(super) async fn write(&mut self, bytes: &[u8]) -> Result<usize, ()> {
        match self {
            Self::Plain(socket) => socket.write(bytes).await.map_err(|_| ()),
            Self::Tls(stream) => stream.write(bytes).await.map_err(|_| ()),
        }
    }

    pub(super) fn abort(&mut self) {
        match self {
            Self::Plain(socket) => socket.abort(),
            Self::Tls(stream) => stream.abort(),
        }
    }

    pub(super) fn remote(&self) -> Option<IpEndpoint> {
        match self {
            Self::Plain(socket) => socket.remote_endpoint(),
            Self::Tls(stream) => stream.remote_endpoint(),
        }
    }

    /// Only a TLS stream has one; a plain connection is past its handshake by definition.
    pub(super) fn is_handshaking(&self) -> bool {
        match self {
            Self::Plain(_) => false,
            Self::Tls(stream) => stream.is_handshaking(),
        }
    }
}

/// Runs the station's page server beside the port-80 redirector when port 80 only redirects.
pub(super) async fn station_page<P: Future<Output = !>>(
    page: P,
    stack: Stack<'_>,
    watch: &LinkWatch,
) -> ! {
    let web = effective_web(watch.web());
    if web.http && web.https && web.redirect {
        let (_, never) = embassy_futures::join::join(page, redirect(stack, watch)).await;
        match never {}
    } else {
        page.await
    }
}

/// Port 80 on the station: every request but `/ca.der` is a 301 to the HTTPS page, so a typed
/// bare address and a captive probe both land somewhere useful.
async fn redirect(stack: Stack<'_>, watch: &LinkWatch) -> ! {
    let mut rx = [0u8; PAGE_RX_BYTES];
    let mut tx = [0u8; PAGE_TX_BYTES];
    let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
    socket.set_nagle_enabled(false);
    let mut bytes = alloc::vec![0u8; web::REQUEST_BYTES];
    let mut piece = alloc::vec![0u8; PIECE_BYTES];
    loop {
        if !settled(socket.state()) {
            socket.abort();
        }
        match select(Timer::after(web::ARM_WINDOW), socket.accept(HTTP_PORT)).await {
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
                    web::send_answer(&mut stream, &response, &mut piece, true).await
                }
                PlainAnswer::Redirect(location) => {
                    let response = Response {
                        location: Some(&location),
                        ..Response::text(Status::MovedPermanently, "use https")
                    };
                    web::send_answer(&mut stream, &response, &mut piece, true).await
                }
            };
            log::debug!("[WEB] a plain request answered with {sent} B");
        }
        let _ = close::settle(&mut socket).await;
        if !watch.serving() {
            Timer::after(web::SUSPEND_POLL).await;
        }
    }
}

enum PlainAnswer {
    /// The CA's DER, for the browser that is fetching the anchor.
    Anchor(Vec<u8>),
    /// The HTTPS URL of the same path.
    Redirect(alloc::string::String),
}

fn plain_answer(request: &Request<'_>, watch: &LinkWatch) -> PlainAnswer {
    if request.method == Method::Get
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
                .tls
                .address()
                .map(|[a, b, c, d]| alloc::format!("{a}.{b}.{c}.{d}"))
        })
        .unwrap_or_default();
    PlainAnswer::Redirect(alloc::format!("https://{host}{}", request.path))
}

async fn read_plain<'a>(socket: &mut TcpSocket<'_>, bytes: &'a mut [u8]) -> Option<Request<'a>> {
    let mut filled = 0;
    let deadline = Instant::now() + web::FIRST_REQUEST;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TlsError {
    Io,
    Tls,
    /// A record or a fragment larger than the buffers this build reserves.
    Oversize,
    /// The handshake wants peer data before it will encrypt; the caller must read first.
    Busy,
}

/// What one attempt at encrypting a fragment achieved, as the write loop's stall counter
/// needs to tell "rustls handed over the peer's bytes" from "nothing moved".
#[derive(Clone, Copy, PartialEq, Eq)]
enum Queued {
    /// The caller's fragment is in `outgoing`.
    Fragment,
    /// The state machine consumed or produced something; the next pass can queue.
    Progress,
    /// Neither: only more peer data moves this connection.
    Stuck,
}

/// What one pass of the state machine produced.
enum Step {
    /// Decrypted bytes are waiting in `plain`.
    Data,
    /// Encoded bytes are waiting in `outgoing`.
    Out,
    /// A state that consumed input; run the machine again.
    Again,
    /// More TLS data is needed.
    Idle,
    Closed,
    Error(TlsError),
}

pub(super) struct TlsStream<'s, 'b> {
    socket: &'s mut TcpSocket<'b>,
    /// Boxed so every page socket's future carries a pointer, not the state machine.
    conn: Box<UnbufferedServerConnection>,
    incoming: Vec<u8>,
    in_len: usize,
    outgoing: Vec<u8>,
    out_start: usize,
    out_end: usize,
    plain: Vec<u8>,
    plain_start: usize,
    plain_end: usize,
}

impl<'s, 'b> TlsStream<'s, 'b> {
    pub(super) fn new(
        socket: &'s mut TcpSocket<'b>,
        config: &Arc<ServerConfig>,
    ) -> Result<Self, TlsError> {
        let conn = Box::new(
            UnbufferedServerConnection::new(Arc::clone(config)).map_err(|_| TlsError::Tls)?,
        );
        Ok(Self {
            socket,
            conn,
            incoming: vec![0; TLS_IN_BYTES],
            in_len: 0,
            outgoing: vec![0; OUT_BYTES],
            out_start: 0,
            out_end: 0,
            plain: vec![0; TLS_PLAIN_BYTES],
            plain_start: 0,
            plain_end: 0,
        })
    }

    pub(super) async fn read(&mut self, out: &mut [u8]) -> Result<usize, TlsError> {
        loop {
            if let Some(n) = self.take_plain(out) {
                return Ok(n);
            }
            match self.pump() {
                Step::Data | Step::Again => {}
                Step::Out => self.flush().await?,
                Step::Idle => {
                    if self.fill().await? == 0 {
                        return Ok(0);
                    }
                }
                Step::Closed => return Ok(0),
                Step::Error(error) => {
                    log::warn!("[TLS] the record failed: {error:?}");
                    return Err(error);
                }
            }
        }
    }

    pub(super) async fn write(&mut self, bytes: &[u8]) -> Result<usize, TlsError> {
        let mut rest = bytes;
        while !rest.is_empty() {
            // The record header and AEAD tag ride beside the fragment, so the room the
            // encrypt needs is larger than the fragment itself.
            if self.out_end + TLS_MAX_FRAGMENT + 128 > self.outgoing.len() {
                self.flush().await?;
            }
            let len = rest.len().min(TLS_MAX_FRAGMENT);
            let mut stalled = 0;
            loop {
                match self.queue_fragment(&rest[..len])? {
                    Queued::Fragment => break,
                    // Reading the peer's backlog is progress too: counting it against a small
                    // retry budget killed live sessions the moment a camera frame made the write
                    // long enough for a burst to land.
                    Queued::Progress => stalled = 0,
                    Queued::Stuck => {
                        stalled += 1;
                        if stalled > 8 {
                            log::warn!(
                                "[TLS] the write stayed blocked for {stalled} turns, state {}",
                                self.state_name()
                            );
                            return Err(TlsError::Busy);
                        }
                    }
                }
                // A handshake record was produced; send it and let the machine advance.
                self.flush().await?;
                match self.pump() {
                    Step::Out => self.flush().await?,
                    Step::Error(error) => return Err(error),
                    Step::Closed => return Err(TlsError::Io),
                    _ => {}
                }
            }
            rest = &rest[len..];
        }
        self.flush().await?;
        Ok(bytes.len())
    }

    fn take_plain(&mut self, out: &mut [u8]) -> Option<usize> {
        if self.plain_start == self.plain_end {
            return None;
        }
        let n = out.len().min(self.plain_end - self.plain_start);
        out[..n].copy_from_slice(&self.plain[self.plain_start..self.plain_start + n]);
        self.plain_start += n;
        if self.plain_start == self.plain_end {
            self.plain_start = 0;
            self.plain_end = 0;
        }
        Some(n)
    }

    async fn fill(&mut self) -> Result<usize, TlsError> {
        if self.in_len == self.incoming.len() {
            log::warn!("[TLS] the inbound buffer is full at {} B", self.in_len);
            return Err(TlsError::Oversize);
        }
        match self.socket.read(&mut self.incoming[self.in_len..]).await {
            Ok(n) => {
                self.in_len += n;
                Ok(n)
            }
            Err(_) => Err(TlsError::Io),
        }
    }

    async fn flush(&mut self) -> Result<(), TlsError> {
        while self.out_start < self.out_end {
            match self
                .socket
                .write(&self.outgoing[self.out_start..self.out_end])
                .await
            {
                Ok(0) | Err(_) => return Err(TlsError::Io),
                Ok(n) => self.out_start += n,
            }
        }
        self.out_start = 0;
        self.out_end = 0;
        Ok(())
    }

    /// Runs the state machine until a state the caller must act on.
    fn pump(&mut self) -> Step {
        for _ in 0..32 {
            let (discard, step) = self.pass();
            self.consume(discard);
            match step {
                Step::Again => continue,
                other => return other,
            }
        }
        Step::Error(TlsError::Busy)
    }

    fn pass(&mut self) -> (usize, Step) {
        let status = self
            .conn
            .process_tls_records(&mut self.incoming[..self.in_len]);
        let discard = status.discard;
        let step = match status.state {
            Ok(ConnectionState::ReadTraffic(mut traffic)) => {
                let copied = match Self::drain(&mut self.plain, &mut self.plain_end, &mut traffic) {
                    Ok(copied) => copied,
                    Err(error) => return (discard, Step::Error(error)),
                };
                match (copied, discard) {
                    (0, 0) => Step::Idle,
                    (0, _) => Step::Again,
                    _ => Step::Data,
                }
            }
            Ok(ConnectionState::EncodeTlsData(mut encode)) => {
                let room = &mut self.outgoing[self.out_end..];
                match encode.encode(room) {
                    Ok(n) => {
                        self.out_end += n;
                        Step::Out
                    }
                    Err(_) => Step::Error(TlsError::Oversize),
                }
            }
            Ok(ConnectionState::TransmitTlsData(transmit)) => {
                transmit.done();
                Step::Out
            }
            Ok(ConnectionState::WriteTraffic(_)) => {
                if discard == 0 {
                    Step::Idle
                } else {
                    Step::Again
                }
            }
            Ok(ConnectionState::BlockedHandshake) => {
                if discard == 0 {
                    Step::Idle
                } else {
                    Step::Again
                }
            }
            Ok(ConnectionState::PeerClosed | ConnectionState::Closed) => Step::Closed,
            Ok(_) => Step::Idle,
            Err(error) => {
                log::warn!("[TLS] the handshake refused the client: {error:?}");
                Step::Error(TlsError::Tls)
            }
        };
        (discard, step)
    }

    fn drain<'t, D>(
        plain: &mut [u8],
        plain_end: &mut usize,
        traffic: &mut rustls::unbuffered::ReadTraffic<'_, 't, D>,
    ) -> Result<usize, TlsError> {
        let mut copied = 0;
        while let Some(record) = traffic.next_record() {
            let record = record.map_err(|_| TlsError::Tls)?;
            let room = plain.len() - *plain_end;
            if record.payload.len() > room {
                log::warn!(
                    "[TLS] a {} B record does not fit {room} B of plaintext room",
                    record.payload.len()
                );
                return Err(TlsError::Oversize);
            }
            plain[*plain_end..*plain_end + record.payload.len()].copy_from_slice(record.payload);
            *plain_end += record.payload.len();
            copied += record.payload.len();
        }
        Ok(copied)
    }

    /// Names the state for the stall warning, which is unreadable without it.
    fn state_name(&mut self) -> &'static str {
        match self
            .conn
            .process_tls_records(&mut self.incoming[..self.in_len])
            .state
        {
            Ok(ConnectionState::ReadTraffic(_)) => "read",
            Ok(ConnectionState::WriteTraffic(_)) => "write",
            Ok(ConnectionState::EncodeTlsData(_)) => "encode",
            Ok(ConnectionState::TransmitTlsData(_)) => "transmit",
            Ok(ConnectionState::BlockedHandshake) => "blocked",
            Ok(ConnectionState::PeerClosed) => "peer-closed",
            Ok(ConnectionState::Closed) => "closed",
            Ok(_) => "other",
            Err(_) => "err",
        }
    }

    fn queue_fragment(&mut self, chunk: &[u8]) -> Result<Queued, TlsError> {
        let status = self
            .conn
            .process_tls_records(&mut self.incoming[..self.in_len]);
        let discard = status.discard;
        let mut queued = Queued::Stuck;
        match status.state {
            Ok(ConnectionState::WriteTraffic(mut traffic)) => {
                let room = &mut self.outgoing[self.out_end..];
                match traffic.encrypt(chunk, room) {
                    Ok(n) => {
                        self.out_end += n;
                        queued = Queued::Fragment;
                    }
                    Err(_) => return Err(TlsError::Oversize),
                }
            }
            Ok(ConnectionState::ReadTraffic(mut traffic)) => {
                if Self::drain(&mut self.plain, &mut self.plain_end, &mut traffic)? > 0 {
                    queued = Queued::Progress;
                }
            }
            Ok(ConnectionState::EncodeTlsData(mut encode)) => {
                let room = &mut self.outgoing[self.out_end..];
                match encode.encode(room) {
                    Ok(n) => {
                        self.out_end += n;
                        queued = Queued::Progress;
                    }
                    Err(_) => return Err(TlsError::Oversize),
                }
            }
            Ok(ConnectionState::TransmitTlsData(transmit)) => {
                transmit.done();
                queued = Queued::Progress;
            }
            Ok(ConnectionState::PeerClosed | ConnectionState::Closed) => {
                return Err(TlsError::Io);
            }
            Ok(_) => {}
            Err(error) => {
                log::warn!("[TLS] a write met a refused record: {error:?}");
                return Err(TlsError::Tls);
            }
        }
        if discard > 0 && queued == Queued::Stuck {
            queued = Queued::Progress;
        }
        self.consume(discard);
        Ok(queued)
    }

    fn consume(&mut self, discard: usize) {
        if discard == 0 {
            return;
        }
        self.incoming.copy_within(discard..self.in_len, 0);
        self.in_len -= discard;
    }

    /// True while the first records are still the handshake, so the read that carries it gets
    /// the longer budget.
    pub(super) fn is_handshaking(&self) -> bool {
        self.conn.is_handshaking()
    }

    pub(super) fn abort(&mut self) {
        self.socket.abort();
    }

    pub(super) fn remote_endpoint(&self) -> Option<IpEndpoint> {
        self.socket.remote_endpoint()
    }
}
