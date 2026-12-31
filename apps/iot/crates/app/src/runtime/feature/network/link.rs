//! The credential rounds: what to join, what a refusal means, and the association that holds
//! it.

use alloc::boxed::Box;

use crate::state::{NetworkCommand, PageId};
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::Stack;
use embassy_net::driver::Driver;
use embassy_time::{Duration, Timer};
use iot_bsp_esp::stack;
use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::drivers::network::{
    ADDRESS_LOST_WINDOWS, AddressWatch, Credentials, Ipv4, LinkHint, LinkPhase, NetworkMode,
    ScanHistory, SetupHost, Station, same_network, setup_ap_starts_secured,
};

use super::limits;
use super::scan::round;
use super::setup::{Choice, Join, SetupMode, await_network, pick, resolve_join};
use super::store::{
    any, first_saved, forget, remark_and_publish, remember_key, remember_sntp_server,
    remember_timezone, remember_web, save,
};
use super::tls;
use super::{LinkWatch, discard_setup, web};
use crate::runtime::workers::NetworkInbox;
use crate::state::env::build_credentials;

const WINDOW_MS: u64 = 2_000;

const ADDRESS_BUDGET_MS: u64 = 30_000;

const RETRY_MS: u64 = 5_000;

/// What a refusal means follows from it: a build's network is retried, not handed back to
/// setup; the others are written to the part once they work.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Stored,
    Build,
    Typed,
}

/// Nothing else is meaningful before the splash ends, except settings that need no radio; those
/// are persisted here instead of being dropped.
async fn splash_setup<R: FlashRegion>(
    commands: &NetworkInbox,
    saved: &mut Option<Box<Store<R>>>,
) -> bool {
    loop {
        match commands.receive().await {
            NetworkCommand::SplashOver { setup } => return setup,
            NetworkCommand::SetTimezone(timezone) => {
                remember_timezone(saved.as_deref_mut(), timezone);
            }
            NetworkCommand::SetSntpServer(server) => {
                remember_sntp_server(saved.as_deref_mut(), server);
            }
            other => log::debug!("[WIFI] dropping {other:?} before the splash ends"),
        }
    }
}

pub(super) async fn link<S, R>(
    station: &mut S,
    stack: &Stack<'_>,
    saved: Option<Box<Store<R>>>,
    mut setup: SetupMode<'_>,
    watch: &LinkWatch,
) -> !
where
    S: Station,
    S::Device: Driver,
    R: FlashRegion,
{
    let mut saved = saved;
    let entry_host = setup.host;

    let setup_asked = splash_setup(watch.commands(), &mut saved).await;
    setup.secure_on_entry = setup_ap_starts_secured(setup.has_screen);
    if setup_asked {
        log::info!(
            "[WIFI] the splash asked for setup mode; the access point is the host it opens on"
        );
        setup.host = SetupHost::AccessPoint;
        let cancellable = any(saved.as_deref());
        await_network(
            station,
            stack,
            &mut saved,
            None,
            cancellable,
            &mut setup,
            watch,
        )
        .await;
        log::info!("[WIFI] setup mode is over; this device goes back to its own page");
    }

    // Joined before the saved list and never handed back to setup: it is what the build says
    // this device runs on.
    let build = build_credentials().and_then(|(ssid, password)| {
        match Credentials::from_text(ssid, password) {
            Ok(credentials) => {
                log::info!("[WIFI] this build joins the network named \"{ssid}\"");
                Some((credentials, Origin::Build))
            }
            Err(error) => {
                log::error!("[WIFI] the credentials this build was given are unusable: {error:?}");
                None
            }
        }
    });

    loop {
        let (credentials, mut origin) = match build {
            Some(chosen) => chosen,
            None => match first_saved(&saved) {
                Some(chosen) => chosen,
                None if !setup.has_screen => {
                    log::info!("[WIFI] no page surface and no saved network; waiting offline");
                    park_offline(watch, &mut saved).await
                }
                None => {
                    log::info!(
                        "[WIFI] this build was given no network and this device has saved none; it \
                         runs offline, and the panel's page names one"
                    );
                    match Box::pin(browse(watch, station, &mut saved)).await {
                        Some(chosen) => chosen,
                        None => {
                            log::info!(
                                "[WIFI] the panel asked for the access point; setup mode opens on it"
                            );
                            setup.host = SetupHost::AccessPoint;
                            let cancellable = any(saved.as_deref());
                            await_network(
                                station,
                                stack,
                                &mut saved,
                                None,
                                cancellable,
                                &mut setup,
                                watch,
                            )
                            .await;
                            log::info!(
                                "[WIFI] setup mode is over; this device goes back to its page"
                            );
                            continue;
                        }
                    }
                }
            },
        };
        let mut credentials = Box::new(credentials);
        // One credential at a time: a new one replaces the one in hand rather than waiting for
        // the next round.
        let stopped = loop {
            if origin == Origin::Stored {
                log::info!(
                    "[WIFI] this device saved a network; joining \"{}\"",
                    credentials
                        .ssid
                        .as_display_text()
                        .unwrap_or("<unprintable>"),
                );
            }
            let held = hold(
                watch,
                station,
                stack,
                credentials.as_ref(),
                origin,
                saved.as_deref_mut(),
                None,
            );
            match held.await {
                Outcome::Next(next, next_origin) => {
                    credentials = next;
                    origin = next_origin;
                }
                Outcome::Refused => break Stopped::Refused,
                Outcome::Left => break Stopped::Left,
            }
        };
        match stopped {
            Stopped::Left => {
                setup.host = entry_host;
                log::info!(
                    "[WIFI] the panel left the link; setup mode opens on the {:?} host",
                    setup.host,
                );
            }
            Stopped::Refused => log::warn!(
                "[WIFI] the saved network would not admit this device; the panel is what names \
                 the next one"
            ),
        }
        let cancellable = any(saved.as_deref());
        await_network(
            station,
            stack,
            &mut saved,
            None,
            cancellable,
            &mut setup,
            watch,
        )
        .await;
        log::info!("[WIFI] setup mode is over; this device goes back to the network it keeps");
    }
}

enum Stopped {
    Refused,
    Left,
}

async fn browse<S, R>(
    watch: &LinkWatch,
    station: &mut S,
    saved: &mut Option<Box<Store<R>>>,
) -> Option<(Credentials, Origin)>
where
    S: Station,
    R: FlashRegion,
{
    discard_setup(watch.commands());
    let mut history = Box::new(ScanHistory::new());
    loop {
        watch.page().wait_for(PageId::Network).await;
        match pick(watch, station, &mut history, saved, NetworkMode::Browsing).await {
            Choice::Network(credentials, origin) => return Some((credentials, origin)),
            Choice::SwitchHost => {
                log::info!("[WIFI] the panel asked for the access point from the list");
                return None;
            }
            Choice::Hidden => {
                log::info!("[WIFI] the panel left the list; the scan stops until it is back");
            }
            // Browsing is not setup, so neither can be asked for here.
            Choice::Cancel | Choice::SetupOpen(_) => {}
        }
    }
}

pub(super) enum Outcome {
    Next(Box<Credentials>, Origin),
    Refused,
    Left,
}

/// A hint — the channel the access point was last seen on — is tried first and dropped when it
/// fails, so the next attempt walks every channel.
pub(super) async fn hold<S, R>(
    watch: &LinkWatch,
    station: &mut S,
    stack: &Stack<'_>,
    credentials: &Credentials,
    origin: Origin,
    mut saved: Option<&mut Store<R>>,
    history: Option<&mut ScanHistory>,
) -> Outcome
where
    S: Station,
    R: FlashRegion,
{
    // Boxed like the callers' own histories: this future is one task's static pool.
    let mut own;
    let history = match history {
        Some(history) => history,
        None => {
            own = Box::new(ScanHistory::new());
            &mut *own
        }
    };
    // One allocation per association, reused by every mount in this hold: the page server is
    // rebuilt each turn. Taken *after* the link is up — 576 KiB of PSRAM zeroed before an
    // association cost the four-way handshake every attempt.
    let mut page_buffers: Option<Box<web::StationBuffers>> = None;
    let mut written = false;
    let mut hint = saved
        .as_ref()
        .map(|store| store.networks().hint_of(&credentials.ssid))
        .filter(|hint| hint.is_known());
    loop {
        // The deepest frame on this task. Sixteen inline socket lanes once made it 125,344 B and
        // overflowed the 68 KiB main stack; the lanes are boxed now, 16,304 B under the ceiling.
        // A regression shows up in `[DISPLAY] stack peak` before it panics.
        stack::note_stack_high_water();
        let began = match hint {
            Some(hint) => station.begin_connect_hinted(credentials, hint),
            None => station.begin_connect(credentials),
        };
        if let Err(error) = began {
            if hint.take().is_some() {
                log::warn!(
                    "[WIFI] the remembered access point would not take the attempt ({error:?}); \
                     scanning every channel"
                );
                continue;
            }
            log::error!("[WIFI] the radio would not take that credential: {error:?}");
            report(watch, station, saved.as_deref()).await;
            if origin != Origin::Build {
                return Outcome::Refused;
            }
            Timer::after(Duration::from_millis(RETRY_MS)).await;
            continue;
        }
        report(watch, station, saved.as_deref()).await;
        if let Err(error) = station.await_connected().await {
            if hint.take().is_some() {
                log::warn!(
                    "[WIFI] the remembered access point did not answer ({error:?}); scanning every \
                     channel"
                );
                continue;
            }
            log::error!("[WIFI] the radio would not associate: {error:?}");
            report(watch, station, saved.as_deref()).await;
            if origin != Origin::Build {
                return Outcome::Refused;
            }
            Timer::after(Duration::from_millis(RETRY_MS)).await;
            continue;
        }
        let found = station
            .status()
            .ap
            .map(|ap| LinkHint::new(ap.bssid, ap.channel))
            .filter(|hint| hint.is_known());
        hint = found;
        let mut saved_now = false;
        if let Some(store) = saved.as_deref_mut() {
            if origin != Origin::Stored && !written {
                written = true;
                saved_now = true;
                save(store, credentials, found.unwrap_or(LinkHint::NONE));
            } else if let Some(hint) = found {
                match store.learn(&credentials.ssid, hint) {
                    Ok(true) => log::info!(
                        "[WIFI] this network answers on channel {}; the next association goes \
                         straight there",
                        hint.channel
                    ),
                    Ok(false) => {}
                    Err(error) => log::warn!(
                        "[WIFI] the part would not keep the channel ({error:?}); the next boot \
                         scans for it"
                    ),
                }
            }
        }
        if saved_now {
            remark_and_publish(watch.scan(), Some(&mut *history), saved.as_deref());
        }

        let address = match select(
            wait_for_address(stack),
            Timer::after(Duration::from_millis(ADDRESS_BUDGET_MS)),
        )
        .await
        {
            Either::First(address) => address,
            Either::Second(()) => None,
        };
        watch.note_gateway(stack_gateway(stack));
        station.note_address(address);
        watch.note_address(address.map(|address| address.octets()));
        report(watch, station, saved.as_deref()).await;
        if address.is_none() {
            log::error!("[WIFI] no address within {ADDRESS_BUDGET_MS} ms");
        }

        let mut lost = AddressWatch::new(ADDRESS_LOST_WINDOWS);
        let mut last_seen: Option<(LinkPhase, Option<Ipv4>)> = None;
        let mut shown = watch.page().shows(PageId::Network);
        // Boxed: the socket buffers would otherwise sit in the network task's static pool.
        // Kept across the link's checks so a load is not cut by the clock.
        'mount: loop {
            log::info!(
                "[WIFI] {} B of heap free before the page server mounts",
                watch.heap_free()
            );
            let web = tls::effective_web(watch.web());
            if page_buffers
                .as_ref()
                .is_some_and(|buffers| !buffers.matches(web))
            {
                page_buffers = None;
            }
            let buffers =
                page_buffers.get_or_insert_with(|| Box::new(web::StationBuffers::station(web)));
            let page = web::serve::<{ limits::STA_PAGE_SOCKETS }>(
                buffers,
                *stack,
                watch.hardware(),
                watch,
                None,
                web::Site::Station(web),
            );
            let mut page = Box::pin(tls::station_page(page, *stack, watch));
            let mut remount = false;
            loop {
                let showing = watch.page().shows(PageId::Network);
                if showing && !shown && watch.scan().peek().is_none() {
                    let marks = saved.as_deref().map(|store| store.networks());
                    round(watch, station, history, marks, NetworkMode::Link).await;
                }
                shown = showing;
                match select3(
                    Timer::after(Duration::from_millis(WINDOW_MS)),
                    watch.commands().receive(),
                    &mut page,
                )
                .await
                {
                    Either3::Second(NetworkCommand::Join(asked)) => {
                        match resolve_join(asked, saved.as_deref()) {
                            Join::Found(next, origin) => {
                                if same_network(&next, credentials) {
                                    log::debug!(
                                        "[WIFI] a join for the network already held was ignored"
                                    );
                                    continue;
                                }
                                log::info!(
                                    "[WIFI] the panel named another network; leaving this one"
                                );
                                let _ = station.disconnect().await;
                                return Outcome::Next(Box::new(next), origin);
                            }
                            Join::Missing(ssid) => watch.request_passphrase(ssid).await,
                        }
                    }
                    Either3::Second(NetworkCommand::Leave) => {
                        log::info!(
                            "[WIFI] the panel asked to leave this network; the link is down"
                        );
                        let _ = station.disconnect().await;
                        report(watch, station, saved.as_deref()).await;
                        return Outcome::Left;
                    }
                    Either3::Second(NetworkCommand::Forget(ssid)) => {
                        forget(
                            watch.scan(),
                            saved.as_deref_mut(),
                            Some(&mut *history),
                            &ssid,
                        );
                        continue;
                    }
                    Either3::Second(NetworkCommand::SetKey(key)) => {
                        remember_key(saved.as_deref_mut(), key);
                        watch.note_key(key).await;
                        continue;
                    }
                    Either3::Second(NetworkCommand::SetWeb(web)) => {
                        remember_web(saved.as_deref_mut(), web);
                        watch.note_web(web);
                        remount = true;
                        break;
                    }
                    Either3::Second(NetworkCommand::SetCertNames(names)) => {
                        if let Some(ca) = tls::set_cert_names(saved.as_deref_mut(), names) {
                            watch.install_ca(ca).await;
                        }
                        continue;
                    }
                    Either3::Second(NetworkCommand::RegenerateCa) => {
                        if let Some(ca) = tls::regenerate_ca(saved.as_deref_mut()) {
                            watch.install_ca(ca).await;
                        }
                        continue;
                    }
                    Either3::Second(NetworkCommand::SetTimezone(timezone)) => {
                        remember_timezone(saved.as_deref_mut(), timezone);
                        continue;
                    }
                    Either3::Second(NetworkCommand::SetSntpServer(server)) => {
                        remember_sntp_server(saved.as_deref_mut(), server);
                        continue;
                    }
                    // The page asks for a list even while the link holds: a connected station had
                    // nothing to scan, so it drew an empty band forever.
                    Either3::Second(NetworkCommand::ScanNow) => {
                        let marks = saved.as_deref().map(|store| store.networks());
                        round(watch, station, history, marks, NetworkMode::Link).await;
                        continue;
                    }
                    // Setup requests belong to a phase that is not running.
                    Either3::Second(_) => {}
                    Either3::First(()) => {}
                    Either3::Third(never) => match never {},
                }
                let address = stack_address(stack);
                watch.note_gateway(stack_gateway(stack));
                station.note_address(address);
                watch.note_address(address.map(|address| address.octets()));
                let status = station.status();
                if status.phase == LinkPhase::Connected && !station.is_connected() {
                    log::warn!("[WIFI] the driver no longer holds the station; associating again");
                    station.note_address(None);
                    report(watch, station, saved.as_deref()).await;
                    break;
                }
                report(watch, station, saved.as_deref()).await;
                let seen = (status.phase, address);
                let level = if last_seen == Some(seen) {
                    log::Level::Debug
                } else {
                    last_seen = Some(seen);
                    log::Level::Info
                };
                match address {
                    Some(address) => {
                        let [a, b, c, d] = address.octets();
                        log::log!(level, "[WIFI] {:?}, address {a}.{b}.{c}.{d}", status.phase);
                        lost.observe(Some(address));
                        continue;
                    }
                    None => log::log!(
                        level,
                        "[WIFI] {:?}, no address for {} windows",
                        status.phase,
                        lost.missing() + 1,
                    ),
                }
                if lost.observe(None) {
                    log::warn!(
                        "[WIFI] no address for {ADDRESS_LOST_WINDOWS} windows; leaving and associating again"
                    );
                    break;
                }
            }
            if remount {
                continue 'mount;
            }
            break;
        }

        let _ = station.disconnect().await;
        Timer::after(Duration::from_millis(RETRY_MS)).await;
    }
}

/// Waits offline for settings that still need the credential store. The SNTP task keeps its
/// own live config and manual trigger; this loop only persists what the command inbox carries.
async fn park_offline<R: FlashRegion>(watch: &LinkWatch, saved: &mut Option<Box<Store<R>>>) -> ! {
    loop {
        match watch.commands().receive().await {
            NetworkCommand::SetTimezone(timezone) => {
                remember_timezone(saved.as_deref_mut(), timezone);
            }
            NetworkCommand::SetSntpServer(server) => {
                remember_sntp_server(saved.as_deref_mut(), server);
            }
            NetworkCommand::SetKey(key) => {
                remember_key(saved.as_deref_mut(), key);
                watch.note_key(key).await;
            }
            NetworkCommand::SetWeb(web) => {
                remember_web(saved.as_deref_mut(), web);
                watch.note_web(web);
            }
            _ => {}
        }
    }
}

async fn report<S: Station, R: FlashRegion>(
    watch: &LinkWatch,
    station: &S,
    saved: Option<&Store<R>>,
) {
    watch.deliver(station.status(), any(saved)).await;
    watch.publish_stats();
}

fn stack_address(stack: &Stack<'_>) -> Option<Ipv4> {
    stack
        .config_v4()
        .map(|config| Ipv4::from_octets(config.address.address().octets()))
}

fn stack_gateway(stack: &Stack<'_>) -> Option<Ipv4> {
    stack
        .config_v4()
        .and_then(|config| config.gateway)
        .map(|gateway| Ipv4::from_octets(gateway.octets()))
}

pub(super) async fn wait_for_address(stack: &Stack<'_>) -> Option<Ipv4> {
    loop {
        if let Some(address) = stack_address(stack) {
            return Some(address);
        }
        stack.wait_config_up().await;
    }
}
