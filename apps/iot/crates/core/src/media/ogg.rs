//! Ogg page demuxer for Opus: validates page CRCs, reassembles packets across pages and
//! decodes 48 kHz Opus through `opus1`. Only one packet is decoded per call so the caller's
//! bounded PCM scratch never has to hold several pages of audio.

use alloc::boxed::Box;
use iot_ui_core::shared::model::LocalMediaError;
use opus1::{Channels, OpusDecoder, SampleRate};

use super::{DecodeOut, StreamDecoder};

const OGG_MAX_PAGE: usize = 16 * 1024;
const OPUS_MAX_PACKET: usize = 1275;
const OPUS_MAX_SAMPLES: usize = 5760;
const OPUS_TAGS: &[u8; 8] = b"OpusTags";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Head,
    AfterHead,
    Audio,
}

struct PendingPage {
    laces: [u8; 255],
    nsegs: usize,
    seg_index: usize,
    body_pos: usize,
    total: usize,
    granule: u64,
    eos: bool,
}

enum PageParse {
    NeedMore,
    Skip(usize),
    Ready(Box<PendingPage>),
}

pub struct OggDecoder {
    opus: Option<Box<OpusDecoder>>,
    phase: Phase,
    serial: Option<u32>,
    pre_skip: u64,
    decoded: u64,
    format: Option<(u32, u8)>,
    page: Option<PendingPage>,
    packet: [u8; OPUS_MAX_PACKET],
    packet_len: usize,
    packet_discard: bool,
    packet_open: bool,
    saw_head: bool,
    audio_packets: u32,
    ended: bool,
}

impl Default for OggDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl OggDecoder {
    pub fn new() -> Self {
        Self {
            opus: None,
            phase: Phase::Head,
            serial: None,
            pre_skip: 0,
            decoded: 0,
            format: None,
            page: None,
            packet: [0; OPUS_MAX_PACKET],
            packet_len: 0,
            packet_discard: false,
            packet_open: false,
            saw_head: false,
            audio_packets: 0,
            ended: false,
        }
    }

    fn parse_page(&mut self, rest: &[u8], input_done: bool) -> Result<PageParse, LocalMediaError> {
        if rest.len() < 27 {
            return if input_done {
                Err(LocalMediaError::Decode)
            } else {
                Ok(PageParse::NeedMore)
            };
        }
        if &rest[0..4] != b"OggS" || rest[4] != 0 {
            return Err(LocalMediaError::Decode);
        }
        let header_type = rest[5];
        if header_type & !0x07 != 0 {
            return Err(LocalMediaError::Decode);
        }
        let nsegs = rest[26] as usize;
        let header_len = 27 + nsegs;
        if rest.len() < header_len {
            return if input_done {
                Err(LocalMediaError::Decode)
            } else {
                Ok(PageParse::NeedMore)
            };
        }
        let mut body_len = 0usize;
        for &lace in &rest[27..header_len] {
            body_len += lace as usize;
        }
        if body_len > OGG_MAX_PAGE {
            return Err(LocalMediaError::Decode);
        }
        let total = header_len + body_len;
        if rest.len() < total {
            return if input_done {
                Err(LocalMediaError::Decode)
            } else {
                Ok(PageParse::NeedMore)
            };
        }
        let want = u32::from_le_bytes([rest[22], rest[23], rest[24], rest[25]]);
        let mut crc = 0u32;
        for &byte in &rest[0..22] {
            crc = crc_byte(crc, byte);
        }
        for _ in 0..4 {
            crc = crc_byte(crc, 0);
        }
        for &byte in &rest[26..total] {
            crc = crc_byte(crc, byte);
        }
        if crc != want {
            return Err(LocalMediaError::Decode);
        }
        let serial = u32::from_le_bytes([rest[14], rest[15], rest[16], rest[17]]);
        match self.serial {
            Some(ours) if ours != serial => return Ok(PageParse::Skip(total)),
            None => self.serial = Some(serial),
            _ => {}
        }
        let cont = header_type & 0x01 != 0;
        if cont != self.packet_open {
            return Err(LocalMediaError::Decode);
        }
        let granule = u64::from_le_bytes([
            rest[6], rest[7], rest[8], rest[9], rest[10], rest[11], rest[12], rest[13],
        ]);
        let mut laces = [0u8; 255];
        laces[..nsegs].copy_from_slice(&rest[27..header_len]);
        Ok(PageParse::Ready(Box::new(PendingPage {
            laces,
            nsegs,
            seg_index: 0,
            body_pos: header_len,
            total,
            granule,
            eos: header_type & 0x04 != 0,
        })))
    }

    fn append_packet_bytes(&mut self, chunk: &[u8]) -> Result<(), LocalMediaError> {
        if self.packet_discard {
            return Ok(());
        }
        if self.phase == Phase::AfterHead {
            let mut offset = 0usize;
            while offset < chunk.len() && self.packet_len < OPUS_TAGS.len() {
                let byte = chunk[offset];
                if byte != OPUS_TAGS[self.packet_len] {
                    break;
                }
                self.packet[self.packet_len] = byte;
                self.packet_len += 1;
                offset += 1;
                if self.packet_len == OPUS_TAGS.len() {
                    self.packet_discard = true;
                    self.packet_len = 0;
                    self.phase = Phase::Audio;
                    return Ok(());
                }
            }
            return self.append_audio(&chunk[offset..]);
        }
        self.append_audio(chunk)
    }

    fn append_audio(&mut self, chunk: &[u8]) -> Result<(), LocalMediaError> {
        if chunk.len() > OPUS_MAX_PACKET - self.packet_len {
            return Err(LocalMediaError::Decode);
        }
        self.packet[self.packet_len..self.packet_len + chunk.len()].copy_from_slice(chunk);
        self.packet_len += chunk.len();
        Ok(())
    }

    fn parse_head(&mut self) -> Result<(), LocalMediaError> {
        let len = self.packet_len;
        if len < 8 {
            return Err(LocalMediaError::Decode);
        }
        if &self.packet[..8] != b"OpusHead" {
            return Err(LocalMediaError::Unsupported);
        }
        if len < 19 {
            return Err(LocalMediaError::Decode);
        }
        let version = self.packet[8];
        if version == 0 {
            return Err(LocalMediaError::Decode);
        }
        if version != 1 {
            return Err(LocalMediaError::Unsupported);
        }
        let channels = self.packet[9];
        if channels == 0 {
            return Err(LocalMediaError::Decode);
        }
        if channels > 2 {
            return Err(LocalMediaError::Unsupported);
        }
        let mapping = self.packet[18];
        if mapping != 0 {
            return Err(LocalMediaError::Unsupported);
        }
        let pre_skip = u16::from_le_bytes([self.packet[10], self.packet[11]]) as u64;
        let channels = if channels == 1 {
            Channels::Mono
        } else {
            Channels::Stereo
        };
        let decoder =
            OpusDecoder::new(SampleRate::Hz48000, channels).map_err(|_| LocalMediaError::Decode)?;
        self.opus = Some(Box::new(decoder));
        self.pre_skip = pre_skip;
        self.decoded = 0;
        self.format = Some((48_000, channels.count() as u8));
        self.saw_head = true;
        Ok(())
    }

    fn decode_current_packet(
        &mut self,
        pcm: &mut [i16],
        granule: u64,
    ) -> Result<usize, LocalMediaError> {
        let channels = self.format.ok_or(LocalMediaError::Decode)?.1 as usize;
        if self.packet_len == 0 {
            return Err(LocalMediaError::Decode);
        }
        if pcm.len() < OPUS_MAX_SAMPLES * channels {
            return Err(LocalMediaError::Decode);
        }
        let decoder = self.opus.as_mut().ok_or(LocalMediaError::Decode)?;
        let produced = decoder
            .decode_i16(&self.packet[..self.packet_len], OPUS_MAX_SAMPLES, pcm)
            .map_err(|_| LocalMediaError::Decode)?;
        if produced > OPUS_MAX_SAMPLES {
            return Err(LocalMediaError::Decode);
        }
        self.audio_packets = self.audio_packets.saturating_add(1);
        let start = self.decoded;
        let end = start + produced as u64;
        self.decoded = end;
        let lower = self.pre_skip;
        let upper = if granule != u64::MAX && granule > 0 {
            Some(granule)
        } else {
            None
        };
        let lo = start.max(lower);
        let hi = match upper {
            Some(limit) => end.min(limit),
            None => end,
        };
        if hi <= lo {
            return Ok(0);
        }
        let src = ((lo - start) as usize) * channels;
        let len = ((hi - lo) as usize) * channels;
        if src > 0 {
            pcm.copy_within(src..src + len, 0);
        }
        Ok(len)
    }

    fn process_page(
        &mut self,
        page: &mut PendingPage,
        page_bytes: &[u8],
        pcm: &mut [i16],
    ) -> Result<(usize, bool), LocalMediaError> {
        loop {
            if page.seg_index >= page.nsegs {
                if self.packet_open && page.eos {
                    return Err(LocalMediaError::Decode);
                }
                return Ok((0, true));
            }
            let mut complete = false;
            while !complete && page.seg_index < page.nsegs {
                let lace = page.laces[page.seg_index] as usize;
                page.seg_index += 1;
                let start = page.body_pos;
                page.body_pos += lace;
                let chunk = &page_bytes[start..start + lace];
                self.packet_open = true;
                if !self.packet_discard {
                    self.append_packet_bytes(chunk)?;
                }
                if lace < 255 {
                    self.packet_open = false;
                    complete = true;
                }
            }
            if !complete {
                if page.eos {
                    return Err(LocalMediaError::Decode);
                }
                return Ok((0, true));
            }
            if self.packet_discard {
                self.packet_discard = false;
                self.packet_len = 0;
                self.phase = Phase::Audio;
                continue;
            }
            match self.phase {
                Phase::Head => {
                    self.parse_head()?;
                    self.packet_len = 0;
                    self.phase = Phase::AfterHead;
                }
                Phase::AfterHead | Phase::Audio => {
                    self.phase = Phase::Audio;
                    let samples = self.decode_current_packet(pcm, page.granule)?;
                    self.packet_len = 0;
                    if samples > 0 {
                        return Ok((samples, page.seg_index >= page.nsegs));
                    }
                }
            }
        }
    }

    fn finish_stream(&mut self) -> Result<DecodeOut, LocalMediaError> {
        if self.packet_open || !self.saw_head || self.audio_packets == 0 {
            return Err(LocalMediaError::Decode);
        }
        self.ended = true;
        Ok(DecodeOut {
            consumed: 0,
            samples: 0,
            ended: true,
        })
    }
}

impl StreamDecoder for OggDecoder {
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
            let page_start = consumed;
            let rest = &input[page_start..];
            if self.page.is_none() {
                if rest.is_empty() {
                    if input_done {
                        return self.finish_stream();
                    }
                    return Ok(DecodeOut {
                        consumed,
                        samples: 0,
                        ended: false,
                    });
                }
                match self.parse_page(rest, input_done)? {
                    PageParse::NeedMore => {
                        return Ok(DecodeOut {
                            consumed,
                            samples: 0,
                            ended: false,
                        });
                    }
                    PageParse::Skip(length) => {
                        consumed += length;
                        continue;
                    }
                    PageParse::Ready(page) => self.page = Some(*page),
                }
            }
            let mut page = self.page.take().expect("page was just parsed");
            if rest.len() < page.total {
                return Err(LocalMediaError::Decode);
            }
            let page_bytes = &rest[..page.total];
            let (samples, exhausted) = self.process_page(&mut page, page_bytes, pcm)?;
            if exhausted {
                if page.eos && self.packet_open {
                    return Err(LocalMediaError::Decode);
                }
                let ended = page.eos;
                consumed = page_start + page.total;
                if samples > 0 {
                    return Ok(DecodeOut {
                        consumed,
                        samples,
                        ended,
                    });
                }
                if ended {
                    if !self.saw_head || self.audio_packets == 0 {
                        return Err(LocalMediaError::Decode);
                    }
                    self.ended = true;
                    return Ok(DecodeOut {
                        consumed,
                        samples: 0,
                        ended: true,
                    });
                }
            } else {
                self.page = Some(page);
                return Ok(DecodeOut {
                    consumed: page_start,
                    samples,
                    ended: false,
                });
            }
        }
    }

    fn format(&self) -> Option<(u32, u8)> {
        self.format
    }
}

fn crc_byte(mut crc: u32, byte: u8) -> u32 {
    crc ^= (byte as u32) << 24;
    for _ in 0..8 {
        crc = if crc & 0x8000_0000 != 0 {
            (crc << 1) ^ 0x04c1_1db7
        } else {
            crc << 1
        };
    }
    crc
}
