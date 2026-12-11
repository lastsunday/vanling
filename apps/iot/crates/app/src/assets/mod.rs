//! The product's own bytes: the setup access point's name and the SPA the device serves.

#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub const AP_PREFIX: &[u8] = b"vanling-";

/// Safe mode's own name: it must not be mistaken for the setup access point, because the page
/// it serves is read-only and the access point is open.
#[cfg(any(test, feature = "wifi", feature = "host"))]
#[cfg_attr(not(test), allow(dead_code))]
pub const SAFE_AP_PREFIX: &[u8] = b"vanling-safe-";

/// The SPA the device serves, generated from `apps/iot-ui/dist`. `None` when that directory
/// was absent at build time, which keeps a bare `cargo check` working.
#[cfg(any(test, feature = "wifi", feature = "host"))]
pub use self::web::WEB;

#[cfg(any(test, feature = "wifi", feature = "host"))]
mod web {
    include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::provision::setup_ap_ssid;

    #[test]
    fn the_access_point_is_named_for_the_product() {
        assert_eq!(
            setup_ap_ssid(AP_PREFIX, [0xaa, 0x00, 0x00, 0x00, 0x1f, 0xc2]).as_display_text(),
            Some("vanling-1fc2")
        );
    }

    #[test]
    fn safe_mode_does_not_answer_to_the_setup_name() {
        assert_eq!(
            setup_ap_ssid(SAFE_AP_PREFIX, [0xaa, 0x00, 0x00, 0x00, 0x1f, 0xc2]).as_display_text(),
            Some("vanling-safe-1fc2")
        );
    }
}
