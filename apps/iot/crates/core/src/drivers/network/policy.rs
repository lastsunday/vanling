use super::link::{Ipv4, NetworkMode, SetupHost};

/// SSID capacity, as 802.11 defines it: 32 octets, not 32 characters.
pub const SSID_BYTES: usize = 32;

/// WPA passphrase capacity: 63 characters plus the terminator the driver keeps.
pub const PASSWORD_BYTES: usize = 64;

/// How many access points a scan keeps.
pub const MAX_LISTED_APS: usize = 8;

/// How long the loop that scans an unconfigured device rests between rounds.
pub const SCAN_PAUSE_MS: u64 = 5_000;

/// How long it rests after a round that found nothing, while an empty round still reads as
/// a hiccup rather than as the truth.
pub const SCAN_EMPTY_PAUSE_MS: u64 = 1_000;

/// How many empty rounds in a row are still read as that hiccup.
pub const SCAN_EMPTY_RETRIES: u8 = 3;

/// How long to rest once the room has been read a few times and nobody has acted on it.
pub const SCAN_IDLE_PAUSE_MS: u64 = 15_000;
pub const SCAN_IDLE_MAX_PAUSE_MS: u64 = 30_000;

/// How many idle rounds each step of that backoff lasts.
pub const SCAN_IDLE_ROUNDS: u8 = 3;

/// How long to rest after a scan round, given empty rounds and idle rounds in a row. The access
/// point's own front never rests: the phone's page is being read while it scans.
pub fn scan_pause_after(mode: NetworkMode, empty_rounds: u8, idle_rounds: u8) -> Option<u64> {
    if matches!(
        mode,
        NetworkMode::Setup {
            host: SetupHost::AccessPoint,
            ..
        }
    ) {
        return None;
    }
    if matches!(empty_rounds, 1..=SCAN_EMPTY_RETRIES) {
        return Some(SCAN_EMPTY_PAUSE_MS);
    }
    Some(match idle_rounds / SCAN_IDLE_ROUNDS {
        0 => SCAN_PAUSE_MS,
        1 => SCAN_IDLE_PAUSE_MS,
        _ => SCAN_IDLE_MAX_PAUSE_MS,
    })
}

/// Whether entering `mode` scans before it waits. The access point does not: that scan takes the
/// radio off the air while the phone is still joining, so setup scans once before it comes up.
pub const fn scans_on_entry(mode: NetworkMode) -> bool {
    !matches!(
        mode,
        NetworkMode::Setup {
            host: SetupHost::AccessPoint,
            ..
        }
    )
}

/// Whether the setup access point starts under a passphrase. A board with a page can show the
/// generated passphrase, so every entry into setup is secured; a board with no page has no way to
/// show it and stays open, which is the only way a radio-only build can be provisioned.
pub const fn setup_ap_starts_secured(has_pages: bool) -> bool {
    has_pages
}

/// How many association windows in a row may pass without an address before the link is
/// given up and joined again.
pub const ADDRESS_LOST_WINDOWS: u8 = 3;

/// Counts consecutive windows without an address; an address resets the run. The judgement lives
/// here rather than in the link loop because the loop only runs on hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressWatch {
    missing: u8,
    limit: u8,
}

impl AddressWatch {
    pub const fn new(limit: u8) -> Self {
        Self { missing: 0, limit }
    }

    /// Feed one window's address; `true` once the run has reached the limit.
    pub fn observe(&mut self, address: Option<Ipv4>) -> bool {
        match address {
            Some(_) => {
                self.missing = 0;
                false
            }
            None => {
                self.missing = self.missing.saturating_add(1);
                self.missing >= self.limit
            }
        }
    }

    /// How many windows in a row have gone without an address.
    pub const fn missing(&self) -> u8 {
        self.missing
    }
}
