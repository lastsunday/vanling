//! Streaming PCM WAV parser: RIFF chunks are skipped without buffering their payload.

use iot_ui_core::shared::model::LocalMediaError;

use super::{DecodeOut, StreamDecoder};

enum WavState {
    Header { len: u8 },
    ChunkHeader { len: u8 },
    Fmt { chunk_size: u32, len: u8 },
    Skip { remaining: u64 },
    Audio { remaining: u32 },
    Done,
}

pub struct WavDecoder {
    state: WavState,
    head: [u8; 12],
    chunk: [u8; 8],
    fmt: [u8; 16],
    format: Option<(u32, u8)>,
    block_align: u16,
    bits: u16,
}

impl Default for WavDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl WavDecoder {
    pub fn new() -> Self {
        Self {
            state: WavState::Header { len: 0 },
            head: [0; 12],
            chunk: [0; 8],
            fmt: [0; 16],
            format: None,
            block_align: 0,
            bits: 0,
        }
    }

    fn finish_fmt(&mut self, chunk_size: u32) -> Result<(), LocalMediaError> {
        let tag = u16::from_le_bytes([self.fmt[0], self.fmt[1]]);
        let channels = u16::from_le_bytes([self.fmt[2], self.fmt[3]]);
        let rate = u32::from_le_bytes([self.fmt[4], self.fmt[5], self.fmt[6], self.fmt[7]]);
        let byte_rate = u32::from_le_bytes([self.fmt[8], self.fmt[9], self.fmt[10], self.fmt[11]]);
        let align = u16::from_le_bytes([self.fmt[12], self.fmt[13]]);
        let bits = u16::from_le_bytes([self.fmt[14], self.fmt[15]]);
        if tag != 1 {
            return Err(LocalMediaError::Unsupported);
        }
        if !(1..=2).contains(&channels) || rate == 0 {
            return Err(LocalMediaError::Decode);
        }
        if !matches!(bits, 8 | 16 | 24) {
            return Err(LocalMediaError::Unsupported);
        }
        if !(8_000..=96_000).contains(&rate) {
            return Err(LocalMediaError::Unsupported);
        }
        let expected_align = channels * (bits / 8);
        if align != expected_align || byte_rate != rate * u32::from(align) {
            return Err(LocalMediaError::Decode);
        }
        self.format = Some((rate, channels as u8));
        self.block_align = align;
        self.bits = bits;
        let mut remaining = u64::from(chunk_size - 16);
        if chunk_size & 1 != 0 {
            remaining += 1;
        }
        self.state = if remaining > 0 {
            WavState::Skip { remaining }
        } else {
            WavState::ChunkHeader { len: 0 }
        };
        Ok(())
    }
}

impl StreamDecoder for WavDecoder {
    fn decode(
        &mut self,
        input: &[u8],
        input_done: bool,
        pcm: &mut [i16],
    ) -> Result<DecodeOut, LocalMediaError> {
        let mut consumed = 0usize;
        let mut samples = 0usize;
        loop {
            let rest = &input[consumed..];
            match &mut self.state {
                WavState::Header { len } => {
                    if rest.is_empty() {
                        if input_done {
                            return Err(LocalMediaError::Decode);
                        }
                        break;
                    }
                    let need = 12 - *len as usize;
                    let take = need.min(rest.len());
                    let at = *len as usize;
                    self.head[at..at + take].copy_from_slice(&rest[..take]);
                    *len += take as u8;
                    consumed += take;
                    if *len == 12 {
                        if &self.head[0..4] != b"RIFF" || &self.head[8..12] != b"WAVE" {
                            return Err(LocalMediaError::Decode);
                        }
                        self.state = WavState::ChunkHeader { len: 0 };
                    }
                }
                WavState::ChunkHeader { len } => {
                    if rest.is_empty() {
                        if input_done {
                            return Err(LocalMediaError::Decode);
                        }
                        break;
                    }
                    let need = 8 - *len as usize;
                    let take = need.min(rest.len());
                    let at = *len as usize;
                    self.chunk[at..at + take].copy_from_slice(&rest[..take]);
                    *len += take as u8;
                    consumed += take;
                    if *len == 8 {
                        let size = u32::from_le_bytes([
                            self.chunk[4],
                            self.chunk[5],
                            self.chunk[6],
                            self.chunk[7],
                        ]);
                        if &self.chunk[0..4] == b"fmt " {
                            if size < 16 {
                                return Err(LocalMediaError::Decode);
                            }
                            self.state = WavState::Fmt {
                                chunk_size: size,
                                len: 0,
                            };
                        } else if &self.chunk[0..4] == b"data" {
                            if self.format.is_none()
                                || size == 0
                                || !size.is_multiple_of(u32::from(self.block_align))
                            {
                                return Err(LocalMediaError::Decode);
                            }
                            self.state = WavState::Audio { remaining: size };
                        } else {
                            let remaining = u64::from(size) + u64::from(size & 1);
                            self.state = WavState::Skip { remaining };
                        }
                    }
                }
                WavState::Fmt { chunk_size, len } => {
                    if rest.is_empty() {
                        if input_done {
                            return Err(LocalMediaError::Decode);
                        }
                        break;
                    }
                    let need = 16 - *len as usize;
                    let take = need.min(rest.len());
                    let at = *len as usize;
                    self.fmt[at..at + take].copy_from_slice(&rest[..take]);
                    *len += take as u8;
                    consumed += take;
                    if *len == 16 {
                        let chunk_size = *chunk_size;
                        self.finish_fmt(chunk_size)?;
                    }
                }
                WavState::Skip { remaining } => {
                    if rest.is_empty() {
                        if input_done && *remaining > 0 {
                            return Err(LocalMediaError::Decode);
                        }
                        break;
                    }
                    let take = (*remaining).min(rest.len() as u64) as usize;
                    *remaining -= take as u64;
                    consumed += take;
                    if *remaining == 0 {
                        self.state = WavState::ChunkHeader { len: 0 };
                    }
                }
                WavState::Audio { remaining } => {
                    let align = self.block_align as usize;
                    let channels = self.format.expect("audio only follows fmt").1 as usize;
                    if *remaining == 0 {
                        self.state = WavState::Done;
                        return Ok(DecodeOut {
                            consumed,
                            samples,
                            ended: true,
                        });
                    }
                    if rest.len() < align {
                        if input_done {
                            return Err(LocalMediaError::Decode);
                        }
                        break;
                    }
                    let frames = rest.len() / align;
                    let room_frames = (pcm.len() - samples) / channels;
                    let take = frames.min(room_frames);
                    if take == 0 {
                        break;
                    }
                    let bytes_per = (self.bits / 8) as usize;
                    for frame in 0..take {
                        let base = frame * align;
                        for channel in 0..channels {
                            let at = base + channel * bytes_per;
                            let value = match self.bits {
                                8 => (i16::from(rest[at]) - 128) << 8,
                                16 => i16::from_le_bytes([rest[at], rest[at + 1]]),
                                _ => {
                                    let raw = i32::from_le_bytes([
                                        rest[at],
                                        rest[at + 1],
                                        rest[at + 2],
                                        0,
                                    ]);
                                    let signed = (raw << 8) >> 8;
                                    (signed >> 8) as i16
                                }
                            };
                            pcm[samples] = value;
                            samples += 1;
                        }
                    }
                    let used = take * align;
                    consumed += used;
                    *remaining -= used as u32;
                    if *remaining == 0 {
                        self.state = WavState::Done;
                        return Ok(DecodeOut {
                            consumed,
                            samples,
                            ended: true,
                        });
                    }
                    if samples >= pcm.len() {
                        break;
                    }
                }
                WavState::Done => {
                    return Ok(DecodeOut {
                        consumed,
                        samples,
                        ended: true,
                    });
                }
            }
        }
        Ok(DecodeOut {
            consumed,
            samples,
            ended: false,
        })
    }

    fn format(&self) -> Option<(u32, u8)> {
        self.format
    }
}
