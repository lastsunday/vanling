//! The link, beside the product's futures: the station's futures are not `Send`, so this is
//! all the stack one thread has.

use alloc::boxed::Box;
use core::cell::Cell;

use crate::shared::intent::{BusinessIntent, Intent, LinkIntent, NetworkIntent, WebIntent};
use embassy_futures::join::join3;
use embassy_net::driver::{Driver, HardwareAddress};
use embassy_net::{Config, StackResources};
use embassy_time::Instant;
use iot_bsp_esp::components::credentials::CredentialStore;
use iot_bsp_esp::components::wifi::EspStation;
use iot_core::boot::Readiness;
use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::drivers::network::{Ipv4, LinkStatus, SetupHost, Ssid, Station};
use iot_core::web::DeviceKey;

use crate::NetworkWorker;
use crate::runtime::feature::input::IntentBus;
use crate::runtime::workers::{Network, NetworkInbox, PageWatch, Scan, Web};
use crate::shared::model::HTTP_LANES;

mod close;
mod http;
mod link;
mod provision;
pub mod safe;
mod scan;
mod setup;
mod store;
mod watch;
mod web;

pub(crate) use watch::discard_setup;

/// The link's own stack: DHCP, DNS, and one TCP socket per HTTP lane.
const SOCKETS: usize = 2 + HTTP_LANES + web::STA_PAGE_SOCKETS;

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
) -> ! {
    serve(station, saved, host, has_screen, ctx).await
}

pub fn worker(
    station: Box<EspStation>,
    saved: Option<Box<CredentialStore>>,
    host: SetupHost,
    has_screen: bool,
    ctx: NetCtx,
) -> NetworkWorker {
    NetworkWorker::new(move |spawner| {
        log::info!("[WIFI] starting the network worker");
        spawner.spawn(
            task(station, saved, host, has_screen, ctx).expect("the network task fits its slot"),
        );
    })
}

pub async fn serve<S, R>(
    mut station: Box<S>,
    saved: Option<Box<Store<R>>>,
    host: SetupHost,
    has_screen: bool,
    ctx: NetCtx,
) -> !
where
    S: Station,
    S::Device: Driver,
    R: FlashRegion,
{
    let device = station
        .take_device()
        .expect("the station hands its interface over on the first ask");
    let mac = mac_of(&device);
    let seed = seed_from(mac);
    let watch = LinkWatch::new(ctx);
    watch.note_mac(mac).await;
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

    match join3(
        runner.run(),
        link::link(&mut *station, &stack, saved, setup, &watch),
        Box::pin(http::serve(stack, ctx.network)),
    )
    .await {}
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
    last: Cell<Option<LinkStatus>>,
    mac: Cell<Option<[u8; 6]>>,
    /// Kept after the panel was told once: the hello answer needs it on every request.
    hardware: Cell<[u8; 6]>,
    /// Counted here because the page cannot see the worker.
    served: Cell<u32>,
    /// This boot's key; the setup page may replace the one it was born with.
    key: Cell<DeviceKey>,
}

impl LinkWatch {
    fn new(ctx: NetCtx) -> Self {
        Self {
            ctx,
            last: Cell::new(None),
            mac: Cell::new(None),
            hardware: Cell::new([0; 6]),
            served: Cell::new(0),
            key: Cell::new(ctx.key),
        }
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
