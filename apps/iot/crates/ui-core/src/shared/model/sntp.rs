//! The selectable SNTP server and the manual sync result. The server is one fixed-size ASCII
//! value so state, intents and the credential record carry it without allocation.

/// Longest server text the model holds (hostname, IPv4 literal or the full dotted name).
pub const SNTP_SERVER_BYTES: usize = 64;

const MAX_SERVER_BYTES: usize = SNTP_SERVER_BYTES - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SntpServer {
    bytes: [u8; SNTP_SERVER_BYTES],
    len: u8,
}

impl SntpServer {
    pub const DEFAULT: Self = Self::from_ascii_unchecked(b"pool.ntp.org");

    pub const PRESETS: [Self; 4] = [
        Self::DEFAULT,
        Self::from_ascii_unchecked(b"ntp.aliyun.com"),
        Self::from_ascii_unchecked(b"time.cloudflare.com"),
        Self::from_ascii_unchecked(b"time.google.com"),
    ];

    const fn from_ascii_unchecked(bytes: &[u8]) -> Self {
        let mut value = [0u8; SNTP_SERVER_BYTES];
        let mut index = 0;
        while index < bytes.len() {
            value[index] = bytes[index];
            index += 1;
        }
        Self {
            bytes: value,
            len: bytes.len() as u8,
        }
    }

    /// Parses a DNS hostname or IPv4 literal; surrounding ASCII whitespace is ignored and
    /// hostnames are folded to lower case. Only addresses the station's A-record resolver
    /// understands are accepted.
    pub fn from_text(text: &str) -> Option<Self> {
        let source = text.trim_ascii().as_bytes();
        let len = source.len();
        let bytes = normalize(source)?;
        Some(Self {
            bytes,
            len: len as u8,
        })
    }

    /// Decodes a stored or transported server value.
    pub fn from_octets(bytes: &[u8]) -> Option<Self> {
        let len = bytes.len();
        let value = normalize(bytes)?;
        Some(Self {
            bytes: value,
            len: len as u8,
        })
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    /// The preset row for this server, or `None` for a saved custom address.
    pub fn preset_index(self) -> Option<u8> {
        Self::PRESETS
            .iter()
            .position(|preset| *preset == self)
            .map(|index| index as u8)
    }

    pub fn next_preset(self) -> Self {
        match Self::PRESETS.iter().position(|preset| *preset == self) {
            Some(index) => Self::PRESETS[(index + 1) % Self::PRESETS.len()],
            None => Self::PRESETS[0],
        }
    }

    pub fn prev_preset(self) -> Self {
        match Self::PRESETS.iter().position(|preset| *preset == self) {
            Some(0) | None => Self::PRESETS[Self::PRESETS.len() - 1],
            Some(index) => Self::PRESETS[index - 1],
        }
    }
}

fn normalize(bytes: &[u8]) -> Option<[u8; SNTP_SERVER_BYTES]> {
    if bytes.is_empty() || bytes.len() > MAX_SERVER_BYTES {
        return None;
    }
    let dotted_digits = bytes.contains(&b'.')
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.');
    if dotted_digits {
        if !valid_ipv4(bytes) {
            return None;
        }
    } else if !valid_hostname(bytes) {
        return None;
    }
    let mut value = [0u8; SNTP_SERVER_BYTES];
    for (slot, byte) in value.iter_mut().zip(bytes) {
        *slot = byte.to_ascii_lowercase();
    }
    Some(value)
}

fn valid_ipv4(bytes: &[u8]) -> bool {
    let mut parts = 0;
    let mut value = 0u16;
    let mut digits = 0;
    for &byte in bytes {
        if byte == b'.' {
            if digits == 0 || digits > 3 || value > 255 {
                return false;
            }
            parts += 1;
            value = 0;
            digits = 0;
            continue;
        }
        if !byte.is_ascii_digit() || digits == 3 {
            return false;
        }
        if digits > 0 && value == 0 {
            return false;
        }
        value = value * 10 + u16::from(byte - b'0');
        digits += 1;
    }
    parts == 3 && digits > 0 && value <= 255
}

fn valid_hostname(bytes: &[u8]) -> bool {
    let mut label_len = 0usize;
    let mut last_dash = false;
    for &byte in bytes {
        if byte == b'.' {
            if label_len == 0 || last_dash {
                return false;
            }
            label_len = 0;
            last_dash = false;
            continue;
        }
        let allowed = byte.is_ascii_alphanumeric() || byte == b'-';
        if !allowed || (label_len == 0 && byte == b'-') {
            return false;
        }
        last_dash = byte == b'-';
        label_len += 1;
        if label_len > 63 {
            return false;
        }
    }
    label_len > 0 && !last_dash
}

impl Default for SntpServer {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Outcome of the last manual SNTP sync request; background fallback never touches it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SntpSync {
    #[default]
    Idle,
    Syncing,
    Succeeded,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_round_trip_and_cycle() {
        assert_eq!(SntpServer::default(), SntpServer::PRESETS[0]);
        assert_eq!(SntpServer::default().as_str(), "pool.ntp.org");
        let mut server = SntpServer::default();
        for preset in &SntpServer::PRESETS[1..] {
            server = server.next_preset();
            assert_eq!(server, *preset);
        }
        assert_eq!(server.next_preset(), SntpServer::default());
        assert_eq!(SntpServer::default().prev_preset(), SntpServer::PRESETS[3]);
        for (index, preset) in SntpServer::PRESETS.iter().enumerate() {
            assert_eq!(preset.preset_index(), Some(index as u8));
        }
        assert_eq!(
            SntpServer::from_text("time.example.test")
                .expect("valid custom")
                .preset_index(),
            None
        );
    }

    #[test]
    fn hostnames_and_ipv4_literals_are_accepted_and_normalized() {
        assert_eq!(
            SntpServer::from_text("  Time.Cloudflare.COM  "),
            Some(SntpServer::PRESETS[2])
        );
        assert!(
            SntpServer::from_text("192.0.2.10")
                .is_some_and(|server| server.as_bytes() == b"192.0.2.10")
        );
        assert!(
            SntpServer::from_text("time-1.example.test")
                .is_some_and(|server| server.as_bytes() == b"time-1.example.test")
        );
        assert!(SntpServer::from_octets(b"pool.ntp.org").is_some());
    }

    #[test]
    fn malformed_servers_are_rejected() {
        for bad in [
            "",
            " ",
            "-bad.test",
            "bad-.test",
            "bad..test",
            ".bad.test",
            "bad.test.",
            "bad host",
            "bad_host",
            "1.2.3",
            "1.2.3.4.5",
            "256.1.1.1",
            "01.2.3.4",
            "1.2.3.999",
            "averylonglabelthatexceeds_the_sixty_three_byte_dns_limit_xxxxxxxxxxxx.test",
        ] {
            assert!(
                SntpServer::from_text(bad).is_none(),
                "should reject {bad:?}"
            );
        }
        let too_long = "a".repeat(MAX_SERVER_BYTES + 1);
        assert!(SntpServer::from_text(&too_long).is_none());
    }
}
