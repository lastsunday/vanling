//! The SNTP client's wire format: one 48-byte request and the server's UTC calendar time.

use crate::shared::model::CivilTime;

/// UDP port every SNTP server listens on.
pub const PORT: u16 = 123;

pub const PACKET_BYTES: usize = 48;

/// The public pool the product asks unless a board supplies a server.
pub const HOST: &str = "pool.ntp.org";

const NTP_EPOCH_OFFSET: i64 = 2_208_988_800;

/// A version-4 client request with no transmit timestamp; the server answers with its own.
pub const fn request() -> [u8; PACKET_BYTES] {
    let mut packet = [0u8; PACKET_BYTES];
    packet[0] = 0x23;
    packet
}

/// The UTC calendar time from a server reply, `None` when it is not a usable answer.
pub fn parse(reply: &[u8]) -> Option<CivilTime> {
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
    let round = i64::from(fraction >= 0x8000_0000);
    let unix = i64::from(seconds) - NTP_EPOCH_OFFSET + round;
    CivilTime::from_epoch_seconds(unix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::model::CivilTime;

    fn reply(seconds: u32, fraction: u32) -> [u8; PACKET_BYTES] {
        let mut packet = [0u8; PACKET_BYTES];
        packet[0] = 0x24;
        packet[1] = 2;
        packet[40..44].copy_from_slice(&seconds.to_be_bytes());
        packet[44..48].copy_from_slice(&fraction.to_be_bytes());
        packet
    }

    fn ntp_seconds(time: CivilTime) -> u32 {
        (time.to_epoch_seconds().expect("valid time") + NTP_EPOCH_OFFSET) as u32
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
    fn the_transmit_timestamp_is_read_as_full_utc_calendar_time() {
        let start = CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 23,
            minute: 59,
            second: 59,
        };
        assert_eq!(parse(&reply(ntp_seconds(start), 0)), Some(start));
        assert_eq!(
            parse(&reply(ntp_seconds(start), 0x8000_0000)),
            Some(CivilTime {
                year: 2027,
                month: 1,
                date: 1,
                hour: 0,
                minute: 0,
                second: 0,
            }),
            "half a second rounds into the next year"
        );
    }

    #[test]
    fn a_wrong_mode_stratum_or_zero_time_is_refused() {
        let base = reply(
            ntp_seconds(CivilTime {
                year: 2026,
                month: 1,
                date: 1,
                hour: 0,
                minute: 1,
                second: 0,
            }),
            0,
        );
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
        let mut out_of_range = base;
        out_of_range[40..44].copy_from_slice(&0x8000_0001u32.to_be_bytes());
        assert_eq!(
            parse(&out_of_range),
            None,
            "a date outside the supported calendar is refused"
        );
    }
}
