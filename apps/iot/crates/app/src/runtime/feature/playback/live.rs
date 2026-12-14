#![cfg_attr(not(feature = "wifi"), allow(dead_code))]

//! The browser's voice on the speaker: 8 kHz μ-law from the network lane, held up to the
//! ring's 48 kHz. It never ends on its own while a call is live; three seconds of silence
//! releases the speaker back to the page's cues.

use iot_core::drivers::media;
use iot_core::drivers::playback::SampleSource;

/// 48 kHz over 8 kHz: one decoded byte becomes six output samples.
const HOLD: u32 = 6;
/// A feed tick is 5 ms, so this is three seconds of the lane staying empty.
const SILENT_FEEDS: u32 = 600;

pub struct Live {
    last: u32,
    /// A whole 50 ms wire frame: `take` drops whatever does not fit, so this must hold the
    /// browser's largest burst.
    scratch: [u8; 512],
    at: usize,
    len: usize,
    phase: u32,
    hold: i16,
    silent_feeds: u32,
}

impl Live {
    pub fn new() -> Self {
        Self {
            last: 0,
            scratch: [0; 512],
            at: 0,
            len: 0,
            phase: 0,
            hold: 0,
            silent_feeds: 0,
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
        Some(byte)
    }
}

impl SampleSource for Live {
    fn fill(&mut self, out: &mut [i16]) -> usize {
        let mut heard = false;
        for sample in out.iter_mut() {
            if self.phase == 0 {
                match self.next_byte() {
                    Some(byte) => {
                        self.hold = decode(byte);
                        heard = true;
                    }
                    None => self.hold = 0,
                }
                self.phase = HOLD;
            }
            *sample = self.hold;
            self.phase -= 1;
        }
        self.silent_feeds = if heard {
            0
        } else {
            self.silent_feeds.saturating_add(1)
        };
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
}
