#![cfg_attr(not(feature = "wifi"), allow(dead_code))]

//! The control lanes' voice: 16 kHz mono PCM in 20 ms Opus frames, both directions.
//! Codecs and rings are allocated on first use so a board that never opens a voice lane
//! (or a C6 without a speaker) pays neither heap nor stack; closing a session frees them.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::num::NonZeroU32;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use iot_core::drivers::media::Lane;
use iot_core::drivers::mixer::MixHandle;
use opus1::{Application, Bitrate, Channels, InbandFec, OpusDecoder, OpusEncoder, SampleRate};

/// One WS binary message carries one Opus packet behind the lane byte.
pub(crate) const OPUS_FRAME_MS: u64 = 20;
pub(crate) const OPUS_FRAME_SAMPLES: usize = 320;
pub(crate) const OPUS_MAX_PACKET_BYTES: usize = 1_276;
const OPUS_BITRATE: u32 = 24_000;
/// CELT alone encodes a frame in 5.7 ms and needs 9.5 KiB less stack than SILK on the S3,
/// which is what lets the codec run beside the panel (`@/records/iot/https-ws.md`).
const OPUS_COMPLEXITY: u8 = 0;
const _: () = assert!(OPUS_FRAME_SAMPLES == 16_000 * OPUS_FRAME_MS as usize / 1_000);
/// A stalled executor refills the 512 ms lane. Ten 20 ms frames per tick cover the 150–200 ms
/// gaps `[实测]`; a wider burst would spend its own 57 ms of encoding in one tick.
pub(crate) const AUDIO_BURST_FRAMES: usize = 10;
/// 512 ms of 16 kHz capture: one 320x240 JPEG encode holds the executor for up to ~380 ms
/// (measured), and this is what lets a late tick hand frames over instead of overwriting them.
pub(crate) const AUDIO_SAMPLES: usize = 16_000 / 1_000 * 512;

/// The lane byte that says what follows it.
pub(crate) const LANE_OUT: u8 = 0x11;
pub(crate) const LANE_IN: u8 = 0x12;
/// Browser file batches: `[lane][count][u16 BE len + opus]...`.
pub(crate) const LANE_FILE_IN: u8 = 0x15;
pub(crate) const FILE_BATCH_PACKETS: usize = 50;
/// One binary file frame, lane byte included, stays under 7 KiB; a masked frame then fits the
/// control lane's 8 KiB receive buffer.
pub(crate) const FILE_BATCH_BYTES: usize = 7 * 1_024;
const _: () = assert!(FILE_BATCH_PACKETS <= u8::MAX as usize);

/// One control-lane voice message: the lane byte and the Opus packet behind it, as it travels
/// on the wire and as it waits in a ring.
#[derive(Clone, Copy)]
pub(crate) struct Packet {
    len: usize,
    bytes: [u8; PACKET_BYTES],
}

pub(crate) const PACKET_BYTES: usize = 1 + OPUS_MAX_PACKET_BYTES;
const _: () = assert!(PACKET_BYTES == 1 + OPUS_MAX_PACKET_BYTES);

impl Packet {
    pub(crate) const ZERO: Self = Self {
        len: 0,
        bytes: [0; PACKET_BYTES],
    };

    /// Wraps a finished packet; `None` when it does not fit one message.
    pub(crate) fn new(lane: u8, opus: &[u8]) -> Option<Self> {
        let len = 1 + opus.len();
        if opus.is_empty() || len > PACKET_BYTES {
            return None;
        }
        let mut packet = Self::ZERO;
        packet.bytes[0] = lane;
        packet.bytes[1..len].copy_from_slice(opus);
        packet.len = len;
        Some(packet)
    }

    /// The whole message, lane byte first.
    pub(crate) fn message(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// The Opus packet behind a non-empty [`LANE_IN`] byte.
    pub(crate) fn opus(&self) -> Option<&[u8]> {
        match &self.bytes[..self.len] {
            [LANE_IN, opus @ ..] if !opus.is_empty() => Some(opus),
            _ => None,
        }
    }
}

/// Splits one browser file batch into its Opus packets; `None` when malformed.
pub(crate) fn file_batch<'a>(
    bytes: &'a [u8],
    packets: &mut [&'a [u8]; FILE_BATCH_PACKETS],
) -> Option<usize> {
    if bytes.len() >= FILE_BATCH_BYTES {
        return None;
    }
    let count = usize::from(*bytes.first()?);
    if count == 0 || count > FILE_BATCH_PACKETS {
        return None;
    }
    let mut at = 1usize;
    for slot in packets.iter_mut().take(count) {
        let head = bytes.get(at..at.checked_add(2)?)?;
        let len = usize::from(u16::from_be_bytes([head[0], head[1]]));
        let start = at + 2;
        let end = start.checked_add(len)?;
        let opus = bytes.get(start..end)?;
        if opus.is_empty() || opus.len() > OPUS_MAX_PACKET_BYTES {
            return None;
        }
        *slot = opus;
        at = end;
    }
    (at == bytes.len()).then_some(count)
}

/// Microphone packets waiting for a session: 320 ms, outlasting one 320x240 encode.
pub(crate) const OUTGOING_SLOTS: usize = 16;
/// A live call needs a short jitter buffer; a file prefill needs a second plus two bursts.
pub(crate) const LIVE_SLOTS: usize = 32;
pub(crate) const FILE_SLOTS: usize = 128;
pub(crate) type Outgoing = Lane<Packet, OUTGOING_SLOTS>;
type LiveLane = Lane<Packet, LIVE_SLOTS>;
type FileLane = Lane<Packet, FILE_SLOTS>;

/// The microphone encoder's heap state; lazy so a radio without a mic pays nothing.
pub(crate) struct Encoder {
    encoder: Option<Box<OpusEncoder>>,
    /// Encoder input as f32: `encode_i16` still holds a 46 KiB fixed buffer on the main stack.
    pcm: Vec<f32>,
}

impl Encoder {
    pub(crate) const fn new() -> Self {
        Self {
            encoder: None,
            pcm: Vec::new(),
        }
    }

    /// Encodes one 16-bit mono frame on the heap path, matching `encode_i16`'s 16-bit depth.
    pub(crate) fn encode(&mut self, input: &[i16], output: &mut [u8]) -> Option<usize> {
        if input.len() < OPUS_FRAME_SAMPLES {
            return None;
        }
        if self.encoder.is_none() {
            let mut encoder = match OpusEncoder::new(
                SampleRate::Hz16000,
                Channels::Mono,
                Application::RestrictedCelt,
            ) {
                Ok(encoder) => encoder,
                Err(error) => {
                    log::warn!("[WS] the Opus encoder could not start: {error}");
                    return None;
                }
            };
            let bitrate = NonZeroU32::new(OPUS_BITRATE)?;
            encoder.set_bitrate(Bitrate::BitsPerSecond(bitrate));
            if let Err(error) = encoder.set_complexity(OPUS_COMPLEXITY) {
                log::warn!("[WS] the Opus complexity was refused: {error}");
                return None;
            }
            if let Err(error) = encoder.set_lsb_depth(16) {
                log::warn!("[WS] the Opus LSB depth was refused: {error}");
                return None;
            }
            encoder.set_vbr(true);
            encoder.set_dtx(false);
            encoder.set_inband_fec(InbandFec::Off);
            self.encoder = Some(Box::new(encoder));
            self.pcm.resize(OPUS_FRAME_SAMPLES, 0.0);
        }
        let Self { encoder, pcm } = self;
        let encoder = encoder.as_deref_mut()?;
        if pcm.len() != OPUS_FRAME_SAMPLES {
            return None;
        }
        for (value, &sample) in pcm.iter_mut().zip(&input[..OPUS_FRAME_SAMPLES]) {
            *value = f32::from(sample) * (1.0 / 32768.0);
        }
        match encoder.encode(pcm, OPUS_FRAME_SAMPLES, output) {
            Ok(len) => Some(len),
            Err(error) => {
                log::warn!("[WS] the microphone frame did not encode: {error}");
                None
            }
        }
    }
}

/// One channel's decoder; dropping the session drops it.
struct Decoder {
    decoder: Option<Box<OpusDecoder>>,
}

impl Decoder {
    const fn new() -> Self {
        Self { decoder: None }
    }

    fn decode(&mut self, packet: &[u8], output: &mut [i16]) -> Option<usize> {
        if self.decoder.is_none() {
            let decoder = match OpusDecoder::new(SampleRate::Hz16000, Channels::Mono) {
                Ok(decoder) => decoder,
                Err(error) => {
                    log::warn!("[WS] the Opus decoder could not start: {error}");
                    return None;
                }
            };
            self.decoder = Some(Box::new(decoder));
        }
        let decoder = self.decoder.as_deref_mut()?;
        match decoder.decode_i16(packet, OPUS_FRAME_SAMPLES, output) {
            Ok(count) => Some(count.min(OPUS_FRAME_SAMPLES)),
            Err(error) => {
                log::warn!("[WS] the voice packet did not decode: {error}");
                None
            }
        }
    }

    fn reset(&mut self) {
        self.decoder = None;
    }
}

struct Session {
    id: u32,
    live_packets: Option<Box<LiveLane>>,
    file_packets: Option<Box<FileLane>>,
    live_handle: MixHandle,
    file_handle: MixHandle,
    live_decoder: Decoder,
    file_decoder: Decoder,
    live_last: u32,
    file_last: u32,
    next_file: bool,
}

fn open_lane<const N: usize>(slot: &mut Option<Box<Lane<Packet, N>>>) -> &mut Lane<Packet, N> {
    slot.get_or_insert_with(|| {
        // SAFETY: `Packet::ZERO` and the lane's counters are all-zero, and the layout matches.
        unsafe { Box::from_raw(Lane::<Packet, N>::alloc_zeroed()) }
    })
}

impl Session {
    fn new(id: u32, live: MixHandle, file: MixHandle) -> Self {
        Self {
            id,
            live_packets: None,
            file_packets: None,
            live_handle: live,
            file_handle: file,
            live_decoder: Decoder::new(),
            file_decoder: Decoder::new(),
            live_last: 0,
            file_last: 0,
            next_file: false,
        }
    }

    fn flush_file(&mut self) {
        self.file_handle.flush();
        if let Some(lane) = &self.file_packets {
            let head = lane.head();
            lane.advance(head);
            self.file_last = head;
        }
        self.file_decoder.reset();
    }

    fn decode_lane<const N: usize>(
        lane: Option<&Lane<Packet, N>>,
        handle: &MixHandle,
        decoder: &mut Decoder,
        last: &mut u32,
        inbox: &mut [Packet],
        pcm: &mut [i16],
    ) -> Option<usize> {
        let lane = lane?;
        if inbox.is_empty() || lane.pending() == 0 || handle.room() < OPUS_FRAME_SAMPLES {
            return None;
        }
        if lane.take_next_committed(&mut inbox[..1], last) == 0 {
            return None;
        }
        let Some(opus) = inbox[0].opus() else {
            return Some(0);
        };
        let Some(got) = decoder.decode(opus, pcm) else {
            return Some(0);
        };
        if got == 0 {
            return Some(0);
        }
        Some(if handle.push(&pcm[..got]) { got } else { 0 })
    }

    /// Takes and decodes one packet, alternating live and file lanes on successive packets.
    fn decode_one(&mut self, inbox: &mut [Packet], pcm: &mut [i16]) -> Option<usize> {
        if self.next_file {
            if let Some(got) = Self::decode_lane(
                self.file_packets.as_deref(),
                &self.file_handle,
                &mut self.file_decoder,
                &mut self.file_last,
                inbox,
                pcm,
            ) {
                self.next_file = false;
                return Some(got);
            }
            if let Some(got) = Self::decode_lane(
                self.live_packets.as_deref(),
                &self.live_handle,
                &mut self.live_decoder,
                &mut self.live_last,
                inbox,
                pcm,
            ) {
                self.next_file = true;
                return Some(got);
            }
        } else {
            if let Some(got) = Self::decode_lane(
                self.live_packets.as_deref(),
                &self.live_handle,
                &mut self.live_decoder,
                &mut self.live_last,
                inbox,
                pcm,
            ) {
                self.next_file = true;
                return Some(got);
            }
            if let Some(got) = Self::decode_lane(
                self.file_packets.as_deref(),
                &self.file_handle,
                &mut self.file_decoder,
                &mut self.file_last,
                inbox,
                pcm,
            ) {
                self.next_file = false;
                return Some(got);
            }
        }
        None
    }
}

/// One control session's two channels, addressed by an id held only by that session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SessionId(u32);

/// The rings and sessions the composition root builds: the coordinator writes the microphone
/// into `outgoing` and decodes each session's packets; sessions push theirs here.
pub struct VoiceHub {
    outgoing: AtomicPtr<Outgoing>,
    // Accessed only from the main executor; `NoopRawMutex` keeps a long decode from
    // masking the audio feed interrupt.
    sessions: Mutex<NoopRawMutex, RefCell<Vec<Option<Session>>>>,
    next_id: AtomicU32,
    cursor: AtomicU32,
    dropped: AtomicU32,
    flushes: AtomicU32,
}

impl VoiceHub {
    pub(crate) const fn new() -> Self {
        Self {
            outgoing: AtomicPtr::new(core::ptr::null_mut()),
            sessions: Mutex::new(RefCell::new(Vec::new())),
            next_id: AtomicU32::new(1),
            cursor: AtomicU32::new(0),
            dropped: AtomicU32::new(0),
            flushes: AtomicU32::new(0),
        }
    }

    /// The coordinator writes the microphone here and every control session reads it.
    pub(crate) fn outgoing(&self) -> &'static Outgoing {
        let mut pointer = self.outgoing.load(Ordering::Acquire);
        if pointer.is_null() {
            // SAFETY: `Packet` all-zero is a valid lane.
            let fresh = unsafe { Outgoing::alloc_zeroed() };
            pointer = match self.outgoing.compare_exchange(
                core::ptr::null_mut(),
                fresh,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => fresh,
                Err(existing) => {
                    // SAFETY: the loser was never published, so only this branch holds it.
                    drop(unsafe { Box::from_raw(fresh) });
                    existing
                }
            };
        }
        // SAFETY: a non-null pointer is a leaked allocation that is never freed.
        unsafe { &*pointer }
    }

    pub(crate) fn open(&self, live: MixHandle, file: MixHandle) -> SessionId {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let session = Session::new(id, live, file);
        self.sessions.lock(|slots| {
            let slots = &mut *slots.borrow_mut();
            if let Some(slot) = slots.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(session);
            } else {
                slots.push(Some(session));
            }
        });
        SessionId(id)
    }

    pub(crate) fn close(&self, id: SessionId) -> Option<(MixHandle, MixHandle)> {
        self.sessions.lock(|slots| {
            let slots = &mut *slots.borrow_mut();
            let slot = slots
                .iter_mut()
                .find(|slot| slot.as_ref().is_some_and(|session| session.id == id.0))?;
            let session = slot.take()?;
            Some((session.live_handle, session.file_handle))
        })
    }

    pub(crate) fn push_live(&self, id: SessionId, packet: &Packet) {
        let mut rejected = false;
        self.sessions.lock(|slots| {
            let slots = &mut *slots.borrow_mut();
            if let Some(session) = slots
                .iter_mut()
                .flatten()
                .find(|session| session.id == id.0)
            {
                let lane = open_lane(&mut session.live_packets);
                rejected = !lane.try_push(core::slice::from_ref(packet));
            }
        });
        if rejected {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn push_file_batch(&self, id: SessionId, batch: &[u8]) {
        let mut packets = [&[][..]; FILE_BATCH_PACKETS];
        let Some(count) = file_batch(batch, &mut packets) else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let mut rejected = false;
        self.sessions.lock(|slots| {
            let slots = &mut *slots.borrow_mut();
            let Some(session) = slots
                .iter_mut()
                .flatten()
                .find(|session| session.id == id.0)
            else {
                return;
            };
            let lane = open_lane(&mut session.file_packets);
            if lane.room() < count {
                rejected = true;
                return;
            }
            for opus in &packets[..count] {
                let Some(packet) = Packet::new(LANE_IN, opus) else {
                    rejected = true;
                    break;
                };
                if !lane.try_push(core::slice::from_ref(&packet)) {
                    rejected = true;
                    break;
                }
            }
        });
        if rejected {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn flush_file(&self, id: SessionId) {
        let mut flushed = false;
        self.sessions.lock(|slots| {
            let slots = &mut *slots.borrow_mut();
            if let Some(session) = slots
                .iter_mut()
                .flatten()
                .find(|session| session.id == id.0)
            {
                session.flush_file();
                flushed = true;
            }
        });
        if flushed {
            self.flushes.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn dropped(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed)
    }

    pub(crate) fn flushes(&self) -> u32 {
        self.flushes.load(Ordering::Relaxed)
    }

    /// Whether any session still has queued packets waiting for the decoder.
    pub(crate) fn pending(&self) -> bool {
        self.sessions.lock(|slots| {
            slots.borrow().iter().flatten().any(|session| {
                session
                    .live_packets
                    .as_deref()
                    .is_some_and(|lane| lane.pending() > 0)
                    || session
                        .file_packets
                        .as_deref()
                        .is_some_and(|lane| lane.pending() > 0)
            })
        })
    }

    /// Decodes a bounded burst, rotating sessions and alternating each session's lanes.
    pub(crate) fn decode(&self, inbox: &mut [Packet], pcm: &mut [i16]) -> usize {
        if inbox.is_empty() {
            return 0;
        }
        self.sessions.lock(|slots| {
            let slots = &mut *slots.borrow_mut();
            let len = slots.len();
            if len == 0 {
                return 0;
            }
            let mut budget = AUDIO_BURST_FRAMES;
            let mut pushed = 0;
            let mut cursor = self.cursor.load(Ordering::Relaxed) as usize % len;
            let mut quiet = 0;
            while budget > 0 && quiet < len {
                let index = cursor;
                cursor = (cursor + 1) % len;
                match slots[index]
                    .as_mut()
                    .and_then(|session| session.decode_one(inbox, pcm))
                {
                    Some(got) => {
                        budget -= 1;
                        pushed += got;
                        quiet = 0;
                    }
                    None => quiet += 1,
                }
            }
            self.cursor.store(cursor as u32, Ordering::Relaxed);
            pushed
        })
    }
}

/// Picks the newest whole frames out of a take: older whole frames are dropped once more than
/// [`AUDIO_BURST_FRAMES`] accumulated, and the partial tail is carried to the next tick.
pub(crate) fn audio_batch(total: usize) -> (usize, usize, usize) {
    let frames = total / OPUS_FRAME_SAMPLES;
    let kept = frames.min(AUDIO_BURST_FRAMES);
    let skip = (frames - kept) * OPUS_FRAME_SAMPLES;
    (skip, kept, total % OPUS_FRAME_SAMPLES)
}

/// Moves the partial tail of an encoded take to the head for the next tick.
pub(crate) fn keep_tail(samples: &mut [i16], total: usize, remainder: usize) {
    if remainder > 0 {
        samples.copy_within(total - remainder..total, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal() -> Vec<i16> {
        (0..OPUS_FRAME_SAMPLES)
            .map(|index| {
                let phase = (index % 36) as i32;
                let triangle = if phase < 18 { phase } else { 36 - phase } - 9;
                let ripple = (index % 5) as i32 - 2;
                (triangle * 1_300 + ripple * 400) as i16
            })
            .collect()
    }

    #[test]
    fn audio_takes_keep_the_newest_burst_frames_and_carry_the_tail() {
        assert_eq!(audio_batch(0), (0, 0, 0));
        assert_eq!(
            audio_batch(OPUS_FRAME_SAMPLES - 1),
            (0, 0, OPUS_FRAME_SAMPLES - 1)
        );
        assert_eq!(audio_batch(OPUS_FRAME_SAMPLES), (0, 1, 0));
        assert_eq!(
            audio_batch((AUDIO_BURST_FRAMES + 3) * OPUS_FRAME_SAMPLES + 17),
            (3 * OPUS_FRAME_SAMPLES, AUDIO_BURST_FRAMES, 17)
        );
    }

    #[test]
    fn a_partial_tail_survives_the_next_take_and_whole_frames_are_dropped() {
        let mut samples = vec![0i16; AUDIO_SAMPLES];
        for (index, sample) in samples.iter_mut().enumerate() {
            *sample = (index % 32_000) as i16;
        }
        let total = (AUDIO_BURST_FRAMES + 5) * OPUS_FRAME_SAMPLES + 17;
        let (skip, kept, remainder) = audio_batch(total);
        assert_eq!(kept, AUDIO_BURST_FRAMES);
        let first = skip;
        let last = skip + kept * OPUS_FRAME_SAMPLES;
        assert_eq!(
            first,
            5 * OPUS_FRAME_SAMPLES,
            "the oldest whole frame is dropped"
        );
        assert_eq!(last, total - remainder);
        keep_tail(&mut samples, total, remainder);
        let carried: Vec<i16> = samples[..remainder].to_vec();
        let expected: Vec<i16> = (last..total).map(|i| i as i16).collect();
        assert_eq!(carried, expected);

        let head = remainder;
        let got = 2 * OPUS_FRAME_SAMPLES;
        for (offset, sample) in samples[head..head + got].iter_mut().enumerate() {
            *sample = (total + offset) as i16;
        }
        let total = head + got;
        let (skip, kept, remainder) = audio_batch(total);
        assert_eq!((skip, kept, remainder), (0, 2, 17));
        let frames: Vec<i16> = (last..last + got).map(|value| value as i16).collect();
        assert_eq!(&samples[..frames.len()], &frames[..]);
    }

    #[test]
    fn codecs_are_not_allocated_before_use() {
        let encoder = Encoder::new();
        assert!(encoder.encoder.is_none());
        let decoder = Decoder::new();
        assert!(decoder.decoder.is_none());
    }

    fn batch_of(opus: &[u8], count: usize) -> Vec<u8> {
        let mut batch = vec![count as u8];
        for _ in 0..count {
            batch.extend_from_slice(&(opus.len() as u16).to_be_bytes());
            batch.extend_from_slice(opus);
        }
        batch
    }

    #[test]
    fn a_file_batch_yields_each_packet_and_rejects_malformed_bytes() {
        let batch = [2, 0, 3, 1, 2, 3, 0, 2, 4, 5];
        let mut packets = [&[][..]; FILE_BATCH_PACKETS];
        let count = file_batch(&batch, &mut packets).expect("two packets");
        assert_eq!(count, 2);
        assert_eq!(&packets[..count], &[&[1, 2, 3][..], &[4, 5][..]]);
        assert_eq!(file_batch(&[], &mut packets), None, "empty");
        assert_eq!(file_batch(&[0], &mut packets), None, "zero packets");
        assert_eq!(
            file_batch(&[FILE_BATCH_PACKETS as u8 + 1], &mut packets),
            None,
            "too many packets"
        );
        assert_eq!(
            file_batch(&[1, 0, 3, 1, 2], &mut packets),
            None,
            "truncated"
        );
        assert_eq!(file_batch(&[1, 0, 0], &mut packets), None, "empty packet");
        assert_eq!(
            file_batch(&[1, 0, 3, 1, 2, 3, 9], &mut packets),
            None,
            "trailing"
        );
        let mut oversize = vec![1u8, 0x04, 0xfd];
        oversize.extend_from_slice(&[0u8; 1_277]);
        assert_eq!(
            file_batch(&oversize, &mut packets),
            None,
            "oversized packet"
        );
        let fifty = batch_of(&[7], FILE_BATCH_PACKETS);
        assert_eq!(
            file_batch(&fifty, &mut packets),
            Some(FILE_BATCH_PACKETS),
            "fifty small packets are one batch"
        );
        assert_eq!(
            file_batch(&vec![1u8; FILE_BATCH_BYTES], &mut packets),
            None,
            "a batch whose frame would exceed 7 KiB"
        );
    }

    #[test]
    fn a_voice_frame_round_trips_and_allocates_each_codec_lazily() {
        let pcm = signal();
        let mut encoder = Encoder::new();
        let mut packet = [0u8; OPUS_MAX_PACKET_BYTES];
        let len = encoder
            .encode(&pcm, &mut packet)
            .expect("the encoder produces a packet");
        assert!(len > 0 && len <= OPUS_MAX_PACKET_BYTES);
        assert!(encoder.encoder.is_some());

        let mut decoder = Decoder::new();
        let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
        let count = decoder
            .decode(&packet[..len], &mut decoded)
            .expect("the decoder reads the packet");
        assert_eq!(count, OPUS_FRAME_SAMPLES);
        assert!(decoder.decoder.is_some());
        let energy: i64 = decoded
            .iter()
            .map(|&sample| i64::from(sample) * i64::from(sample))
            .sum();
        assert!(
            energy > 1_000_000_000,
            "decoded voice is not silent: {energy}"
        );
    }

    #[test]
    fn sessions_allocate_lanes_per_packet_kind_and_flush_only_the_file_lane() {
        use iot_core::drivers::mixer::Mixer;

        let mixer = Mixer::new();
        let live = mixer.open().expect("live channel");
        let file = mixer.open().expect("file channel");
        let hub = VoiceHub::new();
        let id = hub.open(live, file);
        hub.sessions.lock(|slots| {
            let slots = slots.borrow();
            let session = slots.iter().flatten().next().expect("session");
            assert!(session.live_packets.is_none() && session.file_packets.is_none());
        });

        let pcm = signal();
        let mut encoded = [0u8; OPUS_MAX_PACKET_BYTES];
        let len = Encoder::new()
            .encode(&pcm, &mut encoded)
            .expect("encoded frame");
        let packet = Packet::new(LANE_IN, &encoded[..len]).expect("packet");
        hub.push_live(id, &packet);
        hub.push_file_batch(id, &[1, 0, 0]);
        assert_eq!(hub.dropped(), 1, "a malformed batch was not counted");
        hub.push_file_batch(id, &batch_of(&encoded[..len], 1));
        hub.flush_file(id);
        assert_eq!(hub.flushes(), 1);
        hub.sessions.lock(|slots| {
            let slots = slots.borrow();
            let session = slots.iter().flatten().next().expect("session");
            assert!(session.live_packets.is_some() && session.file_packets.is_some());
            let file_lane = session.file_packets.as_deref().expect("file lane");
            assert_eq!(
                session.file_last,
                file_lane.head(),
                "flush kept queued file packets"
            );
            assert_eq!(file_lane.pending(), 0, "flush did not publish the cut");
            let live_lane = session.live_packets.as_deref().expect("live lane");
            assert_eq!(session.live_last, 0);
            assert!(live_lane.behind(0) > 0, "flush dropped the live packet too");
        });
        assert!(hub.pending());

        let mut inbox = [Packet::ZERO; 1];
        let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
        assert_eq!(hub.decode(&mut inbox, &mut decoded), OPUS_FRAME_SAMPLES);
        assert!(!hub.pending());
        let (live, file) = hub.close(id).expect("closed session");
        mixer.close(live);
        mixer.close(file);
        assert!(
            hub.sessions
                .lock(|slots| slots.borrow().iter().all(Option::is_none))
        );
    }

    #[test]
    fn full_packet_lanes_reject_a_whole_batch_and_count_it() {
        use iot_core::drivers::mixer::Mixer;

        let mixer = Mixer::new();
        let live = mixer.open().expect("live channel");
        let file = mixer.open().expect("file channel");
        let hub = VoiceHub::new();
        let id = hub.open(live, file);
        let packet = Packet::new(LANE_IN, &[1]).expect("packet");
        let batch = batch_of(&[1], FILE_BATCH_PACKETS);
        hub.push_file_batch(id, &batch);
        hub.push_file_batch(id, &batch);
        hub.sessions.lock(|slots| {
            let slots = slots.borrow();
            let session = slots.iter().flatten().next().expect("session");
            let lane = session.file_packets.as_deref().expect("file lane");
            assert_eq!(lane.pending(), 2 * FILE_BATCH_PACKETS);
        });
        hub.push_file_batch(id, &batch);
        assert_eq!(hub.dropped(), 1);
        hub.sessions.lock(|slots| {
            let slots = slots.borrow();
            let session = slots.iter().flatten().next().expect("session");
            let lane = session.file_packets.as_deref().expect("file lane");
            assert_eq!(
                lane.pending(),
                2 * FILE_BATCH_PACKETS,
                "a full lane partly accepted a batch"
            );
        });

        for _ in 0..LIVE_SLOTS {
            hub.push_live(id, &packet);
        }
        hub.push_live(id, &packet);
        assert_eq!(hub.dropped(), 2);
        hub.sessions.lock(|slots| {
            let slots = slots.borrow();
            let session = slots.iter().flatten().next().expect("session");
            assert_eq!(
                session
                    .live_packets
                    .as_deref()
                    .expect("live lane")
                    .pending(),
                LIVE_SLOTS
            );
        });
    }

    #[test]
    fn decode_leaves_a_packet_queued_when_the_mixer_ring_is_full() {
        use iot_core::drivers::mixer::{Mixer, STREAM_RING_SAMPLES};

        let mixer = Mixer::new();
        let live = mixer.open().expect("live channel");
        let file = mixer.open().expect("file channel");
        let hub = VoiceHub::new();
        let id = hub.open(live, file);
        let pcm = signal();
        let mut encoded = [0u8; OPUS_MAX_PACKET_BYTES];
        let len = Encoder::new()
            .encode(&pcm, &mut encoded)
            .expect("encoded frame");
        let packet = Packet::new(LANE_IN, &encoded[..len]).expect("packet");
        hub.push_live(id, &packet);
        assert!(live.push(&vec![0i16; STREAM_RING_SAMPLES]));
        assert_eq!(live.room(), 0);

        let mut inbox = [Packet::ZERO; 1];
        let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
        assert_eq!(hub.decode(&mut inbox, &mut decoded), 0);
        hub.sessions.lock(|slots| {
            let slots = slots.borrow();
            let session = slots.iter().flatten().next().expect("session");
            assert_eq!(session.live_last, 0);
            assert_eq!(
                session
                    .live_packets
                    .as_deref()
                    .expect("live lane")
                    .pending(),
                1,
                "a full ring consumed the packet anyway"
            );
        });
        live.flush();
        // The feed observes the cut and releases the flushed samples before decoding resumes.
        let mut out = [0i16; 6];
        mixer.fill(&mut out);
        assert_eq!(hub.decode(&mut inbox, &mut decoded), OPUS_FRAME_SAMPLES);
    }

    #[test]
    fn decode_rotates_sessions_and_alternates_live_and_file() {
        use iot_core::drivers::mixer::Mixer;

        let mixer = Mixer::new();
        let hub = VoiceHub::new();
        let open = || {
            let live = mixer.open().expect("live channel");
            let file = mixer.open().expect("file channel");
            hub.open(live, file)
        };
        let first = open();
        let second = open();
        let pcm = signal();
        let mut encoded = [0u8; OPUS_MAX_PACKET_BYTES];
        let len = Encoder::new()
            .encode(&pcm, &mut encoded)
            .expect("encoded frame");
        let packet = Packet::new(LANE_IN, &encoded[..len]).expect("packet");
        let batch = batch_of(&encoded[..len], 3);
        for id in [first, second] {
            for _ in 0..3 {
                hub.push_live(id, &packet);
            }
            hub.push_file_batch(id, &batch);
        }
        let mut inbox = [Packet::ZERO; 1];
        let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
        assert_eq!(
            hub.decode(&mut inbox, &mut decoded),
            10 * OPUS_FRAME_SAMPLES
        );
        hub.sessions.lock(|slots| {
            let slots = slots.borrow();
            for id in [first.0, second.0] {
                let session = slots
                    .iter()
                    .flatten()
                    .find(|session| session.id == id)
                    .expect("session");
                let live = session.live_packets.as_deref().expect("live lane");
                let file = session.file_packets.as_deref().expect("file lane");
                assert_eq!(live.pending(), 0, "live lane was not alternated");
                assert_eq!(file.pending(), 1, "file lane was starved or over-read");
                assert_eq!(session.live_last, 3);
                assert_eq!(session.file_last, 2);
            }
        });
    }
}
