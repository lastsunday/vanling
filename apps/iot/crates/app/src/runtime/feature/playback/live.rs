#![cfg_attr(not(feature = "wifi"), allow(dead_code))]

//! The browser's voice on the speaker: 16 kHz μ-law from the network lane, interpolated up to
//! the ring's 48 kHz. It never ends on its own while a call is live; three seconds of silence
//! releases the speaker back to the page's cues.

use alloc::vec;
use alloc::vec::Vec;

use iot_core::drivers::media;
use iot_core::drivers::playback::SampleSource;

/// 48 kHz over 16 kHz: three output samples per decoded byte.
const STEP: u32 = 3;
/// The speaker's headroom: a μ-law full scale is 32,124 LSB, and the small power amp clips
/// before the DAC hits unity. Peaks are held below the tone source's own ceiling.
const PEAK: i32 = 23_000;
/// A feed tick is 5 ms, so this is three seconds of the lane staying empty.
const SILENT_FEEDS: u32 = 600;

pub struct Live {
    last: u32,
    /// A whole wire frame: `take` drops whatever does not fit, so this must hold the browser's
    /// largest burst — a file's 50 ms chunk is 800 bytes. Heap-backed because the source is
    /// built inside the network future, where a 2 KiB temporary would sit on that task's stack.
    scratch: Vec<u8>,
    at: usize,
    len: usize,
    phase: u32,
    previous: i16,
    current: i16,
    silent_feeds: u32,
    /// Bytes decoded since the last report, for [`media::note_speaker_taken`].
    taken: u32,
}

impl Live {
    pub fn new() -> Self {
        Self {
            last: 0,
            scratch: vec![0; media::SPEAKER_BYTES],
            at: 0,
            len: 0,
            phase: 0,
            previous: 0,
            current: 0,
            silent_feeds: 0,
            taken: 0,
        }
    }

    fn next_byte(&mut self) -> Option<u8> {
        if self.at == self.len {
            self.at = 0;
            self.len = media::speaker().take(&mut self.scratch, &mut self.last);
            if self.len == 0 {
                return None;
            }
        }
        let byte = self.scratch[self.at];
        self.at += 1;
        self.taken += 1;
        Some(byte)
    }
}

impl SampleSource for Live {
    fn fill(&mut self, out: &mut [i16]) -> usize {
        if let Some(cut) = media::take_speaker_flush() {
            // The browser moved: play the next thing it sends, not the tail of the last.
            self.at = 0;
            self.len = 0;
            self.last = cut;
        }
        let mut heard = false;
        for sample in out.iter_mut() {
            if self.phase == 0 {
                match self.next_byte() {
                    Some(byte) => {
                        self.previous = self.current;
                        self.current = decode(byte);
                        heard = true;
                    }
                    None => {
                        // A short ring gap holds the last sample; a jump to zero is a click.
                        self.previous = self.current;
                    }
                }
            }
            let delta = i32::from(self.current) - i32::from(self.previous);
            let value = i32::from(self.previous) + delta * self.phase as i32 / STEP as i32;
            *sample = value.clamp(-PEAK, PEAK) as i16;
            self.phase = (self.phase + 1) % STEP;
        }
        self.silent_feeds = if heard {
            0
        } else {
            self.silent_feeds.saturating_add(1)
        };
        if self.taken > 0 {
            // One counter update per feed, not per byte: this runs in the speaker's feed
            // interrupt, where an atomic read-modify-write is not free.
            media::note_speaker_taken(self.taken);
            self.taken = 0;
        }
        out.len()
    }

    fn done(&self) -> bool {
        self.silent_feeds > SILENT_FEEDS
    }
}

/// G.711 μ-law, the eight-bit form the browser's worklet emits.
pub fn decode(byte: u8) -> i16 {
    let value = !byte;
    let magnitude =
        (((u32::from(value & 0x0f) << 3) + 0x84) << (u32::from(value & 0x70) >> 4)) as i32;
    if value & 0x80 != 0 {
        (0x84 - magnitude) as i16
    } else {
        (magnitude - 0x84) as i16
    }
}

pub fn encode(sample: i16) -> u8 {
    const CLIP: i32 = 32635;
    let mut value = i32::from(sample);
    let sign = if value < 0 {
        value = -value;
        0x80
    } else {
        0
    };
    let value = value.min(CLIP) + 0x84;
    // The exponent counts seven-bit segments from the bias, not bits from the top.
    let exponent = ((31 - value.leading_zeros()) as u8)
        .saturating_sub(7)
        .min(7);
    let mantissa = ((value >> (u32::from(exponent) + 3)) & 0x0f) as u8;
    !(sign | (exponent << 4) | mantissa)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    /// The lane is process-global, so the tests that fill it must not run beside each other.
    static LANE: Mutex<()> = Mutex::new(());

    fn fresh() -> (MutexGuard<'static, ()>, Live) {
        let guard = LANE.lock().expect("speaker lane");
        let mut live = Live::new();
        // Anything an earlier test left in the ring is not this reader's to hear.
        live.last = media::speaker().behind(0) as u32;
        (guard, live)
    }

    #[test]
    fn the_codec_round_trips_within_a_step() {
        for sample in [-32000i16, -1000, -1, 0, 1, 1000, 32000] {
            let decoded = decode(encode(sample));
            let step = (i32::from(sample).unsigned_abs() >> 4).max(8) as i32;
            assert!(
                (i32::from(decoded) - i32::from(sample)).abs() <= step,
                "{sample} -> {decoded}"
            );
        }
    }

    #[test]
    fn one_input_sample_becomes_three_interpolated_outputs() {
        let (_guard, mut live) = fresh();
        let low = decode(encode(3_000));
        let high = decode(encode(6_000));
        media::speaker().push(&[encode(3_000), encode(6_000)]);
        let mut out = [0i16; 6];
        assert_eq!(live.fill(&mut out), 6);
        let delta = i32::from(high) - i32::from(low);
        assert_eq!(out[0], 0, "the first segment still starts from silence");
        assert_eq!(
            out[3], low,
            "the first sample was not held at its own point"
        );
        assert_eq!(out[4], (i32::from(low) + delta / 3) as i16);
        assert_eq!(out[5], (i32::from(low) + 2 * delta / 3) as i16);
    }

    #[test]
    fn a_whole_800_byte_wire_frame_is_taken_before_the_next_feed() {
        let (_guard, mut live) = fresh();
        let dropped = media::speaker().dropped();
        let value = decode(encode(5_000));
        media::speaker().push(&[encode(5_000); 800]);
        let mut out = [0i16; 3 * 800];
        assert_eq!(live.fill(&mut out), out.len());
        assert_eq!(
            media::speaker().behind(live.last),
            0,
            "the 512-byte scratch dropped part of every wire frame"
        );
        assert_eq!(media::speaker().dropped(), dropped);
        assert!(
            out[3..].iter().all(|sample| *sample == value),
            "a steady input lost samples inside the frame"
        );
    }

    #[test]
    fn peaks_are_held_inside_the_speaker_headroom() {
        let (_guard, mut live) = fresh();
        media::speaker().push(&[0x00; 12]);
        let mut out = [0i16; 36];
        live.fill(&mut out);
        assert!(
            out.iter().all(|sample| i32::from(*sample).abs() <= PEAK),
            "μ-law full scale reached the power amp: {out:?}"
        );
    }

    #[test]
    fn a_gap_holds_the_last_sample_instead_of_dropping_to_silence() {
        let (_guard, mut live) = fresh();
        let value = decode(encode(7_000));
        media::speaker().push(&[encode(7_000)]);
        let mut out = [0i16; 9];
        assert_eq!(live.fill(&mut out), 9);
        assert_eq!(
            out[3], value,
            "the byte's own sample arrives by the third step"
        );
        assert!(
            out[4..].iter().all(|sample| *sample == value),
            "an empty lane must hold the last sample, not click to zero: {out:?}"
        );
    }

    #[test]
    fn a_flush_plays_the_new_position_instead_of_the_old_tail() {
        let (_guard, mut live) = fresh();
        let old = encode(3_000);
        let new = encode(9_000);
        media::speaker().push(&[old; 4]);
        let mut out = [0i16; 6];
        live.fill(&mut out);
        // The browser paused or seeked here: two bytes of the old position are still queued.
        media::flush_speaker();
        media::speaker().push(&[new; 4]);
        let mut out = [0i16; 12];
        live.fill(&mut out);
        let value = decode(new);
        assert!(
            out[3..].iter().all(|sample| *sample == value),
            "the bytes queued before the seek were played: {out:?}"
        );
    }
}
