//! Joins the mDNS group and answers one name, so `https://vanling.local` reaches the page the
//! certificate was issued for. Only an A record: the link has no IPv6 address to advertise.

use core::net::Ipv4Addr;

use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, IpEndpoint, Stack};
use embassy_time::{Duration, Timer};
use iot_core::web::mdns;

/// A bind or group failure is usually "the interface is not up yet", not a permanent state.
const RETRY: Duration = Duration::from_millis(500);

pub(super) async fn serve(stack: Stack<'_>) -> ! {
    let group = Ipv4Addr::from(mdns::GROUP);
    let mut rx_meta = [PacketMetadata::EMPTY; 2];
    let mut rx_buf = [0u8; 512];
    let mut tx_meta = [PacketMetadata::EMPTY; 2];
    let mut tx_buf = [0u8; 512];
    let mut query = [0u8; 512];
    let mut reply = [0u8; mdns::ANSWER_BYTES];
    loop {
        if let Err(error) = stack.join_multicast_group(group) {
            log::warn!("[MDNS] the multicast group was refused: {error:?}");
            Timer::after(RETRY).await;
            continue;
        }
        let mut socket =
            UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
        if let Err(error) = socket.bind(mdns::PORT) {
            log::error!("[MDNS] the responder could not bind: {error:?}");
            Timer::after(RETRY).await;
            continue;
        }
        log::info!(
            "[MDNS] {}.local answers on this link",
            core::str::from_utf8(mdns::HOST[0]).unwrap_or("vanling")
        );
        loop {
            let (len, from) = match socket.recv_from(&mut query).await {
                Ok(received) => received,
                Err(error) => {
                    log::warn!("[MDNS] the responder stopped reading: {error:?}");
                    Timer::after(RETRY).await;
                    continue;
                }
            };
            let Some(config) = stack.config_v4() else {
                continue;
            };
            let address = config.address.address();
            if address.is_unspecified() {
                continue;
            }
            let Some(len) = mdns::answer(&query[..len], address.octets(), &mut reply) else {
                continue;
            };
            // A one-shot resolver asks from an ephemeral port and expects the answer back on
            // it; a real querier listens on 5353 and wants the multicast copy.
            let to = if from.endpoint.port == mdns::PORT {
                IpEndpoint::new(
                    IpAddress::v4(
                        mdns::GROUP[0],
                        mdns::GROUP[1],
                        mdns::GROUP[2],
                        mdns::GROUP[3],
                    ),
                    mdns::PORT,
                )
            } else {
                from.endpoint
            };
            if let Err(error) = socket.send_to(&reply[..len], to).await {
                log::warn!("[MDNS] an answer would not send: {error:?}");
            }
        }
    }
}
