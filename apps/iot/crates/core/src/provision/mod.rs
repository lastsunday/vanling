//! Setup mode's shared pieces: the access point's address, its DNS answers, the scan list, and
//! the board address as text.

pub mod dns;
pub mod scan;

use crate::drivers::network::{SSID_BYTES, Ssid};

pub use crate::web::{Method, ParseError, Request, Response, Status};
pub use dns::answer;
pub use scan::{PIECE_BYTES, Piece, ScanJson, scan_json_len, scan_json_row};

pub use crate::drivers::network::SETUP_PASS_LEN;

pub const MAC_TEXT_BYTES: usize = 17;

/// The address as uppercase hex octets separated by colons.
pub fn mac_text(mac: [u8; 6], out: &mut [u8; MAC_TEXT_BYTES]) -> &[u8] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut at = 0;
    for (index, octet) in mac.into_iter().enumerate() {
        if index > 0 {
            out[at] = b':';
            at += 1;
        }
        out[at] = HEX[usize::from(octet >> 4)];
        out[at + 1] = HEX[usize::from(octet & 0x0f)];
        at += 2;
    }
    &out[..at]
}

/// The name the setup access point offers, from the board's own address: `prefix` and the
/// last two octets in lowercase hex.
pub fn setup_ap_ssid(prefix: &[u8], mac: [u8; 6]) -> Ssid {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    assert!(
        prefix.len() <= SSID_BYTES - 4,
        "a prefix that long leaves no room for the board's own suffix"
    );
    let mut name = [0u8; SSID_BYTES];
    name[..prefix.len()].copy_from_slice(prefix);
    let mut at = prefix.len();
    for octet in [mac[4], mac[5]] {
        name[at] = HEX[usize::from(octet >> 4)];
        name[at + 1] = HEX[usize::from(octet & 0x0f)];
        at += 2;
    }
    Ssid::from_octets(&name[..at])
}

/// The address the setup access point takes, and the one every name resolves to.
pub const ADDRESS: [u8; 4] = [192, 168, 4, 1];

/// The page's address, spelled as a client has to type or be redirected to it.
pub const BASE_URL: &str = "http://192.168.4.1/";

/// What the lease may name as its captive-portal API (RFC 8910): nothing. The option wants an
/// https URI with a certificate this board cannot present; an http one sends iOS to a dead
/// endpoint, and Android never asks for the option at all.
pub const CAPTIVE_API: Option<&str> = None;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_access_point_is_named_for_the_board() {
        assert_eq!(
            setup_ap_ssid(b"probe-", [0xaa, 0x00, 0x00, 0x00, 0x1f, 0xc2]).as_display_text(),
            Some("probe-1fc2")
        );
    }

    #[test]
    fn two_boards_of_one_build_are_two_names() {
        assert_ne!(
            setup_ap_ssid(b"probe-", [0xaa, 0x00, 0x00, 0x00, 0x00, 0x01]).as_bytes(),
            setup_ap_ssid(b"probe-", [0xaa, 0x00, 0x00, 0x00, 0x00, 0x02]).as_bytes()
        );
    }

    #[test]
    fn leading_zeroes_are_kept() {
        assert_eq!(
            setup_ap_ssid(b"probe-", [0xaa, 0x00, 0x00, 0x00, 0x00, 0x07]).as_display_text(),
            Some("probe-0007")
        );
    }

    #[test]
    fn an_address_is_written_the_way_a_label_holds_it() {
        let mut text = [0u8; MAC_TEXT_BYTES];
        let written = mac_text([0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef], &mut text);
        assert_eq!(written, b"02:1F:88:AB:CD:EF");
        assert_eq!(written.len(), MAC_TEXT_BYTES);
    }

    #[test]
    fn the_setup_lease_names_no_captive_api() {
        assert_eq!(CAPTIVE_API, None);
    }
}
