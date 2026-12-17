//! TLS 1.3 over one accepted socket, through rustls' unbuffered API. The caller owns the TCP
//! socket; every buffer a record needs lives in this struct so the future on the network task's
//! stack only carries pointers.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::time::Duration as CoreDuration;

use embassy_net::tcp::TcpSocket;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use iot_core::web::cert::Ca;
use iot_core::web::session::Sessions;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, UnixTime};
use rustls::server::{ServerConfig, StoresServerSessions, UnbufferedServerConnection};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::ConnectionState;

/// One outgoing fragment; a larger record would need a bigger buffer, not truncation.
#[cfg(feature = "esp32s3")]
const MAX_FRAGMENT: usize = 16 * 1024;
#[cfg(feature = "esp32c6")]
const MAX_FRAGMENT: usize = 4 * 1024;
/// One whole TLS record must fit: browsers coalesce several WebSocket messages into a single
/// record, so this is the protocol's ceiling, not the size of the panel's own frames. All three
/// buffers are heap-backed, so page sockets do not carry them as `.bss`.
#[cfg(feature = "esp32s3")]
const IN_BYTES: usize = 16 * 1024 + 256;
/// rustls 0.23 has no RFC 8449 `record_size_limit` and `max_fragment_size` bounds only what
/// this side sends, so an 8 KiB inbound buffer is a hazard the peer decides: browsers stay far
/// under it here because every request and WS frame this page sends is small.
#[cfg(feature = "esp32c6")]
const IN_BYTES: usize = 8 * 1024 + 256;
const OUT_BYTES: usize = MAX_FRAGMENT + 512;
/// Decrypted but unread application data. `drain` must hold a whole record before `read`
/// hands it out in pieces.
#[cfg(feature = "esp32s3")]
const PLAIN_BYTES: usize = 16 * 1024 + 256;
#[cfg(feature = "esp32c6")]
const PLAIN_BYTES: usize = 8 * 1024 + 256;

/// A fixed wall clock: the server signs, it does not validate its own chain. Ticket age only
/// gates early data, which is off.
const NOW: CoreDuration = CoreDuration::from_secs(1_767_225_600);
/// Resumption secrets kept at once: a browser's parallel burst spends one ticket per socket and
/// each resumed socket issues six more, so a page load and the reload after it both fit.
const SESSIONS: usize = 64;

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
    config.max_fragment_size = Some(MAX_FRAGMENT);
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
            incoming: vec![0; IN_BYTES],
            in_len: 0,
            outgoing: vec![0; OUT_BYTES],
            out_start: 0,
            out_end: 0,
            plain: vec![0; PLAIN_BYTES],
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
            if self.out_end + MAX_FRAGMENT + 128 > self.outgoing.len() {
                self.flush().await?;
            }
            let len = rest.len().min(MAX_FRAGMENT);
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

    pub(super) fn remote_endpoint(&self) -> Option<embassy_net::IpEndpoint> {
        self.socket.remote_endpoint()
    }
}
