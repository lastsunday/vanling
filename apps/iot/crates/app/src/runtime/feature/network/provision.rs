//! Setup mode's device side: the access point, its DHCP and DNS services, and the page.

use core::convert::Infallible;
use core::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

use edge_dhcp::io::{self, DEFAULT_SERVER_PORT};
use edge_dhcp::server::{Server, ServerOptions};
use edge_nal::io::ErrorType;
use edge_nal::{UdpBind, UdpReceive, UdpSend};
use edge_nal_embassy::{Udp, UdpBuffers};
use embassy_futures::join::join4;
use embassy_net::driver::Driver;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Config, Ipv4Cidr, Runner, Stack, StaticConfigV4};
use embassy_time::{Duration, Timer};
use iot_core::provision::{ADDRESS, BASE_URL, CAPTIVE_API, answer};

use super::LinkWatch;
pub(super) use super::limits::PAGE_SOCKETS;
use super::limits::{PAGE_RX_BYTES, PAGE_TX_BYTES};
pub(super) use super::web::PageRead;
use super::web::{PageBuffers, serve as serve_page};

const DNS_PORT: u16 = 53;

pub fn setup_config() -> Config {
    let address = Ipv4Addr::from(ADDRESS);
    Config::ipv4_static(StaticConfigV4 {
        address: Ipv4Cidr::new(address, 24),
        gateway: Some(address),
        dns_servers: Default::default(),
    })
}

/// Serve setup mode on `stack` until the caller drops the future.
pub async fn serve<'d, D>(
    stack: Stack<'d>,
    mut runner: Runner<'d, D>,
    mac: [u8; 6],
    watch: &LinkWatch,
    page_read: &PageRead,
) -> Infallible
where
    D: Driver,
{
    log::info!(
        "[WIFI] setup mode: an access point, a lease for whoever joins it, and the page at \
         {BASE_URL}"
    );
    let mut buffers = PageBuffers::<PAGE_SOCKETS, PAGE_RX_BYTES, PAGE_TX_BYTES>::new();
    match join4(
        runner.run(),
        leases(stack),
        names(stack),
        serve_page::<PAGE_SOCKETS, PAGE_RX_BYTES, PAGE_TX_BYTES>(
            &mut buffers,
            stack,
            mac,
            watch,
            Some(page_read),
            super::web::Site::Setup,
        ),
    )
    .await {}
}

pub(super) async fn leases(stack: Stack<'_>) {
    let address = Ipv4Addr::from(ADDRESS);
    let mut gateway = [Ipv4Addr::UNSPECIFIED];
    let resolvers = [address];
    let mut options = ServerOptions::new(address, Some(&mut gateway));
    options.dns = resolvers.as_slice();
    options.captive_url = CAPTIVE_API;

    let buffers = UdpBuffers::<1, 640, 640, 2>::new();
    let socket = Udp::new(stack, &buffers);
    let mut bound = match socket
        .bind(SocketAddr::V4(SocketAddrV4::new(
            Ipv4Addr::UNSPECIFIED,
            DEFAULT_SERVER_PORT,
        )))
        .await
    {
        Ok(bound) => bound,
        Err(error) => {
            log::error!("[WIFI] the DHCP server could not bind: {error:?}");
            return;
        }
    };

    let mut server = Server::<_, 8>::new_with_et(address);
    let mut buf = [0u8; 640];
    loop {
        let mut socket = Observed(&mut bound);
        if let Err(error) = io::server::run(&mut server, &options, &mut socket, &mut buf).await {
            log::warn!("[WIFI] the DHCP server stopped: {error:?}");
            Timer::after(Duration::from_millis(500)).await;
        }
    }
}

/// Carries the crate's own server unchanged and names each exchange, so a phone that never
/// reaches the page still says whether it joined at all (`@/records/iot/wifi.md`).
struct Observed<'a, T>(&'a mut T);

impl<T: ErrorType> ErrorType for Observed<'_, T> {
    type Error = T::Error;
}

impl<T: UdpReceive> UdpReceive for Observed<'_, T> {
    async fn receive(&mut self, buffer: &mut [u8]) -> Result<(usize, SocketAddr), Self::Error> {
        let (len, remote) = self.0.receive(buffer).await?;
        match edge_dhcp::Packet::decode(&buffer[..len]) {
            Ok(packet) => log::debug!(
                "[WIFI] DHCP: {len} B from {remote}, {} xid {:08x} chaddr {:02x?}",
                if packet.reply { "a reply" } else { "a request" },
                packet.xid,
                &packet.chaddr[..6],
            ),
            Err(error) => log::debug!("[WIFI] DHCP: {len} B from {remote}, unreadable: {error:?}"),
        }
        Ok((len, remote))
    }
}

impl<T: UdpSend> UdpSend for Observed<'_, T> {
    async fn send(&mut self, remote: SocketAddr, data: &[u8]) -> Result<(), Self::Error> {
        if let Ok(reply) = edge_dhcp::Packet::decode(data) {
            log::debug!("[WIFI] DHCP: a lease for {} goes to {remote}", reply.yiaddr);
        }
        self.0.send(remote, data).await
    }
}

pub(super) async fn names(stack: Stack<'_>) {
    let mut rx_meta = [PacketMetadata::EMPTY; 2];
    let mut rx_buf = [0u8; 512];
    let mut tx_meta = [PacketMetadata::EMPTY; 2];
    let mut tx_buf = [0u8; 512];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    if let Err(error) = socket.bind(DNS_PORT) {
        log::error!("[WIFI] the name server could not bind: {error:?}");
        return;
    }

    let mut query = [0u8; 512];
    let mut reply = [0u8; 512];
    loop {
        let (len, from) = match socket.recv_from(&mut query).await {
            Ok(received) => received,
            Err(error) => {
                log::warn!("[WIFI] the name server stopped reading: {error:?}");
                Timer::after(Duration::from_millis(200)).await;
                continue;
            }
        };
        let Some(answer_len) = answer(&query[..len], ADDRESS, &mut reply) else {
            continue;
        };
        if let Err(error) = socket.send_to(&reply[..answer_len], from.endpoint).await {
            log::warn!("[WIFI] a name answer would not send: {error:?}");
        }
    }
}
