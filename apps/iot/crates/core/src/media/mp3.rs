//! MP3 (MPEG Layer III) streaming decoder on top of `mbop3`, with ID3v2/v1 skipping and
//! strict end-of-file checks so a truncated frame fails instead of silently ending.

use alloc::boxed::Box;
use iot_ui_core::shared::model::LocalMediaError;

use super::{DecodeOut, StreamDecoder};

struct FrameHeader {
    len: usize,
    rate: u32,
    channels: u8,
}

enum HeaderParse {
    Frame(FrameHeader),
    Unsupported,
    NotSync,
}

pub struct Mp3Decoder {
    decoder: Box<mbop3::Decoder>,
    pcm: Box<[i16; mbop3::MAX_SAMPLES_PER_FRAME]>,
    format: Option<(u32, u8)>,
    frames: u32,
    id3_skip: usize,
    ended: bool,
}

impl Default for Mp3Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Mp3Decoder {
    pub fn new() -> Self {
        Self {
            decoder: mbop3::Decoder::new_boxed(),
            pcm: Box::new([0; mbop3::MAX_SAMPLES_PER_FRAME]),
            format: None,
            frames: 0,
            id3_skip: 0,
            ended: false,
        }
    }
}

impl StreamDecoder for Mp3Decoder {
    fn decode(
        &mut self,
        input: &[u8],
        input_done: bool,
        pcm: &mut [i16],
    ) -> Result<DecodeOut, LocalMediaError> {
        if self.ended {
            return Ok(DecodeOut {
                consumed: 0,
                samples: 0,
                ended: true,
            });
        }
        let mut consumed = 0usize;
        loop {
            let rest = &input[consumed..];
            if self.id3_skip > 0 {
                let take = self.id3_skip.min(rest.len());
                consumed += take;
                self.id3_skip -= take;
                if self.id3_skip > 0 {
                    if input_done {
                        return Err(LocalMediaError::Decode);
                    }
                    return Ok(DecodeOut {
                        consumed,
                        samples: 0,
                        ended: false,
                    });
                }
                continue;
            }
            if self.frames == 0 && rest.starts_with(b"ID3") {
                if rest.len() < 10 {
                    if input_done {
                        return Err(LocalMediaError::Decode);
                    }
                    return Ok(DecodeOut {
                        consumed,
                        samples: 0,
                        ended: false,
                    });
                }
                let size = rest[6..10].iter().all(|byte| byte & 0x80 == 0);
                if size {
                    let size = rest[6..10]
                        .iter()
                        .fold(0usize, |acc, &byte| (acc << 7) | usize::from(byte));
                    let footer = if rest[5] & 0x10 != 0 { 10 } else { 0 };
                    self.id3_skip = 10 + size + footer;
                    continue;
                }
            }
            if rest.is_empty() {
                if input_done {
                    if self.frames == 0 {
                        return Err(LocalMediaError::Decode);
                    }
                    self.ended = true;
                    return Ok(DecodeOut {
                        consumed,
                        samples: 0,
                        ended: true,
                    });
                }
                return Ok(DecodeOut {
                    consumed,
                    samples: 0,
                    ended: false,
                });
            }
            if rest.len() < 4 {
                if input_done {
                    if self.frames > 0 && trailing_tail(rest) {
                        self.ended = true;
                        return Ok(DecodeOut {
                            consumed: consumed + rest.len(),
                            samples: 0,
                            ended: true,
                        });
                    }
                    return Err(LocalMediaError::Decode);
                }
                return Ok(DecodeOut {
                    consumed,
                    samples: 0,
                    ended: false,
                });
            }
            let header = match parse_frame_header(rest) {
                HeaderParse::Frame(header) => header,
                HeaderParse::Unsupported => return Err(LocalMediaError::Unsupported),
                HeaderParse::NotSync => {
                    // Junk or a trailing tag: advance one byte and resync.
                    consumed += 1;
                    continue;
                }
            };
            if header.len > rest.len() {
                if input_done {
                    return Err(LocalMediaError::Decode);
                }
                // Wait for the rest of the frame without calling mbop3: a partial frame would
                // reset its bit reservoir and drop the next frames.
                return Ok(DecodeOut {
                    consumed,
                    samples: 0,
                    ended: false,
                });
            }
            if let Some(existing) = self.format {
                if existing != (header.rate, header.channels) {
                    return Err(LocalMediaError::Decode);
                }
            } else {
                self.format = Some((header.rate, header.channels));
            }
            let frame = &rest[..header.len];
            let (samples, info) = self.decoder.decode_frame::<i16>(frame, Some(&mut self.pcm));
            if info.layer != 0 && info.layer != 3 {
                return Err(LocalMediaError::Unsupported);
            }
            let frame_bytes = info.frame_bytes.max(0) as usize;
            if frame_bytes != frame.len() {
                return Err(LocalMediaError::Decode);
            }
            consumed += frame_bytes;
            if samples > 0 {
                if !(1..=2).contains(&info.channels) || info.hz <= 0 {
                    return Err(LocalMediaError::Decode);
                }
                let channels = info.channels as usize;
                let count = samples * channels;
                if count > pcm.len() {
                    return Err(LocalMediaError::Decode);
                }
                pcm[..count].copy_from_slice(&self.pcm[..count]);
                self.frames += 1;
                return Ok(DecodeOut {
                    consumed,
                    samples: count,
                    ended: false,
                });
            }
            // A frame was found but produced no samples (for example a missing bit
            // reservoir); keep scanning the bytes that follow it.
        }
    }

    fn format(&self) -> Option<(u32, u8)> {
        self.format
    }
}

/// Parses one MPEG Layer III frame header and computes its full byte length.
fn parse_frame_header(bytes: &[u8]) -> HeaderParse {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] & 0xE0 != 0xE0 {
        return HeaderParse::NotSync;
    }
    let version = (bytes[1] >> 3) & 0x03;
    let layer = (bytes[1] >> 1) & 0x03;
    let bitrate_index = usize::from(bytes[2] >> 4);
    let rate_index = usize::from((bytes[2] >> 2) & 0x03);
    if version == 1 || layer == 0 || bitrate_index == 15 || rate_index == 3 {
        return HeaderParse::NotSync;
    }
    if layer != 1 {
        return HeaderParse::Unsupported;
    }
    // Free-format streams carry no bitrate in the header; reject them instead of guessing
    // frame boundaries.
    if bitrate_index == 0 {
        return HeaderParse::NotSync;
    }
    let bitrate = if version == 3 {
        [
            0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
        ][bitrate_index]
    } else {
        [
            0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0,
        ][bitrate_index]
    };
    let base = [44_100u32, 48_000, 32_000][rate_index];
    let rate = match version {
        3 => base,
        2 => base / 2,
        _ => base / 4,
    };
    let samples = if version == 3 { 1152usize } else { 576usize };
    let padding = usize::from((bytes[2] >> 1) & 1);
    let len = samples * bitrate as usize * 125 / rate as usize + padding;
    if len <= 4 {
        return HeaderParse::NotSync;
    }
    let channels = if bytes[3] >> 6 == 3 { 1 } else { 2 };
    HeaderParse::Frame(FrameHeader {
        len,
        rate,
        channels,
    })
}

/// Whether the bytes left after the last decoded frame are a tag or padding rather than the
/// beginning of a truncated frame.
fn trailing_tail(rest: &[u8]) -> bool {
    if rest.starts_with(b"TAG") || rest.starts_with(b"APETAGEX") {
        return true;
    }
    if rest.iter().all(|&byte| byte == 0) {
        return true;
    }
    !rest
        .windows(2)
        .any(|pair| pair[0] == 0xFF && (pair[1] & 0xE0) == 0xE0)
}
