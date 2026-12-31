//! The copy on the part: which networks are kept, writing the one that just worked, and
//! putting the list's marks back after a save or a forget.

use alloc::boxed::Box;

use crate::shared::model::{SntpServer, UtcOffset};
use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::drivers::network::{Credentials, LinkHint, SavedNetworks, ScanHistory, Ssid};
use iot_core::web::WebConfig;
use iot_core::web::key::DeviceKey;

use super::link::Origin;
use crate::runtime::workers::Scan;

/// Whether the part holds any network at all. No store — a board with no partition — is the
/// same answer as an empty one.
pub(super) fn any<R: FlashRegion>(saved: Option<&Store<R>>) -> bool {
    saved.is_some_and(|store| !store.networks().is_empty())
}

/// Whether a scan's view of the store holds any network; the list carries the marks, not the
/// records.
pub(super) fn any_marked(saved: Option<&SavedNetworks>) -> bool {
    saved.is_some_and(|networks| !networks.is_empty())
}

pub(super) fn first_saved<R: FlashRegion>(
    saved: &Option<Box<Store<R>>>,
) -> Option<(Credentials, Origin)> {
    saved
        .as_ref()
        .and_then(|store| store.networks().iter().next())
        .map(|credentials| (credentials, Origin::Stored))
}

pub(super) fn save<R: FlashRegion>(
    store: &mut Store<R>,
    credentials: &Credentials,
    hint: LinkHint,
) {
    match store.remember_with_hint(credentials, hint) {
        Ok(true) => {
            log::info!("[WIFI] this network was already saved, so the saved copy was updated")
        }
        Ok(false) => log::info!("[WIFI] this network is saved for the next boot"),
        Err(error) => {
            log::warn!("[WIFI] the part would not keep the network ({error:?}); this session only")
        }
    }
}

/// Keeps the key the setup page chose. The page already switched the running key, so a part
/// that refuses the write costs the next boot, not this one.
pub(super) fn remember_key<R: FlashRegion>(saved: Option<&mut Store<R>>, key: DeviceKey) {
    match saved {
        Some(store) => match store.set_key(Some(key)) {
            Ok(true) => log::info!("[WEB] the device key is kept across resets"),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[WEB] the part would not keep the device key ({error:?}); this boot only"
            ),
        },
        None => log::warn!(
            "[WEB] this board keeps no credential store, so the device key dies with the power"
        ),
    }
}

/// Keeps the station listeners the setup page chose for the next mount.
pub(super) fn remember_web<R: FlashRegion>(saved: Option<&mut Store<R>>, web: WebConfig) {
    match saved {
        Some(store) => match store.set_web(web) {
            Ok(true) => log::info!(
                "[WEB] the station listeners are kept: http {}, https {}, redirect {}",
                web.http,
                web.https,
                web.redirect
            ),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[WEB] the part would not keep the web settings ({error:?}); this boot only"
            ),
        },
        None => log::warn!(
            "[WEB] this board keeps no credential store, so the web settings die with the power"
        ),
    }
}

/// Keeps the fixed local display offset for the next boot.
pub(super) fn remember_timezone<R: FlashRegion>(saved: Option<&mut Store<R>>, timezone: UtcOffset) {
    match saved {
        Some(store) => match store.set_timezone(timezone) {
            Ok(true) => log::info!("[CLOCK] timezone kept as {}", timezone.minutes()),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[CLOCK] the part would not keep the timezone ({error:?}); this boot only"
            ),
        },
        None => log::warn!("[CLOCK] this board keeps no credential store; the timezone is lost"),
    }
}

/// Keeps the selected SNTP server for the next boot.
pub(super) fn remember_sntp_server<R: FlashRegion>(
    saved: Option<&mut Store<R>>,
    server: SntpServer,
) {
    match saved {
        Some(store) => match store.set_sntp_server(server) {
            Ok(true) => log::info!("[CLOCK] SNTP server kept as {}", server.as_str()),
            Ok(false) => {}
            Err(error) => log::warn!(
                "[CLOCK] the part would not keep the SNTP server ({error:?}); this boot only"
            ),
        },
        None => log::warn!("[CLOCK] this board keeps no credential store; the SNTP server is lost"),
    }
}

/// Forgets a network and hands the re-marked list back: the panel and the phone draw the same
/// marks, so neither may be updated without the other.
pub(super) fn forget<R: FlashRegion>(
    scan: &'static Scan,
    mut saved: Option<&mut Store<R>>,
    history: Option<&mut ScanHistory>,
    ssid: &Ssid,
) {
    match saved.as_deref_mut() {
        Some(store) => match store.forget(ssid) {
            Ok(true) => log::info!(
                "[WIFI] {:?} is forgotten; the next boot will not join it",
                ssid.as_display_text().unwrap_or("<unprintable>"),
            ),
            Ok(false) => log::info!(
                "[WIFI] the panel asked to forget {:?}, which this device had not saved",
                ssid.as_display_text().unwrap_or("<unprintable>"),
            ),
            Err(error) => log::warn!(
                "[WIFI] the part would not drop the saved network ({error:?}); this session only"
            ),
        },
        None => log::warn!("[WIFI] the panel asked to forget a network, but this board keeps none"),
    }
    remark_and_publish(scan, history, saved.as_deref());
}

/// Hands the re-marked list to both consumers at once: a refresh that reached one and not the
/// other would leave the phone and the panel showing different lists. The session's own history
/// is the better source while it exists; outside one, the list the page already draws is.
pub(super) fn remark_and_publish<R: FlashRegion>(
    scan: &'static Scan,
    history: Option<&mut ScanHistory>,
    saved: Option<&Store<R>>,
) {
    let marks = saved.map(|store| store.networks());
    match history {
        Some(history) => {
            if let Some(list) = history.marked(marks) {
                scan.publish(&list);
            }
        }
        None => scan.remark(marks),
    }
}
