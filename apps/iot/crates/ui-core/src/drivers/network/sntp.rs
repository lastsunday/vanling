//! The SNTP client's wire format: one 48-byte request and the server's UTC time of day.

/// UDP port every SNTP server listens on.
pub const PORT: u16 = 123;

pub const PACKET_BYTES: usize = 48;

/// The public pool the product asks unless a board supplies a server.
pub const HOST: &str = "pool.ntp.org";

const NTP_EPOCH_OFFSET: u32 = 2_208_988_800;
const DAY_SECONDS: u32 = 86_400;

/// A version-4 client request with no transmit timestamp; the server answers with its own.
pub const fn request() -> [u8; PACKET_BYTES] {
    let mut packet = [0u8; PACKET_BYTES];
    packet[0] = 0x23;
    packet
}

/// Seconds since UTC midnight from a server reply, `None` when it is not a usable answer.
pub fn parse(reply: &[u8]) -> Option<u32> {
    if reply.len() < PACKET_BYTES {
        return None;
    }
    let mode = reply[0] & 0x07;
    let stratum = reply[1];
    if mode != 4 || stratum == 0 || stratum > 15 {
        return None;
    }
    let seconds = u32::from_be_bytes([reply[40], reply[41], reply[42], reply[43]]);
    if seconds == 0 {
        return None;
    }
    let fraction = u32::from_be_bytes([reply[44], reply[45], reply[46], reply[47]]);
    let seconds = if fraction >= 0x8000_0000 {
        seconds.wrapping_add(1)
    } else {
        seconds
    };
    // The 1900-to-1970 offset is a whole number of days, so the day phase is unchanged.
    let utc = seconds.wrapping_sub(NTP_EPOCH_OFFSET);
    Some(utc % DAY_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(seconds: u32, fraction: u32) -> [u8; PACKET_BYTES] {
        let mut packet = [0u8; PACKET_BYTES];
        packet[0] = 0x24;
        packet[1] = 2;
        packet[40..44].copy_from_slice(&seconds.to_be_bytes());
        packet[44..48].copy_from_slice(&fraction.to_be_bytes());
        packet
    }

    #[test]
    fn a_client_request_asks_for_a_server_answer() {
        let request = request();
        assert_eq!(request[0] & 0x07, 3);
        assert_eq!((request[0] >> 3) & 0x07, 4);
        assert_eq!(request.len(), PACKET_BYTES);
        assert!(request[1..].iter().all(|&byte| byte == 0));
    }

    #[test]
    fn the_transmit_timestamp_is_read_as_utc_time_of_day() {
        let midnight = NTP_EPOCH_OFFSET + 2 * DAY_SECONDS;
        assert_eq!(parse(&reply(midnight, 0)), Some(0));
        let noon = midnight + 12 * 3_600;
        assert_eq!(parse(&reply(noon, 0)), Some(12 * 3_600));
        assert_eq!(
            parse(&reply(noon, 0x8000_0000)),
            Some(12 * 3_600 + 1),
            "half a second rounds up to the next whole second"
        );
        assert_eq!(
            parse(&reply(midnight + DAY_SECONDS - 1, 0x8000_0000)),
            Some(0),
            "rounding past midnight wraps to the next day"
        );
    }

    #[test]
    fn a_wrong_mode_stratum_or_zero_time_is_refused() {
        let base = reply(NTP_EPOCH_OFFSET + 60, 0);
        let mut client_echo = base;
        client_echo[0] = 0x23;
        assert_eq!(parse(&client_echo), None);
        let mut unsynchronized = base;
        unsynchronized[1] = 0;
        assert_eq!(parse(&unsynchronized), None);
        let mut kiss = base;
        kiss[1] = 16;
        assert_eq!(parse(&kiss), None);
        assert_eq!(parse(&[0u8; 12]), None);
        let mut zero = base;
        zero[40..48].fill(0);
        assert_eq!(parse(&zero), None);
    }
}
