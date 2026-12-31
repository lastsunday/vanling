//! Setup mode: the panel's list and the access point's page, one host at a time.

use alloc::boxed::Box;

use crate::state::{NetworkCommand, PageId};
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::driver::Driver;
use embassy_net::{Stack, StackResources, new};
use embassy_time::{Duration, Timer};
use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::drivers::network::{
    Credentials, JoinRequest, LinkPhase, LinkStatus, NetworkMode, ScanHistory, SetupHost, Ssid,
    Station, scans_on_entry,
};

use super::link::{Origin, Outcome, hold};
use super::scan::{Rest, round, scan, wait};
use super::store::{
    any, forget, remember_key, remember_sntp_server, remember_timezone, remember_web,
};
use super::tls;
use super::{LinkWatch, SETUP_SOCKETS, discard_setup, mac_of, provision, seed_from, traffic};

/// One value, because a session on the panel and one on the access point are the same session.
pub(super) struct SetupMode<'d> {
    pub(super) name: &'d Ssid,
    pub(super) mac: [u8; 6],
    pub(super) resources: &'d mut StackResources<SETUP_SOCKETS>,
    pub(super) host: SetupHost,
    /// Set once by `link`, so every host and every entry agree.
    pub(super) secure_on_entry: bool,
    pub(super) has_screen: bool,
}

pub(super) enum Choice {
    Network(Credentials, Origin),
    /// The panel left the list; browsing waits for it to come back.
    Hidden,
    Cancel,
    SwitchHost,
    /// Put the access point up again; `true` is open.
    SetupOpen(bool),
}

pub(super) async fn await_network<S, R>(
    station: &mut S,
    stack: &Stack<'_>,
    saved: &mut Option<Box<Store<R>>>,
    first: Option<(Credentials, Origin)>,
    cancellable: bool,
    setup: &mut SetupMode<'_>,
    watch: &LinkWatch,
) where
    S: Station,
    S::Device: Driver,
    R: FlashRegion,
{
    let mut pending = first;
    let mut history = Box::new(ScanHistory::new());
    loop {
        let (credentials, origin) = match pending.take() {
            Some(chosen) => chosen,
            None => {
                match setup_session(station, &mut history, saved, cancellable, setup, watch).await {
                    Some(chosen) => chosen,
                    None => return,
                }
            }
        };
        log::info!(
            "[WIFI] joining the network setup named: \"{}\"",
            credentials
                .ssid
                .as_display_text()
                .unwrap_or("<unprintable>"),
        );
        match hold(
            watch,
            station,
            stack,
            &credentials,
            origin,
            saved.as_deref_mut(),
            Some(&mut history),
        )
        .await
        {
            Outcome::Next(next, origin) => pending = Some((*next, origin)),
            Outcome::Refused | Outcome::Left => {}
        }
    }
}

async fn setup_session<S, R>(
    station: &mut S,
    history: &mut ScanHistory,
    saved: &mut Option<Box<Store<R>>>,
    cancellable: bool,
    setup: &mut SetupMode<'_>,
    watch: &LinkWatch,
) -> Option<(Credentials, Origin)>
where
    S: Station,
    S::Device: Driver,
    R: FlashRegion,
{
    discard_setup(watch.commands());
    loop {
        match setup.host {
            SetupHost::Panel => {
                let mode = NetworkMode::Setup {
                    host: SetupHost::Panel,
                    cancellable,
                };
                watch
                    .deliver(station.status().with_mode(mode), any(saved.as_deref()))
                    .await;
                match pick(watch, station, history, saved, mode).await {
                    Choice::Network(credentials, origin) => return Some((credentials, origin)),
                    Choice::SwitchHost => setup.host = SetupHost::AccessPoint,
                    Choice::Cancel => {
                        log::info!("[WIFI] the panel closed setup mode; the list goes down");
                        return None;
                    }
                    // The access point is not up on this host, so there is nothing to reopen.
                    Choice::SetupOpen(_) | Choice::Hidden => {}
                }
            }
            SetupHost::AccessPoint => {
                let mode = NetworkMode::Setup {
                    host: SetupHost::AccessPoint,
                    cancellable,
                };
                // The page opens with this list: scanning once the access point is up takes
                // the radio off the air while the phone is still joining.
                round(
                    watch,
                    station,
                    history,
                    saved.as_deref().map(|store| store.networks()),
                    mode,
                )
                .await;
                let secured = setup.secure_on_entry;
                let device = match station.begin_setup(setup.name, secured) {
                    Ok(device) => device,
                    Err(error) => {
                        // Back to the panel rather than parked: the page must hear why the
                        // access point is not up, and the panel can ask again.
                        log::error!("[WIFI] the setup access point would not come up: {error:?}");
                        setup.host = SetupHost::Panel;
                        watch
                            .deliver(
                                LinkStatus {
                                    phase: LinkPhase::Failed(error),
                                    ..station.status().with_mode(NetworkMode::Setup {
                                        host: SetupHost::Panel,
                                        cancellable,
                                    })
                                },
                                any(saved.as_deref()),
                            )
                            .await;
                        Timer::after(Duration::from_millis(AP_RETRY_MS)).await;
                        continue;
                    }
                };
                let seed = seed_from(mac_of(&device));
                let (stack, runner) = new(
                    traffic::Counting::new(device, watch.traffic()),
                    provision::setup_config(),
                    &mut *setup.resources,
                    seed,
                );
                log::info!(
                    "[WIFI] setup access point \"{}\" is up, {}",
                    setup.name.as_display_text().unwrap_or("<not drawable>"),
                    if secured {
                        "under a passphrase"
                    } else {
                        "open"
                    },
                );
                watch
                    .deliver(station.status().with_mode(mode), any(saved.as_deref()))
                    .await;

                // Boxed, not inline: the server's socket buffers would otherwise sit in the
                // product's one task, whose static pool is the scarce resource on the S3.
                let page_read = provision::PageRead::new();
                let mut page_serve = Box::pin(provision::serve(
                    stack, runner, setup.mac, watch, &page_read,
                ));
                log::info!(
                    "[HEAP] {} B free with setup mode's future up",
                    watch.heap_free()
                );
                loop {
                    let ending = select3(
                        pick(watch, station, history, saved, mode),
                        &mut page_serve,
                        page_idle(&page_read),
                    )
                    .await;
                    match ending {
                        Either3::First(Choice::Network(credentials, origin)) => {
                            lower_setup(station);
                            return Some((credentials, origin));
                        }
                        Either3::Second(never) => match never {},
                        Either3::First(Choice::SwitchHost) => {
                            log::info!(
                                "[WIFI] the panel took its own host back; the access point goes down"
                            );
                            lower_setup(station);
                            setup.host = SetupHost::Panel;
                            break;
                        }
                        Either3::First(Choice::SetupOpen(open)) => {
                            let next = !open;
                            // Down and up, not `retune_setup` in place: that restart lands on top
                            // of the phone's join, and `[实测]` left it connected with nothing
                            // reachable (`@/records/iot/wifi.md`).
                            log::info!(
                                "[WIFI] the setup access point comes down and goes back up {}",
                                if next { "under a passphrase" } else { "open" }
                            );
                            lower_setup(station);
                            setup.secure_on_entry = next;
                            break;
                        }
                        Either3::First(Choice::Cancel) => {
                            log::info!(
                                "[WIFI] the panel closed setup mode; the access point goes down"
                            );
                            lower_setup(station);
                            return None;
                        }
                        Either3::First(Choice::Hidden) => {}
                        Either3::Third(()) if setup.has_screen => {
                            log::info!(
                                "[WIFI] nobody read the page in {} s; the access point goes down",
                                SETUP_IDLE_MS / 1_000
                            );
                            lower_setup(station);
                            setup.host = SetupHost::Panel;
                            break;
                        }
                        Either3::Third(()) => {
                            log::info!(
                                "[WIFI] nobody read the page in {} s; the access point goes down \
                                 and the saved network is tried again",
                                SETUP_IDLE_MS / 1_000
                            );
                            lower_setup(station);
                            watch.deliver(station.status(), any(saved.as_deref())).await;
                            return None;
                        }
                    }
                }
            }
        }
    }
}

const SETUP_IDLE_MS: u64 = 180_000;

/// A failed access point is retried after this, so a driver that will not take it does not spin.
const AP_RETRY_MS: u64 = 1_000;

fn lower_setup<S: Station>(station: &mut S) {
    if let Err(error) = station.end_setup() {
        log::warn!("[WIFI] the setup access point would not come down: {error:?}");
    }
}

async fn page_idle(page_read: &provision::PageRead) {
    loop {
        match select(
            Timer::after(Duration::from_millis(SETUP_IDLE_MS)),
            page_read.wait(),
        )
        .await
        {
            Either::First(()) => return,
            Either::Second(()) => {}
        }
    }
}

/// Every command taken here is either acted on or known to be stale.
pub(super) async fn pick<S, R>(
    watch: &LinkWatch,
    station: &mut S,
    history: &mut ScanHistory,
    saved: &mut Option<Box<Store<R>>>,
    mode: NetworkMode,
) -> Choice
where
    S: Station,
    R: FlashRegion,
{
    let mut empty_rounds: u8 = 0;
    let mut idle_rounds: u8 = 0;
    let mut panel_was_showing = false;
    // See `scans_on_entry`: the access point's first round waits for the page instead.
    let mut waiting = !scans_on_entry(mode);
    loop {
        let showing = watch.page().shows(PageId::Network);
        // Browsing ends when the panel leaves; setup keeps the scan up for the phone.
        if mode.is_browsing() && !showing {
            return Choice::Hidden;
        }
        if showing && !panel_was_showing {
            empty_rounds = 0;
            idle_rounds = 0;
            history.clear();
        }
        panel_was_showing = showing;
        let round = if waiting {
            waiting = false;
            wait(watch).await
        } else {
            scan(
                watch,
                station,
                history,
                saved.as_deref().map(|store| store.networks()),
                &mut empty_rounds,
                &mut idle_rounds,
                mode,
            )
            .await
        };
        match round {
            Rest::Again => {}
            Rest::Left if mode.is_browsing() => return Choice::Hidden,
            Rest::Left => {}
            Rest::Command(command) => match command {
                NetworkCommand::Join(asked) => match resolve_join(asked, saved.as_deref()) {
                    Join::Found(credentials, origin) => {
                        return Choice::Network(credentials, origin);
                    }
                    Join::Missing(ssid) => watch.request_passphrase(ssid).await,
                },
                NetworkCommand::Forget(ssid) => {
                    forget(watch.scan(), saved.as_deref_mut(), Some(history), &ssid);
                }
                NetworkCommand::SetKey(key) => {
                    remember_key(saved.as_deref_mut(), key);
                    watch.note_key(key).await;
                }
                NetworkCommand::SetWeb(web) => {
                    remember_web(saved.as_deref_mut(), web);
                    watch.note_web(web);
                }
                NetworkCommand::SetCertNames(names) => {
                    if let Some(ca) = tls::set_cert_names(saved.as_deref_mut(), names) {
                        watch.install_ca(ca).await;
                    }
                }
                NetworkCommand::RegenerateCa => {
                    if let Some(ca) = tls::regenerate_ca(saved.as_deref_mut()) {
                        watch.install_ca(ca).await;
                    }
                }
                NetworkCommand::SetTimezone(timezone) => {
                    remember_timezone(saved.as_deref_mut(), timezone);
                }
                NetworkCommand::SetSntpServer(server) => {
                    remember_sntp_server(saved.as_deref_mut(), server);
                }
                NetworkCommand::SwitchHost { from } if mode.host() == Some(from) => {
                    return Choice::SwitchHost;
                }
                NetworkCommand::LeaveSetup { from }
                    if mode.is_setup() && mode.host() == Some(from) =>
                {
                    return Choice::Cancel;
                }
                NetworkCommand::SetupOpen { from, open }
                    if mode.host() == Some(SetupHost::AccessPoint)
                        && from == SetupHost::AccessPoint =>
                {
                    return Choice::SetupOpen(open);
                }
                // Made on the other host, or outside the mode it belongs to.
                _ => {}
            },
        }
    }
}

/// `#[must_use]`: a `Missing` nobody answers is a panel that never asks for its passphrase.
#[must_use]
pub(super) enum Join {
    Found(Credentials, Origin),
    Missing(Ssid),
}

pub(super) fn resolve_join<R: FlashRegion>(asked: JoinRequest, saved: Option<&Store<R>>) -> Join {
    match asked {
        JoinRequest::Typed(credentials) => Join::Found(credentials, Origin::Typed),
        JoinRequest::Held(ssid) => match saved.and_then(|store| store.networks().copy_of(&ssid)) {
            Some(credentials) => Join::Found(credentials, Origin::Stored),
            None => Join::Missing(ssid),
        },
    }
}
