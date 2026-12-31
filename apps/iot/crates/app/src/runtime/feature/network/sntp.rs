//! Resolves the selected public NTP host over the station stack. Background sync reports UTC
//! time of day as a fallback; a manual request reports the full UTC calendar time or failure.

use embassy_futures::select::{Either, select};
use embassy_net::dns::DnsQueryType;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpEndpoint, Stack};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use iot_core::drivers::network::sntp;

use crate::runtime::feature::input::IntentBus;
use crate::runtime::workers::SntpControl;
use crate::shared::intent::{BusinessIntent, Intent, SystemIntent};
use crate::shared::model::{CivilTime, SntpServer, TimeOfDay};

const ATTEMPT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(30);
const REFRESH: Duration = Duration::from_secs(6 * 60 * 60);

pub(super) async fn serve(
    stack: Stack<'static>,
    bus: &'static IntentBus,
    control: &'static SntpControl,
) -> ! {
    let mut seen = control.server();
    let mut due = Instant::now();
    loop {
        if control.take_manual() {
            let server = control.server();
            seen = server;
            match sync_once(stack, server).await {
                Ok(time) => {
                    log::info!("[SNTP] manual sync took {}", server.as_str());
                    bus.send(Intent::Business(BusinessIntent::System(
                        SystemIntent::SntpSynced(time),
                    )))
                    .await;
                    due = Instant::now() + REFRESH;
                }
                Err(reason) => {
                    log::warn!(
                        "[SNTP] manual sync through {} failed ({reason})",
                        server.as_str()
                    );
                    bus.send(Intent::Business(BusinessIntent::System(
                        SystemIntent::SntpFailed,
                    )))
                    .await;
                    due = Instant::now() + RETRY;
                }
            }
            continue;
        }

        let server = control.server();
        if server != seen {
            seen = server;
            due = Instant::now();
        }

        if stack.is_config_up() && Instant::now() >= due {
            match sync_once(stack, server).await {
                Ok(time) => {
                    let time = TimeOfDay {
                        hour: time.hour,
                        minute: time.minute,
                        second: time.second,
                    };
                    bus.send(Intent::Business(BusinessIntent::System(
                        SystemIntent::SetTime(time),
                    )))
                    .await;
                    log::info!(
                        "[SNTP] UTC time locked to {:02}:{:02} via {}",
                        time.hour,
                        time.minute,
                        server.as_str()
                    );
                    due = Instant::now() + REFRESH;
                }
                Err(reason) => {
                    log::warn!(
                        "[SNTP] time not set via {} ({reason}); retrying",
                        server.as_str()
                    );
                    due = Instant::now() + RETRY;
                }
            }
            continue;
        }

        if stack.is_config_up() {
            let remaining = due.saturating_duration_since(Instant::now());
            match select(control.wait_wake(), Timer::after(remaining)).await {
                Either::First(()) | Either::Second(()) => {}
            }
        } else {
            match select(control.wait_wake(), stack.wait_config_up()).await {
                Either::First(()) | Either::Second(()) => {}
            }
        }
    }
}

async fn sync_once(stack: Stack<'static>, server: SntpServer) -> Result<CivilTime, &'static str> {
    if !stack.is_config_up() {
        return Err("network offline");
    }
    let addresses = with_timeout(ATTEMPT, stack.dns_query(server.as_str(), DnsQueryType::A))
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
    with_timeout(ATTEMPT, async {
        loop {
            let (len, from) = socket
                .recv_from(&mut reply)
                .await
                .map_err(|_| "receive failed")?;
            if from.endpoint.addr != address {
                continue;
            }
            if let Some(time) = sntp::parse(&reply[..len]) {
                return Ok(time);
            }
        }
    })
    .await
    .map_err(|_| "reply timeout")?
}
