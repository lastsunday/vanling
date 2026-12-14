//! The copy on the part: which networks are kept, writing the one that just worked, and
//! putting the list's marks back after a save or a forget.

use alloc::boxed::Box;

use iot_core::drivers::credentials::{FlashRegion, Store};
use iot_core::drivers::network::{Credentials, LinkHint, SavedNetworks, ScanHistory, Ssid};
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

/// Hands the re-marked list to both consumers at once. A refresh that reached one and not the
/// other would leave the phone and the panel showing different lists.
///
/// The session's own history is the better source while it exists: it keeps the round's
/// bookkeeping in step with the marks. Outside a session — the browse pass that named the
/// network a moment before it was written — there is no history left, and the list the page is
/// already drawing is the one to mark.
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

/// The CA the record holds, made and written once when this part has none. A board with no
/// store keeps the CA for this boot only.
#[cfg(feature = "tls")]
pub(super) fn ensure_ca<R: FlashRegion>(
    saved: Option<&mut Store<R>>,
) -> Option<iot_core::web::cert::Ca> {
    let store = saved?;
    if let Some(scalar) = store.ca().copied()
        && let Some(ca) = iot_core::web::cert::Ca::from_scalar(&scalar, *store.names())
    {
        return Some(ca);
    }
    let (ca, scalar) = iot_core::web::cert::Ca::generate(super::tls::entropy, *store.names())?;
    match store.set_ca(Some(scalar)) {
        Ok(_) => {
            log::info!("[TLS] this part has a new certificate authority; install its anchor once")
        }
        Err(error) => log::warn!(
            "[TLS] the part would not keep the CA ({error:?}); the anchor changes next boot"
        ),
    }
    Some(ca)
}

/// Rebuilds the CA with the names the page just named.
#[cfg(feature = "tls")]
pub(super) fn set_cert_names<R: FlashRegion>(
    saved: Option<&mut Store<R>>,
    names: iot_core::drivers::credentials::CertNames,
) -> Option<iot_core::web::cert::Ca> {
    let store = saved?;
    match store.set_names(names) {
        Ok(true) => log::info!("[TLS] the leaf will carry the names this page named"),
        Ok(false) => {}
        Err(error) => log::warn!("[TLS] the part would not keep the certificate names ({error:?})"),
    }
    iot_core::web::cert::Ca::from_scalar(store.ca()?, names)
}

/// Replaces the CA: the old anchor stops matching, and every browser installs the new one.
#[cfg(feature = "tls")]
pub(super) fn regenerate_ca<R: FlashRegion>(
    saved: Option<&mut Store<R>>,
) -> Option<iot_core::web::cert::Ca> {
    let store = saved?;
    let (ca, scalar) = iot_core::web::cert::Ca::generate(super::tls::entropy, *store.names())?;
    match store.set_ca(Some(scalar)) {
        Ok(_) => log::info!("[TLS] the page replaced the certificate authority"),
        Err(error) => log::warn!("[TLS] the part would not keep the new CA ({error:?})"),
    }
    Some(ca)
}
