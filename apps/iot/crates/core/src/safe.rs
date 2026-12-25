//! Safe mode's read-only diagnostic surface. Deliberately not the SPA's setup page: a phone can read
//! what failed, and nothing on the page can change the device or write credentials. Power-cycling is
//! the way out: the crash count lives in an RTC register that a reset or a reflash does not clear.

use core::fmt::{self, Write};

use crate::drivers::network::{Ipv4, LinkPhase};
use crate::provision::{Method, Request};

/// A bound with room to grow, not a measured tight fit.
pub const STATUS_BYTES: usize = 640;

/// Read from the caller's state: this module owns no clock, heap, or radio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    pub mac: [u8; 6],
    pub crashed_boots: u16,
    pub saved_networks: usize,
    pub heap_free: usize,
    pub uptime_ms: u32,
    pub phase: LinkPhase,
    pub address: Option<Ipv4>,
    /// Says where to reach the page, not whether the page works.
    pub station: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Status,
    NoContent,
    BadRequest,
}

/// Everything else is refused rather than redirected, because there is nowhere to go.
pub fn route(request: &Request<'_>) -> Action {
    match (request.method, request.path) {
        (Method::Get, "/" | "/status" | "/health") => Action::Status,
        (Method::Get, "/favicon.ico") => Action::NoContent,
        _ => Action::BadRequest,
    }
}

/// `None` means the caller's buffer was too small for the body.
pub fn write_status(out: &mut [u8], facts: &Facts) -> Option<usize> {
    let mut writer = Buffer { out, len: 0 };
    writeln!(
        &mut writer,
        "vanling safe mode\nmac: {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}\n\
         crashed boots: {}\nuptime: {} s\nheap free: {} B\nsaved networks: {}\nlink: {:?}",
        facts.mac[0],
        facts.mac[1],
        facts.mac[2],
        facts.mac[3],
        facts.mac[4],
        facts.mac[5],
        facts.crashed_boots,
        facts.uptime_ms / 1_000,
        facts.heap_free,
        facts.saved_networks,
        facts.phase,
    )
    .ok()?;
    match facts.address {
        Some(address) => {
            let [a, b, c, d] = address.octets();
            writeln!(&mut writer, "address: {a}.{b}.{c}.{d}").ok()?;
        }
        None => writeln!(&mut writer, "address: none").ok()?,
    }
    writeln!(
        &mut writer,
        "mode: {}\nread-only: power-cycle to leave safe mode (a reset does not clear the count)",
        if facts.station {
            "station"
        } else {
            "access point"
        }
    )
    .ok()?;
    Some(writer.len)
}

struct Buffer<'a> {
    out: &'a mut [u8],
    len: usize,
}

impl Write for Buffer<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
        if end > self.out.len() {
            return Err(fmt::Error);
        }
        self.out[self.len..end].copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::network::NetworkError;
    use alloc::string::String;

    fn facts() -> Facts {
        Facts {
            mac: [0xaa, 0x00, 0x11, 0x22, 0x33, 0x44],
            crashed_boots: 5,
            saved_networks: 2,
            heap_free: 12_345,
            uptime_ms: 61_500,
            phase: LinkPhase::Connected,
            address: Some(Ipv4::from_octets([192, 168, 1, 23])),
            station: true,
        }
    }

    fn page(facts: &Facts) -> String {
        let mut out = [0u8; STATUS_BYTES];
        let len = write_status(&mut out, facts).expect("the documented bound fits");
        String::from_utf8(out[..len].to_vec()).expect("the body is text")
    }

    #[test]
    fn the_page_carries_every_fact_the_boot_left() {
        let text = page(&facts());
        for expected in [
            "vanling safe mode",
            "aa:00:11:22:33:44",
            "crashed boots: 5",
            "uptime: 61 s",
            "heap free: 12345 B",
            "saved networks: 2",
            "link: Connected",
            "address: 192.168.1.23",
            "mode: station",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in {text:?}");
        }
    }

    #[test]
    fn an_unconnected_access_point_says_so() {
        let facts = Facts {
            phase: LinkPhase::Failed(NetworkError::NotFound),
            address: None,
            station: false,
            ..facts()
        };
        let text = page(&facts);
        assert!(text.contains("address: none"), "{text:?}");
        assert!(text.contains("mode: access point"), "{text:?}");
        assert!(text.contains("link: Failed(NotFound)"), "{text:?}");
    }

    #[test]
    fn a_small_buffer_is_refused_instead_of_cut() {
        let mut out = [0u8; 4];
        assert_eq!(write_status(&mut out, &facts()), None);
    }

    #[test]
    fn only_the_read_only_surface_is_served() {
        for path in ["/", "/status", "/health"] {
            let request = Request {
                method: Method::Get,
                path,
                query: "",
                body: &[],
                close: true,
                head: "",
            };
            assert_eq!(route(&request), Action::Status, "{path}");
        }
        let icon = Request {
            method: Method::Get,
            path: "/favicon.ico",
            query: "",
            body: &[],
            close: true,
            head: "",
        };
        assert_eq!(route(&icon), Action::NoContent);
        let write = Request {
            method: Method::Post,
            path: "/",
            query: "",
            body: &[],
            close: true,
            head: "",
        };
        assert_eq!(route(&write), Action::BadRequest);
        let unknown = Request {
            method: Method::Get,
            path: "/submit",
            query: "",
            body: &[],
            close: true,
            head: "",
        };
        assert_eq!(route(&unknown), Action::BadRequest);
    }
}
