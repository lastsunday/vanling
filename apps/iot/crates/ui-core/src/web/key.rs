//! A device key as the phone types it: eight base32 characters.

use core::fmt;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Long enough to carry five random bytes, short enough to type off a panel.
const TEXT_BYTES: usize = 8;

/// The setup page may keep one in the credential record; without one the key is rebuilt from
/// five RNG bytes on every boot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceKey {
    text: [u8; TEXT_BYTES],
}

impl DeviceKey {
    pub fn from_bytes(bytes: [u8; 5]) -> Self {
        let mut text = [0u8; TEXT_BYTES];
        let mut buffer = 0u32;
        let mut bits = 0u32;
        let mut at = 0;
        for byte in bytes {
            buffer = (buffer << 8) | u32::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                text[at] = ALPHABET[((buffer >> bits) & 0x1f) as usize];
                at += 1;
            }
        }
        if bits > 0 {
            text[at] = ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize];
        }
        Self { text }
    }

    /// Eight characters from the alphabet; typed case is folded, anything else is refused.
    pub fn from_text(text: &str) -> Option<Self> {
        let text = text.as_bytes();
        if text.len() != TEXT_BYTES {
            return None;
        }
        let mut folded = [0u8; TEXT_BYTES];
        for (slot, byte) in folded.iter_mut().zip(text) {
            let byte = byte.to_ascii_uppercase();
            if !ALPHABET.contains(&byte) {
                return None;
            }
            *slot = byte;
        }
        Some(Self { text: folded })
    }

    /// A key read back from the record; zeros are "not set" rather than a key.
    pub fn from_stored(bytes: [u8; TEXT_BYTES]) -> Option<Self> {
        core::str::from_utf8(&bytes).ok().and_then(Self::from_text)
    }

    pub fn to_stored(self) -> [u8; TEXT_BYTES] {
        self.text
    }

    /// A fixed key, for the host simulator and tests.
    pub const fn literal(text: &[u8; 8]) -> Self {
        Self { text: *text }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.text).expect("the alphabet is ASCII")
    }

    /// Constant time over the eight characters: a caller learns only whether the whole key
    /// matched, not how far it got.
    pub fn matches(&self, candidate: &str) -> bool {
        let bytes = candidate.as_bytes();
        if bytes.len() != self.text.len() {
            return false;
        }
        let mut diff = 0u8;
        for (expected, heard) in self.text.iter().zip(bytes) {
            diff |= expected ^ heard;
        }
        diff == 0
    }
}

impl fmt::Display for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_bytes_are_eight_characters() {
        assert_eq!(DeviceKey::from_bytes([0; 5]).as_str(), "AAAAAAAA");
        assert_eq!(DeviceKey::from_bytes([0xff; 5]).as_str(), "77777777");
        assert_eq!(
            DeviceKey::from_bytes([0x00, 0x00, 0x00, 0x00, 0x01]).as_str(),
            "AAAAAAAB"
        );
    }

    #[test]
    fn a_candidate_matches_only_whole() {
        let key = DeviceKey::from_bytes([1, 2, 3, 4, 5]);
        assert!(key.matches(key.as_str()));
        assert!(!key.matches("AAAAAAAA"));
        assert!(!key.matches(""));
        assert!(!key.matches("AAAAAAA"));
    }

    #[test]
    fn typed_text_folds_case_and_refuses_anything_off_the_alphabet() {
        let key = DeviceKey::from_text("abcd2345").expect("lowercase folds");
        assert_eq!(key.as_str(), "ABCD2345");
        assert_eq!(DeviceKey::from_text(" ABCD2345"), None);
        assert_eq!(DeviceKey::from_text("ABCD234"), None);
        assert_eq!(DeviceKey::from_text("ABCD23456"), None);
        assert_eq!(DeviceKey::from_text("ABCD2340"), None, "0 is not in base32");
        assert_eq!(DeviceKey::from_text("ABCD23-5"), None);
    }

    #[test]
    fn a_stored_key_round_trips_and_zeros_are_not_a_key() {
        let key = DeviceKey::literal(b"WXYZ2345");
        assert_eq!(DeviceKey::from_stored(key.to_stored()), Some(key));
        assert_eq!(DeviceKey::from_stored([0; TEXT_BYTES]), None);
        assert_eq!(
            DeviceKey::from_stored([0xFF; TEXT_BYTES]),
            None,
            "erased flash is not a key either"
        );
    }
}
