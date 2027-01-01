//! Saved microphone recordings: framed Opus payloads behind a CRC-checked VLR1 metadata
//! block, on the flash partition or as one file per slot on removable storage.

mod tf;

pub use tf::TfStore;

use alloc::vec::Vec;

use crate::drivers::credentials::{FlashRegion, RegionError};
use crate::drivers::storage::StorageError;

/// One flash erase sector: metadata lives here so finalizing never touches the payload.
pub const METADATA_BYTES: u32 = 4096;
/// Payload starts at the next sector; metadata rewrites erase only the sector before it.
pub const PAYLOAD_OFFSET: u32 = METADATA_BYTES;
/// One recording slot, matching the partition table entries.
pub const SLOT_BYTES: u32 = 256 * 1024;
/// Largest Opus packet the voice path accepts.
pub const MAX_FRAME_BYTES: usize = 1_276;
const FRAME_HEAD_BYTES: usize = 2;
const FRAME_ALIGN: usize = 4;
const META_BYTES: usize = 28;
const MAGIC: [u8; 4] = *b"VLR1";
const VERSION: u8 = 1;
const STATE_ACTIVE: u8 = 1;
const STATE_READY: u8 = 2;
const MAX_SLOTS: usize = 255;

/// What opening the region found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opened {
    Loaded,
    Blank,
    Unreadable(RegionError),
}

/// Why a recording write or lookup was refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecordError {
    Region(RegionError),
    Storage(StorageError),
    InvalidFrame,
    Full,
    Busy,
    NotFound,
}

impl From<RegionError> for RecordError {
    fn from(error: RegionError) -> Self {
        Self::Region(error)
    }
}

impl From<StorageError> for RecordError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::NoSpace => Self::Full,
            other => Self::Storage(other),
        }
    }
}

/// A completed recording as the state snapshot exposes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Recording {
    pub id: u8,
    pub ms: u32,
    pub bytes: u32,
    pub frames: u32,
    sequence: u32,
}

/// The saved-recording operations the app shares across tasks behind one lock.
pub trait Recordings: Send {
    fn slots(&self) -> usize;
    fn is_recording(&self) -> bool;
    fn active_id(&self) -> Option<u8>;
    /// Path of the file a recording is being written to, when the store keeps files.
    fn active_path(&self) -> Option<alloc::string::String> {
        None
    }
    fn recordings(&self) -> Vec<Recording>;
    fn recording(&self, id: u8) -> Option<Recording>;
    fn start(&mut self) -> Result<u8, RecordError>;
    fn append(&mut self, opus: &[u8], frame_ms: u32) -> Result<(), RecordError>;
    fn stop(&mut self) -> Result<Option<Recording>, RecordError>;
    fn delete(&mut self, id: u8) -> Result<bool, RecordError>;
    fn read_payload(&mut self, id: u8, offset: u32, into: &mut [u8]) -> Result<usize, RecordError>;
    fn read_frame(
        &mut self,
        id: u8,
        offset: u32,
        out: &mut [u8],
    ) -> Result<Option<(u32, usize)>, RecordError>;
}

struct Slot {
    recording: Option<Recording>,
}

struct Active {
    slot: usize,
    id: u8,
    sequence: u32,
    frames: u32,
    ms: u32,
    used: u32,
    staged: Vec<u8>,
}

impl Active {
    fn flush(&mut self, region: &mut impl FlashRegion, slot: usize) -> Result<(), RegionError> {
        if self.staged.is_empty() {
            return Ok(());
        }
        let at = PAYLOAD_OFFSET + self.used - self.staged.len() as u32;
        region.write(slot as u32 * SLOT_BYTES + at, &self.staged)?;
        self.staged.clear();
        Ok(())
    }
}

pub struct Store<R> {
    region: R,
    slots: Vec<Slot>,
    active: Option<Active>,
    next_sequence: u32,
}

impl<R: FlashRegion> Store<R> {
    pub fn open(mut region: R) -> (Self, Opened) {
        let count = (region.len() / SLOT_BYTES).min(MAX_SLOTS as u32) as usize;
        let mut slots = Vec::with_capacity(count);
        let mut unreadable = None;
        let mut newest = 0u32;
        for id in 0..count {
            match read_meta(&mut region, id as u8) {
                Ok(Some(recording)) => {
                    newest = newest.max(recording.sequence);
                    slots.push(Slot {
                        recording: Some(recording),
                    });
                }
                Ok(None) => slots.push(Slot { recording: None }),
                Err(error) => {
                    unreadable = Some(error);
                    slots.push(Slot { recording: None });
                }
            }
        }
        let opened = if count > 0 && slots.iter().any(|slot| slot.recording.is_some()) {
            Opened::Loaded
        } else if let Some(error) = unreadable {
            Opened::Unreadable(error)
        } else {
            Opened::Blank
        };
        (
            Self {
                region,
                slots,
                active: None,
                next_sequence: newest.wrapping_add(1),
            },
            opened,
        )
    }

    pub fn slots(&self) -> usize {
        self.slots.len()
    }

    pub fn is_recording(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_id(&self) -> Option<u8> {
        self.active.as_ref().map(|active| active.id)
    }

    /// Newest first, which is the order the browser lists them in.
    pub fn recordings(&self) -> Vec<Recording> {
        let mut out: Vec<_> = self
            .slots
            .iter()
            .filter_map(|slot| slot.recording)
            .collect();
        out.sort_by_key(|left| core::cmp::Reverse(left.sequence));
        out
    }

    pub fn recording(&self, id: u8) -> Option<Recording> {
        self.slots
            .get(usize::from(id))
            .and_then(|slot| slot.recording)
    }

    /// Claims the first blank slot, or overwrites the oldest completed one.
    pub fn start(&mut self) -> Result<u8, RecordError> {
        if self.active.is_some() {
            return Err(RecordError::Busy);
        }
        let slot = if let Some(index) = self.slots.iter().position(|slot| slot.recording.is_none())
        {
            index
        } else if !self.slots.is_empty() {
            self.slots
                .iter()
                .enumerate()
                .filter_map(|(index, slot)| slot.recording.map(|meta| (index, meta.sequence)))
                .min_by_key(|&(_, sequence)| sequence)
                .map(|(index, _)| index)
                .ok_or(RecordError::Full)?
        } else {
            return Err(RecordError::Full);
        };
        let id = slot as u8;
        let sequence = self.next_sequence;
        self.next_sequence = sequence.wrapping_add(1);
        let at = slot as u32 * SLOT_BYTES;
        self.region.erase(at, SLOT_BYTES)?;
        let meta = Meta {
            state: STATE_ACTIVE,
            id,
            sequence,
            frames: 0,
            ms: 0,
            bytes: 0,
        };
        self.region.write(at, &meta.encode())?;
        self.slots[slot].recording = None;
        self.active = Some(Active {
            slot,
            id,
            sequence,
            frames: 0,
            ms: 0,
            used: 0,
            staged: Vec::new(),
        });
        Ok(id)
    }

    /// Adds one Opus packet; frames stay in RAM until a 4 KB batch or finalization.
    pub fn append(&mut self, opus: &[u8], frame_ms: u32) -> Result<(), RecordError> {
        let Some(active) = self.active.as_mut() else {
            return Err(RecordError::NotFound);
        };
        if opus.is_empty() || opus.len() > MAX_FRAME_BYTES {
            return Err(RecordError::InvalidFrame);
        }
        let aligned = frame_bytes(opus.len());
        if active.used + aligned as u32 > SLOT_BYTES - PAYLOAD_OFFSET {
            return Err(RecordError::Full);
        }
        if active.staged.len() + aligned > STAGE_BYTES {
            active.flush(&mut self.region, active.slot)?;
        }
        let mut frame = [0u8; MAX_FRAME_BYTES + FRAME_HEAD_BYTES + FRAME_ALIGN];
        encode_frame(&mut frame, opus);
        let active = self.active.as_mut().expect("checked above");
        active.staged.extend_from_slice(&frame[..aligned]);
        active.used += aligned as u32;
        active.frames += 1;
        active.ms = active.ms.saturating_add(frame_ms);
        Ok(())
    }

    /// Finalizes the active slot; a zero-frame take is discarded.
    pub fn stop(&mut self) -> Result<Option<Recording>, RecordError> {
        let Some(mut active) = self.active.take() else {
            return Ok(None);
        };
        let at = active.slot as u32 * SLOT_BYTES;
        if active.frames == 0 {
            self.region.erase(at, METADATA_BYTES)?;
            return Ok(None);
        }
        active.flush(&mut self.region, active.slot)?;
        let meta = Meta {
            state: STATE_READY,
            id: active.id,
            sequence: active.sequence,
            frames: active.frames,
            ms: active.ms,
            bytes: active.used,
        };
        self.region.erase(at, METADATA_BYTES)?;
        self.region.write(at, &meta.encode())?;
        let recording = Recording {
            id: active.id,
            ms: active.ms,
            bytes: active.used,
            frames: active.frames,
            sequence: active.sequence,
        };
        self.slots[active.slot].recording = Some(recording);
        Ok(Some(recording))
    }

    /// Erases a finished recording's metadata; refuses the slot currently recording.
    pub fn delete(&mut self, id: u8) -> Result<bool, RecordError> {
        if self.active.as_ref().is_some_and(|active| active.id == id) {
            return Err(RecordError::Busy);
        }
        let Some(slot) = self.slots.get_mut(usize::from(id)) else {
            return Ok(false);
        };
        if slot.recording.is_none() {
            return Ok(false);
        }
        let at = u32::from(id) * SLOT_BYTES;
        self.region.erase(at, METADATA_BYTES)?;
        slot.recording = None;
        Ok(true)
    }

    /// Copies framed payload bytes from `offset` for download or buffered playback.
    pub fn read_payload(
        &mut self,
        id: u8,
        offset: u32,
        into: &mut [u8],
    ) -> Result<usize, RecordError> {
        let Some(recording) = self.recording(id) else {
            return Err(RecordError::NotFound);
        };
        if offset >= recording.bytes || into.is_empty() {
            return Ok(0);
        }
        let len = into.len().min((recording.bytes - offset) as usize);
        let at = u32::from(id) * SLOT_BYTES + PAYLOAD_OFFSET + offset;
        self.region.read(at, &mut into[..len])?;
        Ok(len)
    }

    /// Reads one frame header and Opus packet at `offset`; returns `(next_offset, len)`.
    pub fn read_frame(
        &mut self,
        id: u8,
        offset: u32,
        out: &mut [u8],
    ) -> Result<Option<(u32, usize)>, RecordError> {
        let Some(recording) = self.recording(id) else {
            return Err(RecordError::NotFound);
        };
        if offset >= recording.bytes {
            return Ok(None);
        }
        let at = u32::from(id) * SLOT_BYTES + PAYLOAD_OFFSET + offset;
        let mut head = [0u8; FRAME_HEAD_BYTES];
        self.region.read(at, &mut head)?;
        let len = usize::from(u16::from_be_bytes(head));
        if len == 0 || len > MAX_FRAME_BYTES || len > out.len() {
            return Err(RecordError::InvalidFrame);
        }
        let aligned = frame_bytes(len);
        if offset + aligned as u32 > recording.bytes {
            return Err(RecordError::InvalidFrame);
        }
        self.region
            .read(at + FRAME_HEAD_BYTES as u32, &mut out[..len])?;
        Ok(Some((offset + aligned as u32, len)))
    }
}

impl<R: FlashRegion + Send> Recordings for Store<R> {
    fn slots(&self) -> usize {
        self.slots()
    }

    fn is_recording(&self) -> bool {
        self.is_recording()
    }

    fn active_id(&self) -> Option<u8> {
        self.active_id()
    }

    fn recordings(&self) -> Vec<Recording> {
        self.recordings()
    }

    fn recording(&self, id: u8) -> Option<Recording> {
        self.recording(id)
    }

    fn start(&mut self) -> Result<u8, RecordError> {
        self.start()
    }

    fn append(&mut self, opus: &[u8], frame_ms: u32) -> Result<(), RecordError> {
        self.append(opus, frame_ms)
    }

    fn stop(&mut self) -> Result<Option<Recording>, RecordError> {
        self.stop()
    }

    fn delete(&mut self, id: u8) -> Result<bool, RecordError> {
        self.delete(id)
    }

    fn read_payload(&mut self, id: u8, offset: u32, into: &mut [u8]) -> Result<usize, RecordError> {
        self.read_payload(id, offset, into)
    }

    fn read_frame(
        &mut self,
        id: u8,
        offset: u32,
        out: &mut [u8],
    ) -> Result<Option<(u32, usize)>, RecordError> {
        self.read_frame(id, offset, out)
    }
}

const STAGE_BYTES: usize = 4096;

fn frame_bytes(len: usize) -> usize {
    (FRAME_HEAD_BYTES + len).next_multiple_of(FRAME_ALIGN)
}

fn encode_frame(frame: &mut [u8; MAX_FRAME_BYTES + FRAME_HEAD_BYTES + FRAME_ALIGN], opus: &[u8]) {
    let len = opus.len() as u16;
    frame[..FRAME_HEAD_BYTES].copy_from_slice(&len.to_be_bytes());
    frame[FRAME_HEAD_BYTES..FRAME_HEAD_BYTES + opus.len()].copy_from_slice(opus);
    let aligned = frame_bytes(opus.len());
    frame[FRAME_HEAD_BYTES + opus.len()..aligned].fill(0);
}

struct Meta {
    state: u8,
    id: u8,
    sequence: u32,
    frames: u32,
    ms: u32,
    bytes: u32,
}

impl Meta {
    fn encode(&self) -> [u8; META_BYTES] {
        let mut out = [0u8; META_BYTES];
        out[..4].copy_from_slice(&MAGIC);
        out[4] = VERSION;
        out[5] = self.state;
        out[6] = self.id;
        out[8..12].copy_from_slice(&self.sequence.to_le_bytes());
        out[12..16].copy_from_slice(&self.frames.to_le_bytes());
        out[16..20].copy_from_slice(&self.ms.to_le_bytes());
        out[20..24].copy_from_slice(&self.bytes.to_le_bytes());
        let checksum = crc32(&out[..24]);
        out[24..28].copy_from_slice(&checksum.to_le_bytes());
        out
    }

    fn decode(bytes: &[u8; META_BYTES]) -> Option<Self> {
        if bytes[..4] != MAGIC || bytes[4] != VERSION {
            return None;
        }
        let checksum = u32::from_le_bytes(bytes[24..28].try_into().ok()?);
        if crc32(&bytes[..24]) != checksum {
            return None;
        }
        Some(Self {
            state: bytes[5],
            id: bytes[6],
            sequence: u32::from_le_bytes(bytes[8..12].try_into().ok()?),
            frames: u32::from_le_bytes(bytes[12..16].try_into().ok()?),
            ms: u32::from_le_bytes(bytes[16..20].try_into().ok()?),
            bytes: u32::from_le_bytes(bytes[20..24].try_into().ok()?),
        })
    }
}

fn read_meta(region: &mut impl FlashRegion, id: u8) -> Result<Option<Recording>, RegionError> {
    let mut bytes = [0u8; META_BYTES];
    region.read(u32::from(id) * SLOT_BYTES, &mut bytes)?;
    let Some(meta) = Meta::decode(&bytes) else {
        return Ok(None);
    };
    if meta.state != STATE_READY || meta.id != id || meta.bytes > SLOT_BYTES - PAYLOAD_OFFSET {
        return Ok(None);
    }
    Ok(Some(Recording {
        id,
        ms: meta.ms,
        bytes: meta.bytes,
        frames: meta.frames,
        sequence: meta.sequence,
    }))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let carry = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & carry);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::rc::Rc;
    use alloc::vec;
    use core::cell::RefCell;

    #[derive(Default)]
    struct Stats {
        erases: u32,
        writes: u32,
    }

    struct Fake {
        bytes: Vec<u8>,
        stats: Rc<RefCell<Stats>>,
        dead: bool,
    }

    impl Fake {
        fn slots(count: usize) -> Self {
            Self {
                bytes: vec![0xFF; count * SLOT_BYTES as usize],
                stats: Rc::new(RefCell::new(Stats::default())),
                dead: false,
            }
        }

        fn stats(&self) -> Rc<RefCell<Stats>> {
            self.stats.clone()
        }
    }

    impl FlashRegion for &mut Fake {
        fn len(&self) -> u32 {
            self.bytes.len() as u32
        }

        fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError> {
            if self.dead {
                return Err(RegionError::Refused);
            }
            let from = offset as usize;
            into.copy_from_slice(&self.bytes[from..from + into.len()]);
            Ok(())
        }

        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError> {
            if self.dead {
                return Err(RegionError::Refused);
            }
            assert!(offset.is_multiple_of(4), "unaligned flash write");
            assert!(bytes.len().is_multiple_of(4), "unaligned write length");
            let from = offset as usize;
            self.bytes[from..from + bytes.len()].copy_from_slice(bytes);
            self.stats.borrow_mut().writes += 1;
            Ok(())
        }

        fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError> {
            if self.dead {
                return Err(RegionError::Refused);
            }
            assert!(offset.is_multiple_of(METADATA_BYTES));
            assert!(bytes.is_multiple_of(METADATA_BYTES));
            let from = offset as usize;
            self.bytes[from..from + bytes as usize].fill(0xFF);
            self.stats.borrow_mut().erases += 1;
            Ok(())
        }
    }

    #[test]
    fn a_finished_recording_lists_plays_frames_and_downloads_payload() {
        let mut fake = Fake::slots(2);
        let (mut store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Blank);
        assert_eq!(store.start().unwrap(), 0);
        store.append(&[1, 2, 3], 20).unwrap();
        store.append(&[4, 5], 20).unwrap();
        let recording = store.stop().unwrap().expect("a recording");
        assert_eq!((recording.id, recording.ms, recording.bytes), (0, 40, 12));
        assert_eq!(store.recordings(), vec![recording]);

        let mut frame = [0u8; MAX_FRAME_BYTES];
        let (next, len) = store.read_frame(0, 0, &mut frame).unwrap().unwrap();
        assert_eq!((next, &frame[..len]), (8, &[1u8, 2, 3][..]));
        let (next, len) = store.read_frame(0, next, &mut frame).unwrap().unwrap();
        assert_eq!((next, &frame[..len]), (12, &[4u8, 5][..]));
        assert!(store.read_frame(0, next, &mut frame).unwrap().is_none());

        let mut payload = [0u8; 12];
        assert_eq!(store.read_payload(0, 0, &mut payload).unwrap(), 12);
        assert_eq!(&payload[..8], &[0, 3, 1, 2, 3, 0, 0, 0]);
        assert_eq!(&payload[8..], &[0, 2, 4, 5]);
        assert_eq!(store.read_payload(0, 8, &mut payload).unwrap(), 4);
        assert_eq!(&payload[..4], &[0, 2, 4, 5]);
    }

    #[test]
    fn reopening_keeps_finished_recordings_and_ignores_an_unfinished_slot() {
        let mut fake = Fake::slots(2);
        {
            let (mut store, _) = Store::open(&mut fake);
            store.start().unwrap();
            store.append(&[9, 8, 7], 20).unwrap();
            store.stop().unwrap();
            store.start().unwrap();
            store.append(&[6; 20], 20).unwrap();
        }
        let (mut store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.recordings().len(), 1);
        assert_eq!(store.recordings()[0].id, 0);
        assert_eq!(store.start().unwrap(), 1, "the unfinished slot is reused");
        store.append(&[1], 20).unwrap();
        store.stop().unwrap();
        assert_eq!(store.recordings().len(), 2);
    }

    #[test]
    fn the_ring_overwrites_the_oldest_recording() {
        let mut fake = Fake::slots(2);
        let (mut store, _) = Store::open(&mut fake);
        for sequence in 0..3u8 {
            store.start().unwrap();
            store.append(&[sequence + 1], 20).unwrap();
            store.stop().unwrap();
        }
        let list = store.recordings();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, 0, "newest recording comes first");
        assert_eq!(list[1].id, 1);
    }

    #[test]
    fn deleting_a_recording_erases_only_its_metadata_sector() {
        let mut fake = Fake::slots(2);
        let stats = fake.stats();
        let (mut store, _) = Store::open(&mut fake);
        store.start().unwrap();
        store.append(&[1, 2], 20).unwrap();
        store.stop().unwrap();
        let (writes, erases) = {
            let stats = stats.borrow();
            (stats.writes, stats.erases)
        };
        assert_eq!(store.delete(0), Ok(true));
        assert_eq!(store.delete(0), Ok(false));
        assert_eq!(store.delete(9), Ok(false));
        assert!(store.recording(0).is_none());
        let stats = stats.borrow();
        assert_eq!(stats.writes, writes, "delete must not write");
        assert_eq!(stats.erases, erases + 1);
    }

    #[test]
    fn a_zero_frame_take_is_discarded_and_frame_batches_flush_before_stop() {
        let mut fake = Fake::slots(1);
        let stats = fake.stats();
        let (mut store, _) = Store::open(&mut fake);
        store.start().unwrap();
        assert_eq!(store.stop().unwrap(), None);
        assert!(store.recordings().is_empty());

        store.start().unwrap();
        for _ in 0..100 {
            store.append(&[7; 120], 20).unwrap();
        }
        assert_eq!(store.stop().unwrap().unwrap().bytes, 12_400);
        let stats = stats.borrow();
        assert!(stats.writes > 1, "staging must flush in batches");
        assert!(
            stats.writes < 100,
            "a frame must not be its own flash write"
        );
    }

    #[test]
    fn a_full_slot_refuses_more_frames_and_invalid_frames_do_not_append() {
        let mut fake = Fake::slots(1);
        let (mut store, _) = Store::open(&mut fake);
        store.start().unwrap();
        assert_eq!(store.append(&[], 20), Err(RecordError::InvalidFrame));
        assert_eq!(
            store.append(&vec![0; MAX_FRAME_BYTES + 1], 20),
            Err(RecordError::InvalidFrame)
        );
        let mut full = false;
        for _ in 0..3_000 {
            match store.append(&vec![0; MAX_FRAME_BYTES], 20) {
                Ok(()) => {}
                Err(RecordError::Full) => {
                    full = true;
                    break;
                }
                Err(error) => panic!("unexpected append refusal: {error:?}"),
            }
        }
        assert!(full);
    }

    struct SendFake {
        bytes: Vec<u8>,
    }

    impl FlashRegion for SendFake {
        fn len(&self) -> u32 {
            self.bytes.len() as u32
        }

        fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError> {
            let from = offset as usize;
            into.copy_from_slice(&self.bytes[from..from + into.len()]);
            Ok(())
        }

        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError> {
            let from = offset as usize;
            self.bytes[from..from + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }

        fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError> {
            let from = offset as usize;
            self.bytes[from..from + bytes as usize].fill(0xFF);
            Ok(())
        }
    }

    #[test]
    fn the_store_runs_behind_a_send_trait_object() {
        let fake = SendFake {
            bytes: vec![0xFF; SLOT_BYTES as usize],
        };
        let (store, _) = Store::open(fake);
        let mut boxed: alloc::boxed::Box<dyn Recordings> = alloc::boxed::Box::new(store);
        assert_eq!(boxed.slots(), 1);
        assert_eq!(boxed.start().unwrap(), 0);
        boxed.append(&[1, 2, 3], 20).unwrap();
        assert_eq!(boxed.stop().unwrap().unwrap().ms, 20);
        assert_eq!(boxed.recordings().len(), 1);
        assert!(boxed.delete(0).unwrap());
        assert!(boxed.recordings().is_empty());
    }

    #[test]
    fn refused_flash_reads_report_unreadable_and_never_panic() {
        let mut fake = Fake::slots(1);
        {
            let (mut store, _) = Store::open(&mut fake);
            store.start().unwrap();
            store.append(&[1], 20).unwrap();
            store.stop().unwrap();
        }
        fake.dead = true;
        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Unreadable(RegionError::Refused));
        assert!(store.recordings().is_empty());
    }
}
