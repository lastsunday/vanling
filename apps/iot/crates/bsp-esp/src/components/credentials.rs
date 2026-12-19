//! The saved networks, as this board's flash holds them.

use iot_core::drivers::credentials::{Opened, Store};

use super::flash::{FlashLayout, PartitionRegion};

/// The store over this board's credential partition.
pub type CredentialStore = Store<PartitionRegion>;

/// Open the store in the partition this board's table names.
pub fn load(layout: &FlashLayout) -> Option<CredentialStore> {
    let Some(partition) = layout.creds() else {
        log::warn!(
            "[CREDS] this board's table has no `creds` partition, so no network will be kept"
        );
        return None;
    };

    let (store, opened) = Store::open(layout.region(partition));
    match opened {
        Opened::Loaded => {
            let count = store.networks().len();
            log::info!(
                "[CREDS] {count} saved network{} on this device",
                if count == 1 { "" } else { "s" }
            );
        }
        Opened::Blank => log::info!("[CREDS] no network saved on this device yet"),
        Opened::Unreadable(error) => log::warn!(
            "[CREDS] the saved networks would not read ({error:?}), so nothing will be kept"
        ),
    }
    Some(store)
}
