//! The network, as the product needs it: a scan list, one link's credentials, and the phase
//! they are in.

mod access;
mod credentials;
mod link;
mod policy;
mod scan_history;
pub mod sntp;
mod station;

pub use access::{
    AccessPoint, ApList, MAX_SAVED_NETWORKS, SETUP_PASS_LEN, SetupPass, Ssid, bars_for, rank_aps,
};
pub use credentials::{Credentials, JoinRequest, LinkHint, Password, SavedNetworks, same_network};
pub use link::{Ipv4, LinkPhase, LinkStatus, NetworkError, NetworkMode, SetupHost};
pub use policy::{
    ADDRESS_LOST_WINDOWS, AddressWatch, MAX_LISTED_APS, PASSWORD_BYTES, SCAN_EMPTY_PAUSE_MS,
    SCAN_EMPTY_RETRIES, SCAN_IDLE_MAX_PAUSE_MS, SCAN_IDLE_PAUSE_MS, SCAN_IDLE_ROUNDS,
    SCAN_PAUSE_MS, SSID_BYTES, scan_pause_after, scans_on_entry, setup_ap_starts_secured,
};
pub use scan_history::{LIST_HYSTERESIS_DB, LIST_MISSED_ROUNDS, ScanHistory};
pub use station::{NetworkCommand, Station};

#[cfg(test)]
mod tests;
