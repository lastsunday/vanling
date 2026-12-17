//! The no-TLS build's same-shaped surface: the page server stays plain HTTP and every
//! certificate verb is a no-op, so callers never ask whether TLS is on.

use core::future::Future;

use embassy_net::tcp::TcpSocket;
use embassy_net::{IpEndpoint, Stack};
use iot_core::drivers::credentials::{CertNames, FlashRegion, Store};
use iot_core::web::HTTP_PORT;
use iot_core::web::cert::Ca;

use super::LinkWatch;

pub(super) struct Tls;

impl Tls {
    pub(super) fn new() -> Self {
        Self
    }

    pub(super) fn note_address(&self, _address: Option<[u8; 4]>) {}
    pub(super) fn set_ca(&self, _ca: Ca) {}
    pub(super) fn cert(&self) -> Option<([u8; 32], CertNames)> {
        None
    }
    pub(super) fn anchor(&self) -> Option<alloc::vec::Vec<u8>> {
        None
    }
}

pub(super) fn ensure_ca<R: FlashRegion>(_saved: Option<&mut Store<R>>) -> Option<Ca> {
    None
}

pub(super) fn set_cert_names<R: FlashRegion>(
    _saved: Option<&mut Store<R>>,
    _names: CertNames,
) -> Option<Ca> {
    None
}

pub(super) fn regenerate_ca<R: FlashRegion>(_saved: Option<&mut Store<R>>) -> Option<Ca> {
    None
}

pub(super) type SecureConfig = ();

pub(super) fn secure_config(_watch: &LinkWatch, _setup: bool) -> Option<SecureConfig> {
    None
}

/// Without TLS the station page is served on plain HTTP.
pub(super) fn page_port(_setup: bool) -> u16 {
    HTTP_PORT
}

/// A plain-only accepted connection.
pub(super) struct Stream<'s, 'b>(&'s mut TcpSocket<'b>);

impl<'s, 'b> Stream<'s, 'b> {
    pub(super) fn new(
        socket: &'s mut TcpSocket<'b>,
        _secure: Option<&SecureConfig>,
    ) -> Option<Self> {
        Some(Self(socket))
    }

    pub(super) async fn read(&mut self, out: &mut [u8]) -> Result<usize, ()> {
        self.0.read(out).await.map_err(|_| ())
    }

    pub(super) async fn write(&mut self, bytes: &[u8]) -> Result<usize, ()> {
        self.0.write(bytes).await.map_err(|_| ())
    }

    pub(super) fn abort(&mut self) {
        self.0.abort();
    }

    pub(super) fn remote(&self) -> Option<IpEndpoint> {
        self.0.remote_endpoint()
    }

    pub(super) fn is_handshaking(&self) -> bool {
        false
    }
}

pub(super) async fn station_page<P: Future<Output = !>>(
    page: P,
    _stack: Stack<'_>,
    _watch: &LinkWatch,
) -> ! {
    page.await
}
