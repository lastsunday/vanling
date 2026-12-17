//! The link, beside the product's futures: the station's futures are not `Send`, so this is
//! all the stack one thread has.

use alloc::boxed::Box;
use core::cell::Cell;
#[cfg(feature = "tls")]
use core::cell::RefCell;

use crate::shared::intent::{BusinessIntent, Intent, LinkIntent, NetworkIntent, WebIntent};
use embassy_futures::join::join4;
use embassy_net::driver::{Driver, HardwareAddress};
use embassy_net::{Config, StackResources};
use embassy_time::Instant;
use iot_bsp_esp::components::credentials::CredentialStore;
use iot_bsp_esp::components::wifi::EspStation;
use iot_core::boot::Readiness;
#[cfg(feature = "tls")]
use iot_core::drivers::credentials::CertNames;
use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::drivers::network::{Ipv4, LinkStatus, SetupHost, Ssid, Station};
use iot_core::web::DeviceKey;

use crate::NetworkWorker;
use crate::runtime::feature::input::IntentBus;
use crate::runtime::feature::playback::Shared;
use crate::runtime::feature::voice::VoiceHub;
use crate::runtime::workers::{MediaWake, Network, NetworkInbox, PageWatch, Scan, Web};
use crate::shared::model::HTTP_LANES;

mod close;
mod http;
mod link;
mod mdns;
mod provision;
pub mod safe;
mod scan;
mod setup;
mod store;
#[cfg(feature = "tls")]
mod tls;
mod watch;
mod web;
mod ws;

pub(crate) use watch::discard_setup;

/// The link's own stack: DHCP, DNS, one TCP socket per HTTP lane, and one plain listener on
/// port 80 that only redirects (`web::redirect`).
const SOCKETS: usize = 4 + HTTP_LANES + web::STA_PAGE_SOCKETS;

/// The setup stack: DHCP, DNS, the UDP listener, and the page's TCP sockets.
const SETUP_SOCKETS: usize = 3 + provision::PAGE_SOCKETS;

/// The entry's handles, plus the two facts only the composition root knows: readiness and the
/// heap reader.
#[derive(Clone, Copy)]
pub struct NetCtx {
    pub bus: &'static IntentBus,
    pub network: &'static Network,
    pub readiness: &'static Readiness,
    pub heap_free: fn() -> usize,
    /// The heap this image started with, for the page's percentage.
    pub heap_total: usize,
    /// The part the image was built for.
    pub chip: &'static str,
    /// The key this boot started with; the setup page persists what it replaces it with.
    pub key: DeviceKey,
    pub web: &'static Web,
    /// A media lane changed: poke the frame loop so it draws what the browser asked for.
    pub media_wake: &'static MediaWake,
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
    saved: Option<Box<Store<R>>>,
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
    #[cfg(feature = "tls")]
    let mut saved = saved;
    let device = station
        .take_device()
        .expect("the station hands its interface over on the first ask");
    let mac = mac_of(&device);
    let seed = seed_from(mac);
    let watch = LinkWatch::new(ctx, speaker, voice);
    watch.note_mac(mac).await;
    #[cfg(feature = "tls")]
    if let Some(ca) = store::ensure_ca(saved.as_deref_mut()) {
        let mut fingerprint = alloc::string::String::new();
        for byte in ca.fingerprint() {
            fingerprint.push_str(&alloc::format!("{byte:02X}"));
        }
        log::info!(
            "[TLS] the page serves the certificate this part keeps; anchor SHA-256 {fingerprint}"
        );
        watch.set_ca(ca);
    }
    let name = iot_core::provision::setup_ap_ssid(crate::assets::AP_PREFIX, mac);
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
    let (stack, mut runner) =
        embassy_net::new(device, Config::dhcpv4(Default::default()), resources, seed);
    log::info!("[WIFI] network stack up, DHCP requested");
    // The stack, not association or DHCP, is what the network half can prove: an AP that will
    // not answer is a live device.
    ctx.readiness.note_network();

    match join4(
        runner.run(),
        link::link(&mut *station, &stack, saved, setup, &watch),
        Box::pin(http::serve(stack, ctx.network)),
        mdns::serve(stack),
    )
    .await {}
}

pub(super) fn mac_of<D: Driver>(device: &D) -> [u8; 6] {
    match device.hardware_address() {
        HardwareAddress::Ethernet(octets) => octets,
        _ => [0; 6],
    }
}

/// The config built for one address; a renewing lease or a new network changes it.
#[cfg(feature = "tls")]
struct BuiltConfig {
    address: Option<[u8; 4]>,
    config: alloc::sync::Arc<rustls::ServerConfig>,
}

/// The last status the panel was told, and the address it has not been told yet. A full bus
/// costs a retry, not the news.
pub(super) struct LinkWatch {
    ctx: NetCtx,
    /// The speaker the browser's voice takes; `None` on a board without one.
    speaker: Option<&'static Shared>,
    /// The outgoing ring and per-session lanes between the codec and every control session.
    voice: &'static VoiceHub,
    last: Cell<Option<LinkStatus>>,
    mac: Cell<Option<[u8; 6]>>,
    /// Kept after the panel was told once: the hello answer needs it on every request.
    hardware: Cell<[u8; 6]>,
    /// Counted here because the page cannot see the worker.
    served: Cell<u32>,
    /// This boot's key; the setup page may replace the one it was born with.
    key: Cell<DeviceKey>,
    /// The address the page is reached at; the leaf's SAN follows it.
    address: Cell<Option<[u8; 4]>>,
    #[cfg(feature = "tls")]
    /// The device's CA, made on the first boot that finds no scalar in the record.
    ca: RefCell<Option<iot_core::web::cert::Ca>>,
    #[cfg(feature = "tls")]
    /// The config built for the address above; `None` until an accept asks or the CA moves.
    secure: RefCell<Option<BuiltConfig>>,
}

impl LinkWatch {
    fn new(ctx: NetCtx, speaker: Option<&'static Shared>, voice: &'static VoiceHub) -> Self {
        Self {
            ctx,
            speaker,
            voice,
            last: Cell::new(None),
            mac: Cell::new(None),
            hardware: Cell::new([0; 6]),
            served: Cell::new(0),
            key: Cell::new(ctx.key),
            address: Cell::new(None),
            #[cfg(feature = "tls")]
            ca: RefCell::new(None),
            #[cfg(feature = "tls")]
            secure: RefCell::new(None),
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

    /// A media request changed a lane: start the frame loop drawing it.
    pub(super) fn wake_render(&self) {
        self.ctx.media_wake.signal(());
    }

    /// The last address the link held, so the leaf can name it.
    pub(super) fn note_address(&self, address: Option<[u8; 4]>) {
        self.address.set(address);
        // Build the leaf now, while no audio is running: the first page load otherwise pays the
        // key generation and its CA signature (~360 ms) on top of the handshake.
        #[cfg(feature = "tls")]
        let _ = self.secure();
    }

    #[cfg(feature = "tls")]
    pub(super) fn address(&self) -> Option<[u8; 4]> {
        self.address.get()
    }

    #[cfg(feature = "tls")]
    pub(super) fn set_ca(&self, ca: iot_core::web::cert::Ca) {
        self.ca.replace(Some(ca));
        self.secure.replace(None);
    }

    /// The anchor's fingerprint and the extra names, for the page.
    #[cfg(feature = "tls")]
    pub(super) fn cert(&self) -> Option<([u8; 32], CertNames)> {
        self.ca
            .borrow()
            .as_ref()
            .map(|ca| (ca.fingerprint(), *ca.names()))
    }

    /// The DER a browser installs, copied so the answer outlives this borrow.
    #[cfg(feature = "tls")]
    pub(super) fn anchor(&self) -> Option<alloc::vec::Vec<u8>> {
        self.ca.borrow().as_ref().map(|ca| ca.der().to_vec())
    }

    /// Built once per address; a renewing lease or a new network rebuilds it against the same
    /// CA, so the anchor a browser installed keeps working.
    #[cfg(feature = "tls")]
    pub(super) fn secure(&self) -> Option<alloc::sync::Arc<rustls::ServerConfig>> {
        let address = self.address.get();
        let mut secure = self.secure.borrow_mut();
        if let Some(built) = secure.as_ref()
            && built.address == address
        {
            return Some(built.config.clone());
        }
        let ca = self.ca.borrow();
        let config = tls::config(ca.as_ref()?, address)?;
        *secure = Some(BuiltConfig {
            address,
            config: config.clone(),
        });
        Some(config)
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

    /// Takes effect for the next request; the record write follows as a command.
    fn note_key(&self, key: DeviceKey) {
        if self.key.replace(key) == key {
            return;
        }
        let intent = WebIntent::Key(key);
        let _ = self
            .ctx
            .bus
            .try_send(Intent::Business(BusinessIntent::Web(intent)));
    }

    fn state(&self) -> Option<crate::shared::snapshot::WebState> {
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

    fn publish_stats(&self) {
        let stats = WebIntent::Stats {
            served: self.served.get(),
            heap_free: self.heap_free() as u32,
        };
        let _ = self
            .ctx
            .bus
            .try_send(Intent::Business(BusinessIntent::Web(stats)));
    }

    fn hardware(&self) -> [u8; 6] {
        self.hardware.get()
    }

    fn heap_free(&self) -> usize {
        (self.ctx.heap_free)()
    }

    fn heap_total(&self) -> usize {
        self.ctx.heap_total
    }

    fn chip(&self) -> &'static [u8] {
        self.ctx.chip.as_bytes()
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

async fn park() -> ! {
    core::future::pending().await
}
