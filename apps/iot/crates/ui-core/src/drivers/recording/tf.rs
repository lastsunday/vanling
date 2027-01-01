//! TF-card recording store: one VLR1 container file per slot under `recordings/`.
//! Takes end at card capacity; full slots or a full card refuse writes without deleting
//! older recordings.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{
    FRAME_ALIGN, FRAME_HEAD_BYTES, MAX_FRAME_BYTES, META_BYTES, Meta, RecordError, Recording,
    Recordings, STAGE_BYTES, STATE_ACTIVE, STATE_READY, encode_frame, frame_bytes,
};
use crate::drivers::storage::{Storage, StorageError};

/// Matches the eight recording slots the state snapshot and Audio page carry.
pub const TF_SLOTS: usize = 8;
const DIR: &str = "recordings";
const HEADER_BYTES: u32 = META_BYTES as u32;
const MAX_PAYLOAD_BYTES: u32 = u32::MAX - HEADER_BYTES;

fn slot_path(slot: usize) -> String {
    format!("{DIR}/recording-{slot}.vlr")
}

fn parse_slot(name: &str) -> Option<usize> {
    let digits = name.strip_prefix("recording-")?.strip_suffix(".vlr")?;
    if digits.len() != 1 {
        return None;
    }
    let slot = usize::from(digits.as_bytes()[0].checked_sub(b'0')?);
    (slot < TF_SLOTS).then_some(slot)
}

struct Active {
    slot: usize,
    id: u8,
    sequence: u32,
    frames: u32,
    ms: u32,
    used: u32,
    committed_frames: u32,
    committed_ms: u32,
    committed_bytes: u32,
    staged: Vec<u8>,
}

impl Active {
    fn reset_to_committed(&mut self) {
        self.staged.clear();
        self.frames = self.committed_frames;
        self.ms = self.committed_ms;
        self.used = self.committed_bytes;
    }
}

/// Saved recordings on a mounted filesystem, addressed through [`Storage`].
pub struct TfStore<S> {
    storage: S,
    slots: [Option<Recording>; TF_SLOTS],
    active: Option<Active>,
    next_sequence: u32,
}

impl<S: Storage> TfStore<S> {
    pub fn open(mut storage: S) -> Result<Self, StorageError> {
        let entries = match storage.list(DIR) {
            Ok(entries) => entries,
            Err(StorageError::NotFound) => Vec::new(),
            Err(error) => return Err(error),
        };
        let mut slots = [None; TF_SLOTS];
        let mut newest = 0u32;
        for entry in entries {
            if entry.is_dir {
                continue;
            }
            let Some(slot) = parse_slot(&entry.name) else {
                continue;
            };
            if entry.size < u64::from(HEADER_BYTES) {
                continue;
            }
            let mut bytes = [0u8; META_BYTES];
            let path = slot_path(slot);
            match storage.read(&path, 0, &mut bytes) {
                Ok(META_BYTES) => {}
                Ok(_) | Err(StorageError::NotFound) => continue,
                Err(StorageError::Unavailable) => return Err(StorageError::Unavailable),
                Err(_) => continue,
            }
            let Some(meta) = Meta::decode(&bytes) else {
                continue;
            };
            if meta.id != slot as u8 {
                continue;
            }
            newest = newest.max(meta.sequence);
            if meta.state != STATE_READY || meta.bytes > MAX_PAYLOAD_BYTES {
                continue;
            }
            if entry.size < u64::from(HEADER_BYTES) + u64::from(meta.bytes) {
                continue;
            }
            slots[slot] = Some(Recording {
                id: slot as u8,
                ms: meta.ms,
                bytes: meta.bytes,
                frames: meta.frames,
                sequence: meta.sequence,
            });
        }
        Ok(Self {
            storage,
            slots,
            active: None,
            next_sequence: newest.wrapping_add(1),
        })
    }

    pub fn into_storage(self) -> S {
        self.storage
    }

    pub fn slots(&self) -> usize {
        TF_SLOTS
    }

    pub fn is_recording(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_id(&self) -> Option<u8> {
        self.active.as_ref().map(|active| active.id)
    }

    pub fn active_path(&self) -> Option<String> {
        self.active.as_ref().map(|active| slot_path(active.slot))
    }

    pub fn recordings(&self) -> Vec<Recording> {
        let mut out: Vec<_> = self.slots.iter().filter_map(|slot| *slot).collect();
        out.sort_by_key(|recording| core::cmp::Reverse(recording.sequence));
        out
    }

    pub fn recording(&self, id: u8) -> Option<Recording> {
        self.slots.get(usize::from(id)).copied().flatten()
    }

    pub fn start(&mut self) -> Result<u8, RecordError> {
        if self.active.is_some() {
            return Err(RecordError::Busy);
        }
        let slot = self
            .slots
            .iter()
            .position(|slot| slot.is_none())
            .ok_or(RecordError::Full)?;
        match self.storage.mkdir(DIR) {
            Ok(()) | Err(StorageError::AlreadyExists) => {}
            Err(error) => return Err(error.into()),
        }
        let path = slot_path(slot);
        match self.storage.remove(&path) {
            Ok(()) | Err(StorageError::NotFound) => {}
            Err(error) => return Err(error.into()),
        }
        let sequence = self.next_sequence;
        self.next_sequence = sequence.wrapping_add(1);
        let meta = Meta {
            state: STATE_ACTIVE,
            id: slot as u8,
            sequence,
            frames: 0,
            ms: 0,
            bytes: 0,
        };
        if let Err(error) = write_header(&mut self.storage, &path, &meta) {
            let _ = self.storage.remove(&path);
            return Err(error.into());
        }
        self.active = Some(Active {
            slot,
            id: slot as u8,
            sequence,
            frames: 0,
            ms: 0,
            used: 0,
            committed_frames: 0,
            committed_ms: 0,
            committed_bytes: 0,
            staged: Vec::new(),
        });
        Ok(slot as u8)
    }

    pub fn append(&mut self, opus: &[u8], frame_ms: u32) -> Result<(), RecordError> {
        let Some(active) = self.active.as_mut() else {
            return Err(RecordError::NotFound);
        };
        if opus.is_empty() || opus.len() > MAX_FRAME_BYTES {
            return Err(RecordError::InvalidFrame);
        }
        let aligned = frame_bytes(opus.len()) as u32;
        if active.used > MAX_PAYLOAD_BYTES - aligned {
            return Err(RecordError::Full);
        }
        if active.staged.len() + aligned as usize > STAGE_BYTES {
            let Self {
                storage, active, ..
            } = self;
            let active = active.as_mut().expect("checked above");
            flush(storage, active)?;
        }
        let active = self.active.as_mut().expect("checked above");
        let mut frame = [0u8; MAX_FRAME_BYTES + FRAME_HEAD_BYTES + FRAME_ALIGN];
        encode_frame(&mut frame, opus);
        active.staged.extend_from_slice(&frame[..aligned as usize]);
        active.used += aligned;
        active.frames += 1;
        active.ms = active.ms.saturating_add(frame_ms);
        Ok(())
    }

    pub fn stop(&mut self) -> Result<Option<Recording>, RecordError> {
        let Some(mut active) = self.active.take() else {
            return Ok(None);
        };
        let flush_result = if active.staged.is_empty() {
            Ok(())
        } else {
            flush(&mut self.storage, &mut active)
        };
        let path = slot_path(active.slot);
        if active.committed_frames == 0 {
            match self.storage.remove(&path) {
                Ok(()) | Err(StorageError::NotFound) => {}
                Err(error) => return Err(error.into()),
            }
            return match flush_result {
                Ok(()) => Ok(None),
                Err(error) => Err(error),
            };
        }
        let meta = Meta {
            state: STATE_READY,
            id: active.id,
            sequence: active.sequence,
            frames: active.committed_frames,
            ms: active.committed_ms,
            bytes: active.committed_bytes,
        };
        if let Err(error) = write_header(&mut self.storage, &path, &meta) {
            return Err(error.into());
        }
        let recording = Recording {
            id: active.id,
            ms: active.committed_ms,
            bytes: active.committed_bytes,
            frames: active.committed_frames,
            sequence: active.sequence,
        };
        self.slots[active.slot] = Some(recording);
        // A failed final flush still leaves the already-committed prefix as the take.
        match flush_result {
            Ok(()) => Ok(Some(recording)),
            Err(error) => Err(error),
        }
    }

    pub fn delete(&mut self, id: u8) -> Result<bool, RecordError> {
        if self.active.as_ref().is_some_and(|active| active.id == id) {
            return Err(RecordError::Busy);
        }
        let slot = usize::from(id);
        if slot >= TF_SLOTS || self.slots[slot].is_none() {
            return Ok(false);
        }
        match self.storage.remove(&slot_path(slot)) {
            Ok(()) => {
                self.slots[slot] = None;
                Ok(true)
            }
            Err(StorageError::NotFound) => {
                self.slots[slot] = None;
                Ok(false)
            }
            Err(error) => Err(error.into()),
        }
    }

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
        let at = u64::from(HEADER_BYTES) + u64::from(offset);
        self.storage
            .read(&slot_path(usize::from(id)), at, &mut into[..len])
            .map_err(Into::into)
    }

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
        let remaining = (recording.bytes - offset) as usize;
        if remaining < FRAME_HEAD_BYTES {
            return Err(RecordError::InvalidFrame);
        }
        let want = remaining.min(FRAME_HEAD_BYTES + MAX_FRAME_BYTES);
        let mut buffer = [0u8; FRAME_HEAD_BYTES + MAX_FRAME_BYTES];
        let at = u64::from(HEADER_BYTES) + u64::from(offset);
        let got = self
            .storage
            .read(&slot_path(usize::from(id)), at, &mut buffer[..want])
            .map_err(RecordError::from)?;
        if got < FRAME_HEAD_BYTES {
            return Err(RecordError::InvalidFrame);
        }
        let len = usize::from(u16::from_be_bytes([buffer[0], buffer[1]]));
        let aligned = frame_bytes(len);
        if len == 0
            || len > MAX_FRAME_BYTES
            || len > out.len()
            || aligned > remaining
            || got < FRAME_HEAD_BYTES + len
        {
            return Err(RecordError::InvalidFrame);
        }
        out[..len].copy_from_slice(&buffer[FRAME_HEAD_BYTES..FRAME_HEAD_BYTES + len]);
        Ok(Some((offset + aligned as u32, len)))
    }
}

fn write_header(storage: &mut impl Storage, path: &str, meta: &Meta) -> Result<(), StorageError> {
    let written = storage.write(path, 0, &meta.encode())?;
    if written != META_BYTES {
        return Err(StorageError::Io);
    }
    Ok(())
}

fn flush(storage: &mut impl Storage, active: &mut Active) -> Result<(), RecordError> {
    if active.staged.is_empty() {
        return Ok(());
    }
    let path = slot_path(active.slot);
    let expected = u64::from(HEADER_BYTES) + u64::from(active.used);
    match storage.append(&path, &active.staged) {
        Ok(length) if length == expected => {
            active.staged.clear();
            active.committed_bytes = active.used;
            active.committed_frames = active.frames;
            active.committed_ms = active.ms;
            Ok(())
        }
        Ok(_) => {
            active.reset_to_committed();
            Err(RecordError::Storage(StorageError::Io))
        }
        Err(error) => {
            active.reset_to_committed();
            Err(error.into())
        }
    }
}

impl<S: Storage> Recordings for TfStore<S> {
    fn slots(&self) -> usize {
        self.slots()
    }

    fn is_recording(&self) -> bool {
        self.is_recording()
    }

    fn active_id(&self) -> Option<u8> {
        self.active_id()
    }

    fn active_path(&self) -> Option<String> {
        self.active_path()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::storage::MemoryStorage;

    fn framed(frames: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        for frame in frames {
            let mut encoded = [0u8; MAX_FRAME_BYTES + FRAME_HEAD_BYTES + FRAME_ALIGN];
            encode_frame(&mut encoded, frame);
            out.extend_from_slice(&encoded[..frame_bytes(frame.len())]);
        }
        out
    }

    #[test]
    fn tf_recordings_survive_reopen_and_decode_frames() {
        let mut store = TfStore::open(MemoryStorage::new(1024 * 1024)).unwrap();
        assert_eq!(store.slots(), TF_SLOTS);
        assert!(store.recordings().is_empty());

        let id = store.start().unwrap();
        assert_eq!(id, 0);
        assert_eq!(store.active_id(), Some(0));
        assert_eq!(store.start(), Err(RecordError::Busy));

        let long = vec![0x33u8; 1_000];
        let mut frames: Vec<Vec<u8>> = (0..50).map(|i| vec![i as u8; 100]).collect();
        frames.push(long.clone());
        for frame in &frames {
            store.append(frame, 20).unwrap();
        }
        let recording = store.stop().unwrap().unwrap();
        let payload = framed(&frames.iter().map(Vec::as_slice).collect::<Vec<_>>());
        assert_eq!(recording.id, 0);
        assert_eq!(recording.frames, frames.len() as u32);
        assert_eq!(recording.ms, 20 * frames.len() as u32);
        assert_eq!(recording.bytes, payload.len() as u32);
        assert!(!store.is_recording());

        let mut buffer = vec![0u8; 1_000];
        let mut offset = 0;
        for (index, frame) in frames.iter().enumerate() {
            let (next, len) = store.read_frame(0, offset, &mut buffer).unwrap().unwrap();
            assert_eq!(&buffer[..len], frame.as_slice(), "frame {index}");
            offset = next;
        }
        assert_eq!(store.read_frame(0, offset, &mut buffer), Ok(None));

        let mut payload_read = vec![0u8; payload.len()];
        let mut loaded = 0;
        while loaded < payload_read.len() {
            let got = store
                .read_payload(0, loaded as u32, &mut payload_read[loaded..])
                .unwrap();
            assert!(got > 0);
            loaded += got;
        }
        assert_eq!(payload_read, payload);
        assert_eq!(store.read_payload(0, recording.bytes, &mut buffer), Ok(0));

        let storage = store.storage;
        let mut reopened = TfStore::open(storage).unwrap();
        assert_eq!(reopened.recordings(), vec![recording]);
        let mut check = [0u8; 128];
        let (next, len) = reopened
            .read_frame(0, 0, &mut check)
            .unwrap()
            .expect("frame 0 after reopen");
        assert_eq!(&check[..len], frames[0].as_slice());
        assert_eq!(next, frame_bytes(len) as u32);
    }

    #[test]
    fn tf_full_slots_refuse_start_without_overwriting_or_deleting_files() {
        let mut store = TfStore::open(MemoryStorage::new(1024 * 1024)).unwrap();
        store.storage.mkdir(DIR).unwrap();
        store
            .storage
            .write("recordings/notes.txt", 0, b"user file")
            .unwrap();
        for index in 0..TF_SLOTS {
            let id = store.start().unwrap();
            assert_eq!(usize::from(id), index);
            store.append(&[0x40 + index as u8; 64], 20).unwrap();
            store.stop().unwrap().unwrap();
        }
        let before = store.recordings();
        assert_eq!(before.len(), TF_SLOTS);
        assert_eq!(store.start(), Err(RecordError::Full));
        assert_eq!(store.recordings(), before);
        assert_eq!(store.storage.stat("recordings/notes.txt").unwrap().size, 9);

        assert_eq!(store.delete(3), Ok(true));
        assert_eq!(store.delete(3), Ok(false));
        let id = store.start().unwrap();
        assert_eq!(id, 3);
        assert_eq!(store.delete(3), Err(RecordError::Busy));
        assert_eq!(store.stop(), Ok(None));
        assert_eq!(
            store
                .storage
                .stat("recordings/recording-3.vlr")
                .unwrap_err(),
            StorageError::NotFound
        );
        assert_eq!(store.storage.stat("recordings/notes.txt").unwrap().size, 9);
        assert_eq!(store.recordings().len(), TF_SLOTS - 1);
    }

    #[test]
    fn tf_unfinished_or_corrupt_files_are_ignored_and_reused() {
        let mut store = TfStore::open(MemoryStorage::new(64 * 1024)).unwrap();
        assert_eq!(store.start(), Ok(0));
        assert_eq!(store.append(&[], 20), Err(RecordError::InvalidFrame));
        assert_eq!(
            store.append(&[0u8; MAX_FRAME_BYTES + 1], 20),
            Err(RecordError::InvalidFrame)
        );
        store.append(&[1u8; 32], 20).unwrap();
        let storage = store.storage;
        let mut reopened = TfStore::open(storage).unwrap();
        assert!(reopened.recordings().is_empty());
        reopened
            .storage
            .write("recordings/recording-2.vlr", 0, b"broken metadata")
            .unwrap();
        let mut reopened = TfStore::open(reopened.storage).unwrap();
        assert!(reopened.recordings().is_empty());
        assert_eq!(reopened.start(), Ok(0));
        assert_eq!(
            reopened
                .storage
                .stat("recordings/recording-2.vlr")
                .unwrap()
                .size,
            15
        );
        reopened.append(&[2u8; 32], 20).unwrap();
        assert_eq!(reopened.stop().unwrap().unwrap().frames, 1);
    }

    #[test]
    fn tf_full_card_stops_with_committed_prefix_and_keeps_older_recordings() {
        let mut store = TfStore::open(MemoryStorage::new(6_000)).unwrap();
        store.start().unwrap();
        store.append(&[7u8; 5], 20).unwrap();
        store.stop().unwrap().unwrap();

        let id = store.start().unwrap();
        let frame = [0x5au8; 1_200];
        let aligned = frame_bytes(frame.len());
        // The first 4 KB batch fits; the next one hits the medium's byte budget.
        let mut accepted = 0;
        loop {
            match store.append(&frame, 20) {
                Ok(()) => accepted += 1,
                Err(error) => {
                    assert_eq!(error, RecordError::Full);
                    break;
                }
            }
        }
        assert_eq!(accepted, 6);
        let recording = store.stop().unwrap().unwrap();
        assert_eq!(recording.id, id);
        assert_eq!(recording.frames, 3);
        assert_eq!(recording.bytes, (3 * aligned) as u32);
        assert_eq!(recording.ms, 60);
        assert_eq!(store.recordings().len(), 2);
        assert_eq!(store.recording(0).unwrap().frames, 1);
    }

    #[test]
    fn tf_failed_final_flush_reports_full_and_keeps_the_committed_prefix() {
        let mut store = TfStore::open(MemoryStorage::new(5_000)).unwrap();
        let id = store.start().unwrap();
        let frame = [0x5au8; 1_200];
        for _ in 0..6 {
            store.append(&frame, 20).unwrap();
        }
        assert_eq!(store.stop(), Err(RecordError::Full));
        let recording = store.recording(id).expect("the committed prefix is kept");
        assert_eq!(recording.frames, 3);
        assert_eq!(recording.bytes, 3 * frame_bytes(frame.len()) as u32);
        assert_eq!(recording.ms, 60);
    }
}
