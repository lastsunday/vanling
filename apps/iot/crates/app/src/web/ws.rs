//! The WebSocket frame form a browser speaks on either lane: masked client frames only,
//! up to the largest lane frame.

use core::ops::Range;

use iot_core::drivers::media;

/// What a masked frame adds to its payload: the 64-bit length header and the mask key.
#[cfg_attr(not(feature = "esp32s3"), allow(dead_code))]
pub(crate) const FRAME_HEADROOM: usize = 14;
/// Nothing either lane accepts is larger than a whole browser JPEG.
pub(crate) const MAX_FRAME_BYTES: usize = 5 + media::REMOTE_JPEG_MAX;
/// Room for a 64-bit length header ahead of any body so one socket write carries the whole frame.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub(crate) const FRAME_HEAD: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Text,
    Binary,
    Ping,
    Pong,
    Close,
    Ignore,
}

/// A parsed frame: how many bytes it occupied, where its payload sits, and what it is.
pub(crate) type Parsed = Result<(usize, Range<usize>, Event), u16>;

/// Parses one whole client frame and unmasks it in place; `None` means the buffer holds only
/// part of it.
pub(crate) fn next_frame(rx: &mut [u8]) -> Option<Parsed> {
    if rx.len() < 2 {
        return None;
    }
    let fin = rx[0] & 0x80 != 0;
    let opcode = rx[0] & 0x0f;
    let masked = rx[1] & 0x80 != 0;
    let mut len = usize::from(rx[1] & 0x7f);
    let mut at = 2;
    match len {
        126 => {
            if rx.len() < 4 {
                return None;
            }
            len = usize::from(u16::from_be_bytes([rx[2], rx[3]]));
            at = 4;
        }
        // A browser sends the 64-bit length for anything past 65,535 B.
        127 => {
            if rx.len() < 10 {
                return None;
            }
            let mut wide = 0u64;
            for byte in &rx[2..10] {
                wide = (wide << 8) | u64::from(*byte);
            }
            match usize::try_from(wide) {
                Ok(fits) => len = fits,
                Err(_) => return Some(Err(1009)),
            }
            at = 10;
        }
        _ => {}
    }
    if !masked || !fin {
        return Some(Err(1002));
    }
    // Also keeps `at + 4 + len` from overflowing on a hostile 64-bit length.
    if len > MAX_FRAME_BYTES {
        return Some(Err(1009));
    }
    if rx.len() < at + 4 + len {
        return None;
    }
    let mask = [rx[at], rx[at + 1], rx[at + 2], rx[at + 3]];
    at += 4;
    for (index, byte) in rx[at..at + len].iter_mut().enumerate() {
        *byte ^= mask[index & 3];
    }
    let event = match opcode {
        0x1 => Event::Text,
        0x2 => Event::Binary,
        0x8 => Event::Close,
        0x9 => Event::Ping,
        0xa => Event::Pong,
        _ => Event::Ignore,
    };
    Some(Ok((at + len, at..at + len, event)))
}

/// Lays out a complete frame with the body already at `buf[FRAME_HEAD..]`, so the header sits
/// immediately before it and one socket write carries both.
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub(crate) fn frame_in_place(buf: &mut [u8], opcode: u8, body_len: usize) -> Option<&[u8]> {
    if buf.len() < FRAME_HEAD + body_len {
        return None;
    }
    let used = if body_len < 126 {
        buf[FRAME_HEAD - 2] = 0x80 | opcode;
        buf[FRAME_HEAD - 1] = body_len as u8;
        2
    } else if body_len <= usize::from(u16::MAX) {
        buf[FRAME_HEAD - 4] = 0x80 | opcode;
        buf[FRAME_HEAD - 3] = 126;
        buf[FRAME_HEAD - 2..FRAME_HEAD].copy_from_slice(&(body_len as u16).to_be_bytes());
        4
    } else {
        let wide = u64::try_from(body_len).ok()?;
        buf[FRAME_HEAD - 10] = 0x80 | opcode;
        buf[FRAME_HEAD - 9] = 127;
        buf[FRAME_HEAD - 8..FRAME_HEAD].copy_from_slice(&wide.to_be_bytes());
        10
    };
    Some(&buf[FRAME_HEAD - used..FRAME_HEAD + body_len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_masked_picture_needs_its_header_and_mask_key_on_top_of_the_payload() {
        let payload = 5 + media::REMOTE_JPEG_MAX;
        let wire_len = FRAME_HEADROOM + payload;
        let mut wire = alloc::vec![0u8; wire_len];
        wire[0] = 0x82;
        wire[1] = 0x80 | 127;
        wire[2..10].copy_from_slice(&(payload as u64).to_be_bytes());
        let (used, range, event) = next_frame(&mut wire)
            .expect("the whole picture arrived")
            .expect("a valid frame");
        assert_eq!(used, wire_len);
        assert_eq!(range, FRAME_HEADROOM..wire_len);
        assert!(matches!(event, Event::Binary));
    }

    #[test]
    fn a_frame_is_laid_out_before_its_body_in_one_buffer() {
        let mut small = [0u8; FRAME_HEAD + 5];
        small[FRAME_HEAD..].copy_from_slice(b"hello");
        let wire = frame_in_place(&mut small, 0x02, 5).expect("a small frame fits");
        assert_eq!(wire, [0x82, 5, b'h', b'e', b'l', b'l', b'o']);

        let mut wide = alloc::vec![0u8; FRAME_HEAD + 300];
        wide[FRAME_HEAD..].fill(0xab);
        let wire = frame_in_place(&mut wide, 0x01, 300).expect("a 16-bit length frame fits");
        assert_eq!(&wire[..4], [0x81, 126, 0x01, 0x2c]);
        assert_eq!(wire.len(), 304);
        assert!(wire[4..].iter().all(|byte| *byte == 0xab));

        let body_len = usize::from(u16::MAX) + 1;
        let mut huge = alloc::vec![0u8; FRAME_HEAD + body_len];
        huge[FRAME_HEAD..].fill(0xcd);
        let wire = frame_in_place(&mut huge, 0x02, body_len).expect("a 64-bit length frame fits");
        assert_eq!(&wire[..10], [0x82, 127, 0, 0, 0, 0, 0, 1, 0, 0]);
        assert_eq!(wire.len(), 10 + body_len);
        assert!(wire[10..].iter().all(|byte| *byte == 0xcd));
        assert!(frame_in_place(&mut huge, 0x02, body_len + 1).is_none());
    }

    #[test]
    fn partial_unmasked_and_oversized_frames_are_handled_before_masking() {
        assert!(
            next_frame(&mut [0x82]).is_none(),
            "one byte cannot hold the header"
        );
        let mut unmasked = [0x82, 0x01, 0xaa];
        assert_eq!(next_frame(&mut unmasked), Some(Err(1002)));
        let mut oversize = alloc::vec![0u8; 10];
        oversize[0] = 0x82;
        oversize[1] = 0x80 | 127;
        oversize[2..10].copy_from_slice(&(MAX_FRAME_BYTES as u64 + 1).to_be_bytes());
        assert_eq!(next_frame(&mut oversize), Some(Err(1009)));
        let mut partial = [0x82, 0x80 | 2, 0x00, 0x00, 0x00, 0x00, 0xaa];
        assert!(
            next_frame(&mut partial).is_none(),
            "a two-byte masked frame waits for both bytes"
        );
    }
}
