//! Resolves one public NTP host over the station stack and reports UTC time of day upward.
//! Failure is quiet: the footer hides the clock until a source answers.

use embassy_futures::select::{Either, select};
use embassy_net::dns::DnsQueryType;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpEndpoint, Stack};
use embassy_time::{Duration, Timer, with_timeout};
use iot_core::drivers::network::sntp;

use crate::runtime::feature::input::IntentBus;
use crate::shared::intent::{BusinessIntent, Intent, SystemIntent};
use crate::shared::model::TimeOfDay;

const ATTEMPT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(30);
const REFRESH: Duration = Duration::from_secs(6 * 60 * 60);

pub(super) async fn serve(stack: Stack<'static>, bus: &'static IntentBus) -> ! {
    loop {
        stack.wait_config_up().await;
        match sync(stack, bus).await {
            Ok(()) => match select(stack.wait_config_down(), Timer::after(REFRESH)).await {
                Either::First(()) | Either::Second(()) => {}
            },
            Err(reason) => {
                log::warn!("[SNTP] time not set ({reason}); retrying");
                Timer::after(RETRY).await;
            }
        }
    }
}

async fn sync(stack: Stack<'static>, bus: &'static IntentBus) -> Result<(), &'static str> {
    let addresses = with_timeout(ATTEMPT, stack.dns_query(sntp::HOST, DnsQueryType::A))
        .await
        .map_err(|_| "dns timeout")?
        .map_err(|_| "dns failed")?;
    let address = addresses.first().copied().ok_or("no server address")?;

    let mut rx_meta = [PacketMetadata::EMPTY; 1];
    let mut rx_buf = [0u8; sntp::PACKET_BYTES];
    let mut tx_meta = [PacketMetadata::EMPTY; 1];
    let mut tx_buf = [0u8; sntp::PACKET_BYTES];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    socket.bind(0u16).map_err(|_| "bind failed")?;
    let request = sntp::request();
    socket
        .send_to(&request, IpEndpoint::new(address, sntp::PORT))
        .await
        .map_err(|_| "send failed")?;

    let mut reply = [0u8; sntp::PACKET_BYTES];
    let seconds = with_timeout(ATTEMPT, async {
        loop {
            let (len, from) = socket
                .recv_from(&mut reply)
                .await
                .map_err(|_| "receive failed")?;
            if from.endpoint.addr != address {
                continue;
            }
            if let Some(seconds) = sntp::parse(&reply[..len]) {
                return Ok(seconds);
            }
        }
    })
    .await
    .map_err(|_| "reply timeout")??;

    let time = TimeOfDay::from_day_seconds(seconds);
    bus.send(Intent::Business(BusinessIntent::System(
        SystemIntent::SetTime(time),
    )))
    .await;
    log::info!(
        "[SNTP] UTC time locked to {:02}:{:02}",
        time.hour,
        time.minute
    );
    Ok(())
}
