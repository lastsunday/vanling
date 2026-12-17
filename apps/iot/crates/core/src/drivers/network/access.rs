use alloc::vec::Vec;

use super::policy::{MAX_LISTED_APS, SSID_BYTES};

/// How many networks the device remembers, strongest-first, newest at the front — the same
/// slot count and ordering the reference firmware uses, so a device that has been to three
/// places reconnects without being told which.
pub const MAX_SAVED_NETWORKS: usize = 10;

/// Ten symbols from the station's alphabet: about 50 bits, short enough for a phone keypad and
/// long enough that a captured handshake is not an afternoon of GPU time.
pub const SETUP_PASS_LEN: usize = 10;

/// The setup access point's passphrase, fixed length rather than an [`Ssid`]: it is copied with
/// the link status every window, so a 32-byte field for a ten-byte value would cost 22 bytes of
/// the main task's frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SetupPass {
    octets: [u8; SETUP_PASS_LEN],
}

impl SetupPass {
    /// The generated value, of exactly the length the station makes.
    pub const fn from_array(octets: [u8; SETUP_PASS_LEN]) -> Self {
        Self { octets }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.octets
    }
}

/// A network name as the radio reports it: up to [`SSID_BYTES`] octets, which is not
/// necessarily text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Ssid {
    octets: [u8; SSID_BYTES],
    len: u8,
}
impl Ssid {
    pub const EMPTY: Self = Self {
        octets: [0; SSID_BYTES],
        len: 0,
    };

    /// Take an SSID from whatever the driver read.
    pub fn from_octets(octets: &[u8]) -> Self {
        let len = octets.len().min(SSID_BYTES);
        let mut buf = [0u8; SSID_BYTES];
        buf[..len].copy_from_slice(&octets[..len]);
        Self {
            octets: buf,
            len: len as u8,
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.octets[..self.len as usize]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The name as text, or `None` for bytes that are not text. UTF-8 is carried whole, not
    /// narrowed to ASCII; control characters stay out because a panel cannot show them.
    pub fn as_display_text(&self) -> Option<&str> {
        core::str::from_utf8(self.as_bytes())
            .ok()
            .filter(|text| !text.chars().any(char::is_control))
    }
}

/// One access point a scan found.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct AccessPoint {
    pub ssid: Ssid,
    pub bssid: [u8; 6],
    pub channel: u8,
    pub rssi: i8,
    /// Whether the beacon asks for a passphrase.
    pub secured: bool,
}

impl AccessPoint {
    /// The slot an impossible report leaves behind, so the list can be an array rather than
    /// a `Vec` — a `Vec` in the device state would make every snapshot copy an allocation
    /// and every page hold a borrow of the driver's.
    pub const EMPTY: Self = Self {
        ssid: Ssid::EMPTY,
        bssid: [0; 6],
        channel: 0,
        rssi: 0,
        secured: false,
    };

    /// Whether this row and `other` are the same access point.
    pub fn is_same_network(&self, other: &Self) -> bool {
        self.bssid == other.bssid
    }

    /// Signal in the four buckets the list draws as bars.
    pub fn bars(&self) -> u8 {
        bars_for(self.rssi)
    }
}

/// Signal strength in bars, 0–4.
pub fn bars_for(rssi: i8) -> u8 {
    match rssi {
        i8::MIN..=-81 => 0,
        -80..=-71 => 1,
        -70..=-61 => 2,
        -60..=-51 => 3,
        _ => 4,
    }
}

/// Rank a driver's scan output into the list the panel shows.
pub fn rank_aps(raw: &[AccessPoint], limit: usize) -> Vec<AccessPoint> {
    let mut ranked: Vec<AccessPoint> = Vec::new();
    for ap in raw {
        match ranked.iter_mut().find(|seen| seen.bssid == ap.bssid) {
            Some(seen) if ap.rssi > seen.rssi => *seen = *ap,
            Some(_) => {}
            None => ranked.push(*ap),
        }
    }
    ranked.sort_unstable_by_key(|ap| core::cmp::Reverse(ap.rssi));
    ranked.truncate(limit);
    ranked
}

/// The ranked list as the device state holds it: a fixed-capacity value, never the driver's
/// `Vec`, because the state is snapshotted into every page and frame snapshot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ApList {
    pub(super) entries: [AccessPoint; MAX_LISTED_APS],
    pub(super) len: u8,
    pub(super) saved: u8,
}

const _: () = assert!(
    MAX_LISTED_APS <= u8::BITS as usize,
    "the list is wider than the one mark per row a byte can carry"
);

impl Default for ApList {
    fn default() -> Self {
        Self::empty()
    }
}

impl ApList {
    pub const fn empty() -> Self {
        Self {
            entries: [AccessPoint::EMPTY; MAX_LISTED_APS],
            len: 0,
            saved: 0,
        }
    }

    /// Whether the row at `index` is one this device could join again on its own.
    pub fn is_saved(&self, index: usize) -> bool {
        index < self.len() && self.saved & (1 << index) != 0
    }

    /// Take the marks a store put on this list's rows.
    pub fn mark_saved(&mut self, saved: u8) {
        self.saved = saved;
    }

    /// Store a ranked list, keeping at most [`MAX_LISTED_APS`] rows.
    pub fn from_ranked(ranked: &[AccessPoint]) -> Self {
        let mut list = Self::empty();
        let len = ranked.len().min(MAX_LISTED_APS);
        list.entries[..len].copy_from_slice(&ranked[..len]);
        list.len = len as u8;
        list
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<AccessPoint> {
        (index < self.len as usize).then(|| self.entries[index])
    }

    pub fn iter(&self) -> impl Iterator<Item = AccessPoint> + '_ {
        (0..self.len as usize).map(|index| self.entries[index])
    }
}
