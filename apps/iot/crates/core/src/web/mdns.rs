//! The console's whole mDNS surface: one A record for `vanling.local`. The certificate's name
//! has to resolve for the browser to treat the page as the origin it was issued to.

/// The multicast group and port RFC 6762 reserves for mDNS.
pub const PORT: u16 = 5353;
pub const GROUP: [u8; 4] = [224, 0, 0, 251];

/// The labels the responder claims; a query for anything else is ignored.
pub const HOST: [&[u8]; 2] = [b"vanling", b"local"];

const TYPE_A: u16 = 1;
const TYPE_NSEC: u16 = 47;
const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
const CACHE_FLUSH: u16 = 0x8000;
/// The value RFC 6762 §10 recommends for host address records.
const TTL_SECONDS: u32 = 120;
/// A response is far smaller than this; the bound is what lets the writes go unchecked.
pub const ANSWER_BYTES: usize = 64;

/// Builds the multicast answer to an A (or ANY) question for [`HOST`], or `None` for any other
/// packet. The response carries no question section, so the answer names itself; the NSEC record
/// beside it says the name has no AAAA record without costing a second query timeout.
pub fn answer(query: &[u8], address: [u8; 4], out: &mut [u8]) -> Option<usize> {
    if query.len() < 12 || out.len() < ANSWER_BYTES {
        return None;
    }
    let flags = u16::from_be_bytes([query[2], query[3]]);
    // A response, or an opcode other than a query, is not something to answer.
    if flags & 0x8000 != 0 || flags & 0x7800 != 0 {
        return None;
    }
    if u16::from_be_bytes([query[4], query[5]]) == 0 {
        return None;
    }

    let mut at = 12;
    let mut label = 0;
    loop {
        let length = usize::from(*query.get(at)?);
        at += 1;
        if length == 0 {
            break;
        }
        if length > 63 || label >= HOST.len() {
            return None;
        }
        let end = at.checked_add(length)?;
        if !query.get(at..end)?.eq_ignore_ascii_case(HOST[label]) {
            return None;
        }
        at = end;
        label += 1;
    }
    if label != HOST.len() || at + 4 > query.len() {
        return None;
    }
    let qtype = u16::from_be_bytes([query[at], query[at + 1]]);
    // The top bit of the class is the QU (unicast-response) hint, not a class.
    let qclass = u16::from_be_bytes([query[at + 2], query[at + 3]]) & 0x7fff;
    if qtype != TYPE_A && qtype != TYPE_ANY || qclass != CLASS_IN {
        return None;
    }

    out[..12].fill(0);
    out[4..6].copy_from_slice(&0u16.to_be_bytes());
    out[6..8].copy_from_slice(&1u16.to_be_bytes());
    out[10..12].copy_from_slice(&1u16.to_be_bytes());
    // A multicast answer has no question section and claims authority for its one record.
    out[2..4].copy_from_slice(&0x8400u16.to_be_bytes());

    let mut at = 12;
    for part in HOST {
        out[at] = part.len() as u8;
        at += 1;
        out[at..at + part.len()].copy_from_slice(part);
        at += part.len();
    }
    out[at] = 0;
    at += 1;
    at = push_record(out, at, TYPE_A, 4, &address)?;
    at = push_record(out, at, TYPE_NSEC, 5, &[0xc0, 0x0c, 0x00, 0x01, 0x40])?;
    Some(at)
}

/// One record whose owner is `HOST`, written after the answer name has established the offset
/// the NSEC's compressed pointer targets.
fn push_record(out: &mut [u8], at: usize, kind: u16, len: u16, data: &[u8]) -> Option<usize> {
    out[at..at + 2].copy_from_slice(&[0xc0, 0x0c]);
    out[at + 2..at + 4].copy_from_slice(&kind.to_be_bytes());
    out[at + 4..at + 6].copy_from_slice(&(CLASS_IN | CACHE_FLUSH).to_be_bytes());
    out[at + 6..at + 10].copy_from_slice(&TTL_SECONDS.to_be_bytes());
    out[at + 10..at + 12].copy_from_slice(&len.to_be_bytes());
    let end = at + 12 + data.len();
    out.get_mut(at + 12..end)?.copy_from_slice(data);
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn query(labels: &[&[u8]], qtype: u16) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        for label in labels {
            out.push(label.len() as u8);
            out.extend_from_slice(label);
        }
        out.push(0);
        out.extend_from_slice(&qtype.to_be_bytes());
        out.extend_from_slice(&CLASS_IN.to_be_bytes());
        out
    }

    fn response_for(qtype: u16) -> Vec<u8> {
        let packet = query(&[b"vanling", b"local"], qtype);
        let mut out = [0u8; ANSWER_BYTES];
        let len = answer(&packet, [192, 168, 1, 7], &mut out).expect("the name is ours");
        out[..len].to_vec()
    }

    #[test]
    fn a_question_gets_an_a_record_and_no_question_section() {
        let answer = response_for(TYPE_A);
        assert_eq!(u16::from_be_bytes([answer[4], answer[5]]), 0);
        assert_eq!(u16::from_be_bytes([answer[6], answer[7]]), 1);
        assert_eq!(u16::from_be_bytes([answer[10], answer[11]]), 1);
        assert_eq!(&answer[12..27], b"\x07vanling\x05local\x00");
        // Both records point back at the name above; type, class + cache-flush, TTL, then the
        // four address bytes.
        assert_eq!(&answer[27..29], &[0xc0, 0x0c]);
        assert_eq!(&answer[29..31], &TYPE_A.to_be_bytes());
        assert_eq!(&answer[31..33], &(CLASS_IN | CACHE_FLUSH).to_be_bytes());
        assert_eq!(&answer[33..37], &TTL_SECONDS.to_be_bytes());
        assert_eq!(&answer[39..43], &[192, 168, 1, 7]);
        // The additional NSEC names the owner and lists A only.
        assert_eq!(&answer[43..45], &[0xc0, 0x0c]);
        assert_eq!(&answer[45..47], &TYPE_NSEC.to_be_bytes());
        assert_eq!(&answer[55..60], &[0xc0, 0x0c, 0x00, 0x01, 0x40]);
    }

    #[test]
    fn the_name_is_matched_case_insensitively_and_any_is_answered() {
        let packet = query(&[b"Vanling", b"LOCAL"], TYPE_ANY);
        let mut out = [0u8; ANSWER_BYTES];
        assert!(answer(&packet, [10, 0, 0, 2], &mut out).is_some());
    }

    #[test]
    fn other_names_types_and_responses_are_left_alone() {
        let mut out = [0u8; ANSWER_BYTES];
        let other = query(&[b"other", b"local"], TYPE_A);
        assert_eq!(answer(&other, [10, 0, 0, 2], &mut out), None);
        let short = query(&[b"vanling"], TYPE_A);
        assert_eq!(answer(&short, [10, 0, 0, 2], &mut out), None);
        let aaaa = query(&[b"vanling", b"local"], 28);
        assert_eq!(answer(&aaaa, [10, 0, 0, 2], &mut out), None);
        let mut response = query(&[b"vanling", b"local"], TYPE_A);
        response[2] = 0x84;
        assert_eq!(answer(&response, [10, 0, 0, 2], &mut out), None);
    }
}
