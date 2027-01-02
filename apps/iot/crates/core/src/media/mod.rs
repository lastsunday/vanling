//! Local music decoding: format sniffing plus bounded streaming decoders for WAV, Opus (Ogg),
//! MP3 and FLAC, all feeding one 16 kHz mono i16 stream. Decoder state lives in heap boxes so
//! opening a track never puts tens of kilobytes on a task stack.

pub mod flac;
pub mod mjpeg;
pub mod mp3;
pub mod ogg;
pub mod resample;
pub mod wav;

use alloc::boxed::Box;
use iot_ui_core::shared::model::LocalMediaError;

pub use resample::OUTPUT_RATE;

/// Input window the player fills from storage; large enough for a full FLAC frame and reliable
/// MP3 frame sync without holding the whole file.
pub const INPUT_CAPACITY: usize = 32 * 1024;
/// Interleaved decoder PCM scratch covering one 120 ms stereo Opus packet.
pub const MAX_RAW_SAMPLES: usize = 11_520;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Wav,
    OggOpus,
    Mp3,
    Flac,
}

pub(crate) struct DecodeOut {
    pub consumed: usize,
    pub samples: usize,
    pub ended: bool,
}

pub(crate) trait StreamDecoder {
    fn decode(
        &mut self,
        input: &[u8],
        input_done: bool,
        pcm: &mut [i16],
    ) -> Result<DecodeOut, LocalMediaError>;

    /// Native sample rate and channel count, once the decoder has seen the stream header.
    fn format(&self) -> Option<(u32, u8)>;
}

enum Decoder {
    Wav(wav::WavDecoder),
    Ogg(Box<ogg::OggDecoder>),
    Mp3(mp3::Mp3Decoder),
    Flac(flac::FlacStreamDecoder),
}

impl Decoder {
    fn decode(
        &mut self,
        input: &[u8],
        input_done: bool,
        pcm: &mut [i16],
    ) -> Result<DecodeOut, LocalMediaError> {
        match self {
            Self::Wav(decoder) => decoder.decode(input, input_done, pcm),
            Self::Ogg(decoder) => decoder.decode(input, input_done, pcm),
            Self::Mp3(decoder) => decoder.decode(input, input_done, pcm),
            Self::Flac(decoder) => decoder.decode(input, input_done, pcm),
        }
    }

    fn format(&self) -> Option<(u32, u8)> {
        match self {
            Self::Wav(decoder) => decoder.format(),
            Self::Ogg(decoder) => decoder.format(),
            Self::Mp3(decoder) => decoder.format(),
            Self::Flac(decoder) => decoder.format(),
        }
    }
}

/// Sniffs the container from the first bytes of the file. Empty or unknown data is
/// `Unsupported`; a recognized container with damaged bytes fails later in decoding as
/// `Decode`.
pub fn probe(head: &[u8]) -> Result<Format, LocalMediaError> {
    if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        return Ok(Format::Wav);
    }
    if head.starts_with(b"OggS") {
        return Ok(Format::OggOpus);
    }
    if head.starts_with(b"fLaC") {
        return Ok(Format::Flac);
    }
    if head.starts_with(b"ID3") || is_mpeg_sync(head) {
        return Ok(Format::Mp3);
    }
    Err(LocalMediaError::Unsupported)
}

fn is_mpeg_sync(head: &[u8]) -> bool {
    if head.len() < 2 {
        return false;
    }
    if head[0] != 0xFF || head[1] & 0xE0 != 0xE0 {
        return false;
    }
    if head[1] & 0x18 == 0x08 || head[1] & 0x06 == 0 {
        return false;
    }
    if head.len() >= 4 {
        let bitrate = head[2] >> 4;
        let rate = (head[2] >> 2) & 0x03;
        if bitrate == 0x0F || rate == 0x03 {
            return false;
        }
    }
    true
}

pub struct MusicPlayer {
    input: Box<[u8; INPUT_CAPACITY]>,
    start: usize,
    end: usize,
    input_done: bool,
    decoder: Decoder,
    format: Option<(u32, u8)>,
    resampler: Option<resample::Resampler>,
    raw: Box<[i16; MAX_RAW_SAMPLES]>,
    raw_pos: usize,
    raw_len: usize,
    carry: [i16; 4],
    carry_pos: usize,
    carry_len: usize,
    decoder_ended: bool,
    finished: bool,
    audio_seen: bool,
}

impl MusicPlayer {
    pub fn open(head: &[u8]) -> Result<Self, LocalMediaError> {
        let format = probe(head)?;
        let decoder = match format {
            Format::Wav => Decoder::Wav(wav::WavDecoder::new()),
            Format::OggOpus => Decoder::Ogg(Box::default()),
            Format::Mp3 => Decoder::Mp3(mp3::Mp3Decoder::new()),
            Format::Flac => Decoder::Flac(flac::FlacStreamDecoder::new()),
        };
        let mut player = Self {
            input: Box::new([0; INPUT_CAPACITY]),
            start: 0,
            end: 0,
            input_done: false,
            decoder,
            format: None,
            resampler: None,
            raw: Box::new([0; MAX_RAW_SAMPLES]),
            raw_pos: 0,
            raw_len: 0,
            carry: [0; 4],
            carry_pos: 0,
            carry_len: 0,
            decoder_ended: false,
            finished: false,
            audio_seen: false,
        };
        player.push_input(head);
        Ok(player)
    }

    /// Free tail bytes after compacting already-consumed input.
    pub fn input_room(&self) -> usize {
        INPUT_CAPACITY - (self.end - self.start)
    }

    /// Tail slice for the next storage read; compacts consumed bytes first.
    pub fn input_buf(&mut self) -> &mut [u8] {
        if self.start > 0 {
            self.input.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        &mut self.input[self.end..]
    }

    pub fn commit_input(&mut self, count: usize) {
        self.end = (self.end + count.min(self.input.len() - self.end)).min(INPUT_CAPACITY);
    }

    pub fn push_input(&mut self, bytes: &[u8]) {
        let room = self.input_room();
        let take = bytes.len().min(room);
        if take == 0 {
            return;
        }
        if self.input.len() - self.end < take && self.start > 0 {
            self.input.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        self.input[self.end..self.end + take].copy_from_slice(&bytes[..take]);
        self.end += take;
    }

    pub fn finish_input(&mut self) {
        self.input_done = true;
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Fills `out` with 16 kHz mono samples; returns the count written. A zero return while
    /// `is_finished` is false means the player needs more input (or another call).
    pub fn decode(&mut self, out: &mut [i16]) -> Result<usize, LocalMediaError> {
        if self.finished || out.is_empty() {
            return Ok(0);
        }
        let mut written = 0usize;
        let mut spins = 0usize;
        loop {
            while self.carry_pos < self.carry_len && written < out.len() {
                out[written] = self.carry[self.carry_pos];
                self.carry_pos += 1;
                written += 1;
            }
            if written == out.len() || self.finished {
                return Ok(written);
            }
            if self.raw_pos < self.raw_len {
                let sample = self.raw[self.raw_pos];
                self.raw_pos += 1;
                let resampler = self.resampler.as_mut().ok_or(LocalMediaError::Decode)?;
                let mut tmp = [0i16; 4];
                let count = resampler.push(sample, &mut tmp);
                self.carry[..count].copy_from_slice(&tmp[..count]);
                self.carry_pos = 0;
                self.carry_len = count;
                continue;
            }
            if self.decoder_ended {
                let resampler = self.resampler.as_mut().ok_or(LocalMediaError::Decode)?;
                let mut buf = [0i16; 4];
                let (count, done) = resampler.finish(&mut buf);
                self.carry[..count].copy_from_slice(&buf[..count]);
                self.carry_pos = 0;
                self.carry_len = count;
                if done {
                    if !self.audio_seen {
                        return Err(LocalMediaError::Decode);
                    }
                    self.finished = true;
                }
                if count == 0 && !self.finished {
                    continue;
                }
                continue;
            }
            if spins >= 64 {
                return Ok(written);
            }
            spins += 1;
            let input_done = self.input_done;
            let outcome = {
                let Self {
                    input,
                    start,
                    end,
                    decoder,
                    raw,
                    ..
                } = self;
                decoder.decode(&input[*start..*end], input_done, &mut raw[..])
            }?;
            if outcome.consumed > self.end - self.start {
                return Err(LocalMediaError::Decode);
            }
            self.start += outcome.consumed;
            if outcome.samples > 0 {
                let (rate, channels) = self.decoder.format().ok_or(LocalMediaError::Decode)?;
                if !(1..=2).contains(&channels) {
                    return Err(LocalMediaError::Unsupported);
                }
                if let Some(existing) = self.format {
                    if existing != (rate, channels) {
                        return Err(LocalMediaError::Decode);
                    }
                } else {
                    if !(8_000..=192_000).contains(&rate) {
                        return Err(LocalMediaError::Unsupported);
                    }
                    self.format = Some((rate, channels));
                    self.resampler = Some(resample::Resampler::new(rate));
                }
                let channels = channels as usize;
                if outcome.samples % channels != 0 {
                    return Err(LocalMediaError::Decode);
                }
                let mono_len = downmix_in_place(&mut self.raw[..outcome.samples], channels);
                self.raw_pos = 0;
                self.raw_len = mono_len;
                self.audio_seen = true;
            }
            if outcome.ended {
                self.decoder_ended = true;
            } else if outcome.samples == 0 && outcome.consumed == 0 {
                if input_done {
                    return Err(LocalMediaError::Decode);
                }
                return Ok(written);
            }
        }
    }
}

fn downmix_in_place(raw: &mut [i16], channels: usize) -> usize {
    match channels {
        1 => raw.len(),
        2 => {
            let frames = raw.len() / 2;
            for index in 0..frames {
                let left = i32::from(raw[index * 2]);
                let right = i32::from(raw[index * 2 + 1]);
                raw[index] = ((left + right) / 2) as i16;
            }
            frames
        }
        _ => 0,
    }
}
