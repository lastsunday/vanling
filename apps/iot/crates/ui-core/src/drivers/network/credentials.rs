use super::access::{ApList, MAX_SAVED_NETWORKS, Ssid};
use super::link::NetworkError;
use super::policy::{PASSWORD_BYTES, SSID_BYTES};

/// Where a saved network was last found: the access point's address and channel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LinkHint {
    pub bssid: [u8; 6],
    pub channel: u8,
}

impl LinkHint {
    /// No shortcut: scan the whole band, which is what a first association does.
    pub const NONE: Self = Self {
        bssid: [0; 6],
        channel: 0,
    };

    pub const fn new(bssid: [u8; 6], channel: u8) -> Self {
        Self { bssid, channel }
    }

    /// Whether this names a channel a radio could be on.
    pub const fn is_known(self) -> bool {
        self.channel != 0
    }
}

/// The remembered networks, newest at the front.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SavedNetworks {
    entries: [(Ssid, Password, LinkHint); MAX_SAVED_NETWORKS],
    len: u8,
}

impl Default for SavedNetworks {
    fn default() -> Self {
        Self::empty()
    }
}

impl SavedNetworks {
    /// A store that holds nothing, for the callers that have no store at all: what they
    /// report to the page is the empty set of marks, which is the truth on a board with no
    /// partition.
    pub const EMPTY: Self = Self {
        entries: [(Ssid::EMPTY, Password::EMPTY, LinkHint::NONE); MAX_SAVED_NETWORKS],
        len: 0,
    };

    pub const fn empty() -> Self {
        Self::EMPTY
    }

    /// Remember a network at the front, replacing one with the same name.
    pub fn remember(&mut self, credentials: &Credentials) -> bool {
        let hint = self.hint_of(&credentials.ssid);
        let replaced = self.forget_named(&credentials.ssid);
        let last = MAX_SAVED_NETWORKS - 1;
        for index in (1..=last).rev() {
            self.entries[index] = self.entries[index - 1];
        }
        self.entries[0] = (credentials.ssid, credentials.password, hint);
        self.len = (self.len + 1).min(MAX_SAVED_NETWORKS as u8);
        replaced
    }

    pub(crate) fn place(&mut self, index: usize, ssid: Ssid, password: Password, hint: LinkHint) {
        if index < MAX_SAVED_NETWORKS {
            self.entries[index] = (ssid, password, hint);
            self.len = self.len.max(index as u8 + 1);
        }
    }

    /// The hint this device keeps for `ssid`, or [`LinkHint::NONE`] for a name it does not
    /// hold.
    pub fn hint_of(&self, ssid: &Ssid) -> LinkHint {
        (0..self.len as usize)
            .find(|index| self.entries[*index].0 == *ssid)
            .map_or(LinkHint::NONE, |index| self.entries[index].2)
    }

    /// Record a hint for a name this device holds.
    pub fn set_hint(&mut self, ssid: &Ssid, hint: LinkHint) -> bool {
        for index in 0..self.len as usize {
            if self.entries[index].0 == *ssid {
                if self.entries[index].2 == hint {
                    return false;
                }
                self.entries[index].2 = hint;
                return true;
            }
        }
        false
    }

    /// Drop every entry with this name.
    pub fn forget_named(&mut self, ssid: &Ssid) -> bool {
        let mut found = false;
        let mut kept = 0usize;
        for index in 0..MAX_SAVED_NETWORKS {
            let entry = self.entries[index];
            if index < self.len as usize && entry.0 == *ssid {
                found = true;
                continue;
            }
            if index < self.len as usize {
                self.entries[kept] = entry;
                kept += 1;
            }
        }
        self.len = kept as u8;
        found
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<Credentials> {
        let entry = *self.entries.get(index)?;
        (index < self.len as usize).then_some(Credentials {
            ssid: entry.0,
            password: entry.1,
        })
    }

    /// The hint beside entry `index`, or [`LinkHint::NONE`] past the end.
    pub fn hint(&self, index: usize) -> LinkHint {
        if index < self.len as usize {
            self.entries[index].2
        } else {
            LinkHint::NONE
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Credentials> + '_ {
        (0..self.len as usize).filter_map(|index| self.get(index))
    }

    /// Whether this device could join `ssid` again on its own.
    pub fn holds(&self, ssid: &Ssid) -> bool {
        self.iter().any(|credentials| credentials.ssid == *ssid)
    }

    /// The copy this device keeps of `ssid`, for a panel that named a network without a
    /// passphrase.
    pub fn copy_of(&self, ssid: &Ssid) -> Option<Credentials> {
        self.iter().find(|credentials| credentials.ssid == *ssid)
    }

    /// Which of a list's rows this device holds a passphrase for: a bit per row, in the
    /// list's own order.
    pub fn mask(&self, list: &ApList) -> u8 {
        let mut mask = 0u8;
        for index in 0..list.len() {
            let Some(ap) = list.get(index) else {
                continue;
            };
            if self.holds(&ap.ssid) {
                mask |= 1 << index;
            }
        }
        mask
    }
}

/// A passphrase as the radio stores it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Password {
    octets: [u8; PASSWORD_BYTES],
    len: u8,
}

impl Default for Password {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Password {
    pub const EMPTY: Self = Self {
        octets: [0; PASSWORD_BYTES],
        len: 0,
    };

    pub fn from_bytes(bytes: &[u8]) -> Self {
        let len = bytes.len().min(PASSWORD_BYTES);
        let mut buf = [0u8; PASSWORD_BYTES];
        buf[..len].copy_from_slice(&bytes[..len]);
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
}

/// One network's credentials.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Credentials {
    pub ssid: Ssid,
    pub password: Password,
}

impl Credentials {
    /// Builds from text, refusing what the radio refuses. Over-long values are rejected rather
    /// than truncated: a shortened passphrase authenticates against nothing and reads as a wrong
    /// password.
    pub fn from_text(ssid: &str, password: &str) -> Result<Self, NetworkError> {
        if ssid.is_empty() || ssid.len() > SSID_BYTES || password.len() >= PASSWORD_BYTES {
            return Err(NetworkError::InvalidArguments);
        }
        Ok(Self {
            ssid: Ssid::from_octets(ssid.as_bytes()),
            password: Password::from_bytes(password.as_bytes()),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JoinRequest {
    Typed(Credentials),
    Held(Ssid),
}

/// Whether a join request names the association already held: a retry, or the other host asking
/// for the same row, must not make the radio drop a working link to build the same one again.
pub fn same_network(asked: &Credentials, held: &Credentials) -> bool {
    asked == held
}
