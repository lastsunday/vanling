//! FLAC streaming decode through `nanoaudio-flac`, with the 37 KiB decoder state on the heap
//! and an explicit finish pass so a truncated final frame is reported.

use alloc::boxed::Box;
use iot_ui_core::shared::model::LocalMediaError;
use nanoaudio_core::codec::Decoder;
use nanoaudio_flac::FlacDecoder;

use super::{DecodeOut, StreamDecoder};

type Inner = FlacDecoder<i16, 4608, 2, i32>;

pub struct FlacStreamDecoder {
    decoder: Box<Inner>,
    format: Option<(u32, u8)>,
    finishing: bool,
    ended: bool,
    frames: u64,
}

impl Default for FlacStreamDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl FlacStreamDecoder {
    pub fn new() -> Self {
        Self {
            decoder: Box::new(Inner::new()),
            format: None,
            finishing: false,
            ended: false,
            frames: 0,
        }
    }
}

fn map_error(error: nanoaudio_core::Error) -> LocalMediaError {
    match error {
        nanoaudio_core::Error::UnsupportedFormat | nanoaudio_core::Error::TooManyChannels => {
            LocalMediaError::Unsupported
        }
        _ => LocalMediaError::Decode,
    }
}

impl StreamDecoder for FlacStreamDecoder {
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
        if input_done && !self.finishing {
            self.decoder.finish();
            self.finishing = true;
        }
        let progress = match self.decoder.decode(input, pcm) {
            Ok(progress) => progress,
            Err(nanoaudio_core::Error::Incomplete) => {
                if self.finishing && !input.is_empty() {
                    return Err(LocalMediaError::Decode);
                }
                return Ok(DecodeOut {
                    consumed: 0,
                    samples: 0,
                    ended: false,
                });
            }
            Err(error) => return Err(map_error(error)),
        };
        if self.format.is_none()
            && let Some(config) = self.decoder.configuration()
        {
            if config.channels == 0 || config.channels > 2 {
                return Err(LocalMediaError::Unsupported);
            }
            if !(8_000..=192_000).contains(&config.sample_rate) {
                return Err(LocalMediaError::Unsupported);
            }
            self.format = Some((config.sample_rate, config.channels));
        }
        if progress.produced > 0 {
            let channels = self.format.map_or(1, |format| format.1 as usize);
            if progress.produced % channels != 0 {
                return Err(LocalMediaError::Decode);
            }
            self.frames += (progress.produced / channels) as u64;
        }
        let stalled = progress.is_stalled();
        if stalled && self.finishing {
            if !input.is_empty() {
                return Err(LocalMediaError::Decode);
            }
            let total = self
                .decoder
                .stream_information()
                .map(|information| information.total_samples);
            if let Some(total) = total
                && total != 0
                && self.frames != total
            {
                return Err(LocalMediaError::Decode);
            }
            if self.frames == 0 {
                return Err(LocalMediaError::Decode);
            }
            self.ended = true;
            return Ok(DecodeOut {
                consumed: progress.consumed,
                samples: progress.produced,
                ended: true,
            });
        }
        Ok(DecodeOut {
            consumed: progress.consumed,
            samples: progress.produced,
            ended: false,
        })
    }

    fn format(&self) -> Option<(u32, u8)> {
        self.format
    }
}
