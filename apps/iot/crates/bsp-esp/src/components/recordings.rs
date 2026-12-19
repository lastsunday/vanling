//! Saved microphone recordings, as this board's flash holds them.

use iot_core::drivers::recording::{Opened, Store};

use super::flash::{FlashLayout, PartitionRegion};

/// The store over this board's recording partition.
pub type RecordingStore = Store<PartitionRegion>;

/// Open the store in the partition this board's table names.
pub fn load(layout: &FlashLayout) -> Option<RecordingStore> {
    let Some(partition) = layout.recordings() else {
        log::warn!("[REC] this board's table has no `recordings` partition");
        return None;
    };

    let (store, opened) = Store::open(layout.region(partition));
    match opened {
        Opened::Loaded => {
            let count = store.recordings().len();
            log::info!(
                "[REC] {count} saved recording{} on this device",
                if count == 1 { "" } else { "s" }
            );
        }
        Opened::Blank => {
            log::info!("[REC] {} recording slots ready", store.slots());
        }
        Opened::Unreadable(error) => {
            log::warn!("[REC] the saved recordings would not read ({error:?})");
        }
    }
    Some(store)
}
