//! The link, beside the product's futures: the station's futures are not `Send`, so this is
//! all the stack one thread has.

use alloc::boxed::Box;
use core::cell::Cell;

use crate::assets::AP_PREFIX;
use crate::shared::intent::{
    BusinessIntent, CertificateIntent, Intent, LinkIntent, NetworkIntent, SystemIntent, WebIntent,
};
use embassy_futures::join::{join, join4};
use embassy_net::driver::{Driver, HardwareAddress};
use embassy_net::{Config, StackResources, new};
use embassy_time::{Duration, Instant, Timer};
use iot_bsp_esp::components::credentials::CredentialStore;
use iot_bsp_esp::components::wifi::EspStation;
use iot_core::boot::Readiness;
use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::drivers::network::{Ipv4, LinkStatus, SetupHost, Ssid, Station};
use iot_core::provision::setup_ap_ssid;
use iot_core::web::DeviceKey;
use iot_core::web::WebConfig;
use iot_core::web::cert::Ca;

use crate::NetworkWorker;
use crate::runtime::feature::files::FilesHub;
use crate::runtime::feature::input::IntentBus;
use crate::runtime::feature::playback::Shared;
use crate::runtime::feature::recording::RecordingHub;
use crate::runtime::feature::voice::VoiceHub;
use crate::runtime::workers::{MediaWake, Network, NetworkInbox, PageWatch, Scan, Web};
use crate::shared::model::{DeviceFacts, HTTP_LANES};
use crate::shared::snapshot::WebState;

mod close;
mod http;
mod limits;
mod link;
mod mdns;
mod provision;
#[cfg(feature = "remote")]
mod remote;
#[cfg(not(feature = "remote"))]
#[path = "remote_off.rs"]
mod remote;
pub mod safe;
mod scan;
mod settings;
mod setup;
mod sntp;
mod store;
#[cfg(feature = "tls")]
mod tls;
#[cfg(not(feature = "tls"))]
#[path = "tls_off.rs"]
mod tls;
mod traffic;
mod watch;
mod web;
mod ws;

pub(crate) use watch::discard_setup;

/// The link's own stack: DHCP, DNS, one TCP socket per HTTP lane, one plain listener on port 80
/// that only redirects (`tls::redirect`), and the SNTP client's UDP socket.
const SOCKETS: usize = 5 + HTTP_LANES + limits::STA_PAGE_SOCKETS;

/// The setup stack: DHCP, DNS, the UDP listener, and the page's TCP sockets.
const SETUP_SOCKETS: usize = 3 + limits::PAGE_SOCKETS;

/// The entry's handles, plus the two facts only the composition root knows: readiness and the
/// heap reader.
#[derive(Clone, Copy)]
pub struct NetCtx {
    pub bus: &'static IntentBus,
    pub network: &'static Network,
    pub readiness: &'static Readiness,
    pub heap_free: fn() -> usize,
    /// The fixed facts of the board this image was built for.
    pub device: DeviceFacts,
    /// The key this boot started with; the setup page persists what it replaces it with.
    pub key: DeviceKey,
    pub web: &'static Web,
    /// A media lane changed: poke the frame loop so it draws what the browser asked for.
    pub media_wake: &'static MediaWake,
    /// The saved-recording store the link lists, downloads and plays from.
    pub recording: Option<&'static RecordingHub>,
    /// The shared-storage file service, when the board exposes files.
    pub files: Option<&'static FilesHub>,
    /// The shared remote-screen sessions; each channel routes through its own view.
    pub remote: &'static crate::runtime::feature::remote::RemoteHub,
    /// The SNTP server loaded from the stored settings.
    pub sntp_server: crate::shared::model::SntpServer,
}

/// `serve` is generic over the driver and a task may not be, so the concrete station and flash
/// land here.
#[embassy_executor::task]
pub async fn task(
    station: Box<EspStation>,
    saved: Option<Box<CredentialStore>>,
    host: SetupHost,
    has_screen: bool,
    ctx: NetCtx,
    speaker: Option<&'static Shared>,
    voice: &'static VoiceHub,
) -> ! {
    serve(station, saved, host, has_screen, ctx, speaker, voice).await
}

pub fn worker(
    station: Box<EspStation>,
    saved: Option<Box<CredentialStore>>,
    host: SetupHost,
    has_screen: bool,
    ctx: NetCtx,
) -> NetworkWorker {
    NetworkWorker::new(move |spawner, speaker, voice| {
        log::info!("[WIFI] starting the network worker");
        spawner.spawn(
            task(station, saved, host, has_screen, ctx, speaker, voice)
                .expect("the network task fits its slot"),
        );
    })
}

pub async fn serve<S, R>(
    mut station: Box<S>,
    mut saved: Option<Box<Store<R>>>,
    host: SetupHost,
    has_screen: bool,
    ctx: NetCtx,
    speaker: Option<&'static Shared>,
    voice: &'static VoiceHub,
) -> !
where
    S: Station,
    S::Device: Driver,
    R: FlashRegion,
{
    ctx.network.sntp.set_server(ctx.sntp_server);
    let device = station
        .take_device()
        .expect("the station hands its interface over on the first ask");
    let mac = mac_of(&device);
    let seed = seed_from(mac);
    let watch = LinkWatch::new(
        ctx,
        speaker,
        voice,
        saved
            .as_deref()
            .map_or(WebConfig::DEFAULT, |store| store.web()),
    );
    watch.note_mac(mac).await;
    if let Some(ca) = tls::ensure_ca(saved.as_deref_mut()) {
        let mut fingerprint = alloc::string::String::new();
        for byte in ca.fingerprint() {
            fingerprint.push_str(&alloc::format!("{byte:02X}"));
        }
        log::info!(
            "[TLS] the page serves the certificate this part keeps; anchor SHA-256 {fingerprint}"
        );
        watch.install_ca(ca).await;
    }
    let name = setup_ap_ssid(AP_PREFIX, mac);
    let setup = setup::SetupMode {
        name: &name,
        mac,
        resources: Box::leak(Box::new(StackResources::<SETUP_SOCKETS>::new())),
        host,
        has_screen,
        // A board with a page can show the passphrase; one without leaves the entry open.
        secure_on_entry: false,
    };
    watch
        .deliver(station.status(), store::any(saved.as_deref()))
        .await;
    let resources = Box::leak(Box::new(StackResources::<SOCKETS>::new()));
    let (stack, mut runner) = new(
        traffic::Counting::new(device, watch.traffic()),
        Config::dhcpv4(Default::default()),
        resources,
        seed,
    );
    log::info!("[WIFI] network stack up, DHCP requested");
    // The stack, not association or DHCP, is what the network half can prove: an AP that will
    // not answer is a live device.
    ctx.readiness.note_network();

    match join(
        join4(
            runner.run(),
            link::link(&mut *station, &stack, saved, setup, &watch),
            Box::pin(http::serve(stack, ctx.network)),
            join(
                mdns::serve(stack),
                sntp::serve(stack, ctx.bus, &ctx.network.sntp),
            ),
        ),
        join(report_stats(&watch), report_traffic(&watch)),
    )
    .await {}
}

/// Lets the last answer leave the stack before asking the system service to reset.
const REBOOT_GRACE: Duration = Duration::from_millis(300);

/// Whether a verb is the system reboot the transport lets leave before asking for it.
pub(super) fn is_reboot(intent: &BusinessIntent) -> bool {
    matches!(intent, BusinessIntent::System(SystemIntent::Reboot))
}

pub(super) async fn request_reboot(bus: &'static IntentBus) {
    Timer::after(REBOOT_GRACE).await;
    bus.send(Intent::Remote(BusinessIntent::System(SystemIntent::Reboot)))
        .await;
    core::future::pending::<()>().await;
}

async fn report_stats(watch: &LinkWatch) -> ! {
    let mut resume = ResumeClock::Idle;
    loop {
        Timer::after(Duration::from_secs(1)).await;
        watch.publish_stats();
        watch.step_resume(&mut resume);
    }
}

#[derive(Clone, Copy)]
enum ResumeClock {
    Idle,
    Paused { until: Instant, reported: u16 },
    Expiring { reported: u16 },
}

/// One activity window: any counter movement keeps that direction lit, and a quiet window
/// clears it; only a state change reaches the bus.
const TRAFFIC_WINDOW: Duration = Duration::from_millis(250);

async fn report_traffic(watch: &LinkWatch) -> ! {
    let mut last_rx = watch.traffic.rx_bytes();
    let mut last_tx = watch.traffic.tx_bytes();
    let mut reported = (false, false);
    loop {
        Timer::after(TRAFFIC_WINDOW).await;
        let rx = watch.traffic.rx_bytes();
        let tx = watch.traffic.tx_bytes();
        // A scene view's own patches and ACKs are link traffic, so counting them would turn
        // the footer arrows into a wake source and keep the scene stream patching itself.
        let current = if watch.ctx.remote.has_scene_demand() {
            (false, false)
        } else {
            (tx != last_tx, rx != last_rx)
        };
        last_rx = rx;
        last_tx = tx;
        if current != reported
            && watch
                .bus()
                .try_send(Intent::Business(BusinessIntent::Link(
                    LinkIntent::Traffic {
                        upload: current.0,
                        download: current.1,
                    },
                )))
                .is_ok()
        {
            reported = current;
        }
    }
}

pub(super) fn mac_of<D: Driver>(device: &D) -> [u8; 6] {
    match device.hardware_address() {
        HardwareAddress::Ethernet(octets) => octets,
        _ => [0; 6],
    }
}

/// The last status the panel was told, and the address it has not been told yet. A full bus
/// costs a retry, not the news.
pub(super) struct LinkWatch {
    ctx: NetCtx,
    /// The speaker the browser's voice takes; `None` on a board without one.
    speaker: Option<&'static Shared>,
    /// The outgoing ring and per-session lanes between the codec and every control session.
    voice: &'static VoiceHub,
    /// The saved-recording store the link serves.
    recording: Option<&'static RecordingHub>,
    /// The file-management service the control lane serves.
    files: Option<&'static FilesHub>,
    last: Cell<Option<LinkStatus>>,
    mac: Cell<Option<[u8; 6]>>,
    /// Kept after the panel was told once: the hello answer needs it on every request.
    hardware: Cell<[u8; 6]>,
    /// Counted here because the page cannot see the worker.
    served: Cell<u32>,
    /// Traffic both stacks' drivers have counted since boot.
    traffic: traffic::Traffic,
    /// Authenticated WebSocket frames and data messages since boot, both lanes.
    ws: traffic::WsTraffic,
    /// Authenticated WebSocket sessions open now, both lanes.
    ws_sessions: Cell<u32>,
    /// The last stats the bus accepted; unchanged values need no new wake.
    last_stats: Cell<Option<WebIntent>>,
    /// This boot's key; the setup page may replace the one it was born with.
    key: Cell<DeviceKey>,
    /// The station listeners the setup page chose.
    web: Cell<WebConfig>,
    /// The device's CA and the per-address server config; empty on a no-TLS build.
    tls: tls::Tls,
}

/// Counts one authenticated WebSocket session; dropping it covers every close path.
pub(super) struct WsSession<'a> {
    watch: &'a LinkWatch,
}

impl Drop for WsSession<'_> {
    fn drop(&mut self) {
        self.watch
            .ws_sessions
            .set(self.watch.ws_sessions.get().saturating_sub(1));
        self.watch.publish_stats();
    }
}

impl LinkWatch {
    fn new(
        ctx: NetCtx,
        speaker: Option<&'static Shared>,
        voice: &'static VoiceHub,
        web: WebConfig,
    ) -> Self {
        Self {
            ctx,
            speaker,
            voice,
            recording: ctx.recording,
            files: ctx.files,
            last: Cell::new(None),
            mac: Cell::new(None),
            hardware: Cell::new([0; 6]),
            served: Cell::new(0),
            traffic: traffic::Traffic::new(),
            ws: traffic::WsTraffic::new(),
            ws_sessions: Cell::new(0),
            last_stats: Cell::new(None),
            key: Cell::new(ctx.key),
            web: Cell::new(web),
            tls: tls::Tls::new(),
        }
    }

    /// The speaker the browser's voice takes; `None` on a board without one.
    pub(super) fn speaker(&self) -> Option<&'static Shared> {
        self.speaker
    }

    /// The voice hub the codec and every session share.
    pub(super) fn voice(&self) -> &'static VoiceHub {
        self.voice
    }

    /// The saved-recording store, when the board wired one.
    pub(super) fn recording(&self) -> Option<&'static RecordingHub> {
        self.recording
    }

    /// The file-management service, when the board exposes shared storage.
    pub(super) fn files(&self) -> Option<&'static FilesHub> {
        self.files
    }

    /// A media request changed a lane: start the frame loop drawing it.
    pub(super) fn wake_render(&self) {
        self.ctx.media_wake.signal(());
    }

    /// The last address the link held, so the leaf can name it.
    pub(super) fn note_address(&self, address: Option<[u8; 4]>) {
        self.tls.note_address(address);
    }

    /// Installs the CA the link serves and tells the state what took effect; the page reads this
    /// copy.
    pub(super) async fn install_ca(&self, ca: Ca) {
        let names = *ca.names();
        let fingerprint = ca.fingerprint();
        self.tls.set_ca(ca);
        self.bus()
            .send(Intent::Business(BusinessIntent::Certificate(
                CertificateIntent::Names(names),
            )))
            .await;
        self.bus()
            .send(Intent::Business(BusinessIntent::Certificate(
                CertificateIntent::Fingerprint(fingerprint),
            )))
            .await;
    }

    pub(super) fn anchor(&self) -> Option<alloc::vec::Vec<u8>> {
        self.tls.anchor()
    }

    fn commands(&self) -> &'static NetworkInbox {
        &self.ctx.network.commands
    }

    fn page(&self) -> &'static PageWatch {
        &self.ctx.network.page
    }

    fn scan(&self) -> &'static Scan {
        &self.ctx.network.scan
    }

    fn network(&self) -> &'static Network {
        self.ctx.network
    }

    fn bus(&self) -> &'static IntentBus {
        self.ctx.bus
    }

    fn key(&self) -> DeviceKey {
        self.key.get()
    }

    /// Takes effect for the next request; the report writes the panel's copy of the key.
    async fn note_key(&self, key: DeviceKey) {
        if self.key.replace(key) == key {
            return;
        }
        let intent = WebIntent::Key(key);
        self.ctx
            .bus
            .send(Intent::Remote(BusinessIntent::Web(intent)))
            .await;
    }

    fn web(&self) -> WebConfig {
        self.web.get()
    }

    /// Takes effect on the next request or connection; the panel already holds the config.
    fn note_web(&self, web: WebConfig) {
        if self.web.replace(web) != web {
            // The station mount reads this, so a remount follows the command that set it.
            self.publish_stats();
        }
    }

    fn state(&self) -> Option<WebState> {
        self.ctx.web.state.peek()
    }

    /// No published frame yet means serving: the first page may not have run.
    fn serving(&self) -> bool {
        self.state().is_none_or(|state| state.serving)
    }

    /// The count is absolute, so a full bus costs a stale frame, not a lost total.
    fn note_served(&self) {
        self.served.set(self.served.get().wrapping_add(1));
        self.publish_stats();
    }

    pub(super) fn traffic(&self) -> &traffic::Traffic {
        &self.traffic
    }

    fn note_ws_rx(&self, bytes: usize, message: bool) {
        self.ws.add_rx(bytes, message);
    }

    fn note_ws_tx(&self, bytes: usize, message: bool) {
        self.ws.add_tx(bytes, message);
    }

    /// Marks one authenticated WebSocket session open until the guard drops.
    pub(super) fn ws_session(&self) -> WsSession<'_> {
        self.ws_sessions
            .set(self.ws_sessions.get().saturating_add(1));
        self.publish_stats();
        WsSession { watch: self }
    }

    /// Drives the firmware-side timer for a timed server pause; a held stop has no deadline.
    fn step_resume(&self, clock: &mut ResumeClock) {
        let Some(state) = self.state() else {
            *clock = ResumeClock::Idle;
            return;
        };
        if state.serving || state.resume_secs == 0 {
            *clock = ResumeClock::Idle;
            return;
        }
        let now = Instant::now();
        match *clock {
            ResumeClock::Idle => {
                *clock = ResumeClock::Paused {
                    until: now + Duration::from_secs(u64::from(state.resume_secs)),
                    reported: state.resume_secs,
                };
            }
            ResumeClock::Paused { until, reported } => {
                if state.resume_secs > reported {
                    *clock = ResumeClock::Paused {
                        until: now + Duration::from_secs(u64::from(state.resume_secs)),
                        reported: state.resume_secs,
                    };
                    return;
                }
                let left_ms = until.saturating_duration_since(now).as_millis();
                if left_ms == 0 {
                    self.send_web(WebIntent::AutoResume);
                    *clock = ResumeClock::Expiring { reported };
                } else {
                    let secs = (left_ms.div_ceil(1_000)).min(u64::from(u16::MAX)) as u16;
                    if secs != reported {
                        self.send_web(WebIntent::ResumeIn(secs));
                        *clock = ResumeClock::Paused {
                            until,
                            reported: secs,
                        };
                    }
                }
            }
            ResumeClock::Expiring { reported } => {
                if state.resume_secs > reported {
                    *clock = ResumeClock::Paused {
                        until: now + Duration::from_secs(u64::from(state.resume_secs)),
                        reported: state.resume_secs,
                    };
                } else {
                    self.send_web(WebIntent::AutoResume);
                }
            }
        }
    }

    fn send_web(&self, intent: WebIntent) {
        let _ = self
            .ctx
            .bus
            .try_send(Intent::Business(BusinessIntent::Web(intent)));
    }

    fn publish_stats(&self) {
        let stats = WebIntent::Stats {
            served: self.served.get(),
            heap_free: self.heap_free() as u32,
            rx_bytes: self.traffic.rx_bytes(),
            tx_bytes: self.traffic.tx_bytes(),
            ws_sessions: self.ws_sessions.get(),
            ws_rx_bytes: self.ws.rx_bytes(),
            ws_tx_bytes: self.ws.tx_bytes(),
            ws_rx_messages: self.ws.rx_messages(),
            ws_tx_messages: self.ws.tx_messages(),
            web: tls::effective_web(self.web()),
        };
        if self.last_stats.get() == Some(stats) {
            return;
        }
        if self
            .ctx
            .bus
            .try_send(Intent::Business(BusinessIntent::Web(stats)))
            .is_ok()
        {
            self.last_stats.set(Some(stats));
        }
    }

    fn hardware(&self) -> [u8; 6] {
        self.hardware.get()
    }

    fn heap_free(&self) -> usize {
        (self.ctx.heap_free)()
    }

    fn device(&self) -> DeviceFacts {
        self.ctx.device
    }

    async fn note_mac(&self, mac: [u8; 6]) {
        self.hardware.set(mac);
        self.mac.set(Some(mac));
        self.flush_mac().await;
    }

    /// Publishes DHCP's gateway once; a link that drops keeps the last one.
    fn note_gateway(&self, gateway: Option<Ipv4>) {
        let Some(gateway) = gateway else {
            return;
        };
        if self.network().gateway.peek().flatten() != Some(gateway) {
            let [a, b, c, d] = gateway.octets();
            log::info!("[WIFI] gateway {a}.{b}.{c}.{d}");
            self.network().gateway.publish(&Some(gateway));
        }
    }

    /// Awaited for the same reason the status is: the page draws the access point's name from
    /// this address, so a dropped one is a box naming another device.
    async fn flush_mac(&self) {
        let Some(mac) = self.mac.get() else {
            return;
        };
        self.ctx
            .bus
            .send(Intent::Business(BusinessIntent::Link(LinkIntent::Mac(mac))))
            .await;
        self.mac.set(None);
    }

    /// Awaited, not tried: the page has no other view of the link, and the frame that lost the
    /// reading is the whole page's, not one field's. Held until the bus takes it.
    async fn deliver(&self, status: LinkStatus, saved: bool) {
        self.flush_mac().await;
        let status = LinkStatus { saved, ..status };
        if self.last.get() == Some(status) {
            return;
        }
        self.bus()
            .send(Intent::Business(BusinessIntent::Link(LinkIntent::Status(
                status,
            ))))
            .await;
        self.last.set(Some(status));
    }

    /// One scan round finished, changed list or not: the page's strip waits for this, not for a
    /// status report the radio would repeat unchanged and the dedupe would swallow.
    async fn note_round(&self) {
        self.bus()
            .send(Intent::Business(BusinessIntent::Link(LinkIntent::Scan)))
            .await;
    }

    /// Awaited, not tried: the question is asked once, and a full ring may delay it but not
    /// lose it.
    async fn request_passphrase(&self, ssid: Ssid) {
        log::info!(
            "[WIFI] nothing is kept for {:?}; the panel is what asks for a passphrase",
            ssid.as_display_text().unwrap_or("<unprintable>"),
        );
        self.ctx
            .bus
            .send(Intent::Business(BusinessIntent::Network(
                NetworkIntent::NoCopy(ssid),
            )))
            .await;
    }
}

pub(super) fn seed_from(mac: [u8; 6]) -> u64 {
    let address = mac
        .iter()
        .fold(0u64, |seed, octet| (seed << 8) | u64::from(*octet));
    (address << 16) ^ Instant::now().as_micros()
}
