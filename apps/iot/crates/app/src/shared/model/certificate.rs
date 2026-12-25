//! The device certificate the page shows: the effective anchor's fingerprint and extra names.

use iot_core::drivers::credentials::CertNames;

/// The CA facts the browser certificate view and the System page read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CertInfo {
    pub fingerprint: [u8; 32],
    pub names: CertNames,
}

/// What the worker has made effective; the Certificate service reports into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CertificateState {
    /// `None` until a TLS build has a CA.
    pub fingerprint: Option<[u8; 32]>,
    pub names: CertNames,
}

impl Default for CertificateState {
    fn default() -> Self {
        Self {
            fingerprint: None,
            names: CertNames::EMPTY,
        }
    }
}

impl CertificateState {
    pub fn info(&self) -> Option<CertInfo> {
        self.fingerprint.map(|fingerprint| CertInfo {
            fingerprint,
            names: self.names,
        })
    }
}

/// `AA:BB:...`, the form every browser's certificate view shows.
pub fn fingerprint_text(fingerprint: &[u8; 32]) -> [u8; 95] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut text = [0u8; 95];
    for (index, byte) in fingerprint.iter().enumerate() {
        let at = index * 3;
        text[at] = HEX[usize::from(byte >> 4)];
        text[at + 1] = HEX[usize::from(byte & 0xf)];
        if index + 1 < fingerprint.len() {
            text[at + 2] = b':';
        }
    }
    text
}
