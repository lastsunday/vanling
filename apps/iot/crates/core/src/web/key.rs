//! A device key as the phone types it: five random bytes, eight base32 characters.

use core::fmt;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// The key is RAM only and rebuilt on every boot, so a leaked key dies with the power.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceKey {
    text: [u8; 8],
}

impl DeviceKey {
    pub fn from_bytes(bytes: [u8; 5]) -> Self {
        let mut text = [0u8; 8];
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
}
