#![cfg_attr(not(feature = "wifi"), allow(dead_code))]

//! One shared handle to the saved-recording store. The codec writes frames from the
//! coordinator while the page lists, downloads and plays them from the network task, so every
//! call crosses one spin lock around the single owner; SDMMC needs interrupts enabled.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use iot_core::drivers::recording::{RecordError, Recording, Recordings, TfStore};

use crate::runtime::feature::storage::{SharedStorage, SpinCell};

/// Downloaded recording chunks: `[lane, version, id, total u32 BE, offset u32 BE, payload]`.
pub const LANE_RECORDING: u8 = 0x16;
pub const RECORDING_VERSION: u8 = 1;
pub const RECORDING_HEADER: usize = 11;
pub const RECORDING_CHUNK_BYTES: usize = 1_024;

/// Writes the fixed download header for one chunk of a saved recording.
pub fn recording_header(out: &mut [u8], id: u8, total: u32, offset: u32) {
    out[0] = LANE_RECORDING;
    out[1] = RECORDING_VERSION;
    out[2] = id;
    out[3..7].copy_from_slice(&total.to_be_bytes());
    out[7..11].copy_from_slice(&offset.to_be_bytes());
}

/// Picks the TF-card store when the card mounts, otherwise falls back to the flash partition.
pub fn open_hub(
    storage: SharedStorage,
    flash: Option<Box<dyn Recordings>>,
) -> Option<&'static RecordingHub> {
    match TfStore::open(storage) {
        Ok(store) => {
            let count = store.recordings().len();
            log::info!(
                "[REC] {count} saved recording{} on the TF card",
                if count == 1 { "" } else { "s" }
            );
            Some(RecordingHub::shared(Box::new(store)))
        }
        Err(error) => {
            if flash.is_some() {
                log::warn!("[REC] TF card unavailable ({error:?}); using the flash recordings");
            } else {
                log::warn!("[REC] no recording store: TF card unavailable ({error:?})");
            }
            flash.map(RecordingHub::shared)
        }
    }
}

pub struct RecordingHub {
    store: SpinCell<Box<dyn Recordings>>,
}

impl RecordingHub {
    pub fn new(store: Box<dyn Recordings>) -> Self {
        Self {
            store: SpinCell::new(store),
        }
    }

    pub fn shared(store: Box<dyn Recordings>) -> &'static Self {
        Box::leak(Box::new(Self::new(store)))
    }

    pub fn slots(&self) -> usize {
        self.store.with(|store| store.slots())
    }

    pub fn is_recording(&self) -> bool {
        self.store.with(|store| store.is_recording())
    }

    pub fn active_id(&self) -> Option<u8> {
        self.store.with(|store| store.active_id())
    }

    /// File path a TF recording is writing, so file management can refuse to remove it.
    pub fn active_path(&self) -> Option<String> {
        self.store.with(|store| store.active_path())
    }

    pub fn recordings(&self) -> Vec<Recording> {
        self.store.with(|store| store.recordings())
    }

    pub fn recording(&self, id: u8) -> Option<Recording> {
        self.store.with(|store| store.recording(id))
    }

    pub fn start(&self) -> Result<u8, RecordError> {
        self.store.with(|store| store.start())
    }

    pub fn append(&self, opus: &[u8], frame_ms: u32) -> Result<(), RecordError> {
        self.store.with(|store| store.append(opus, frame_ms))
    }

    pub fn stop(&self) -> Result<Option<Recording>, RecordError> {
        self.store.with(|store| store.stop())
    }

    pub fn delete(&self, id: u8) -> Result<bool, RecordError> {
        self.store.with(|store| store.delete(id))
    }

    pub fn read_payload(&self, id: u8, offset: u32, into: &mut [u8]) -> Result<usize, RecordError> {
        self.store
            .with(|store| store.read_payload(id, offset, into))
    }

    pub fn read_frame(
        &self,
        id: u8,
        offset: u32,
        out: &mut [u8],
    ) -> Result<Option<(u32, usize)>, RecordError> {
        self.store.with(|store| store.read_frame(id, offset, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        recording: bool,
        id: u8,
    }

    impl Recordings for Fake {
        fn slots(&self) -> usize {
            1
        }
        fn is_recording(&self) -> bool {
            self.recording
        }
        fn active_id(&self) -> Option<u8> {
            self.recording.then_some(self.id)
        }
        fn recordings(&self) -> Vec<Recording> {
            Vec::new()
        }
        fn recording(&self, _id: u8) -> Option<Recording> {
            None
        }
        fn start(&mut self) -> Result<u8, RecordError> {
            self.recording = true;
            Ok(self.id)
        }
        fn append(&mut self, _opus: &[u8], _frame_ms: u32) -> Result<(), RecordError> {
            if self.recording {
                Ok(())
            } else {
                Err(RecordError::NotFound)
            }
        }
        fn stop(&mut self) -> Result<Option<Recording>, RecordError> {
            self.recording = false;
            Ok(None)
        }
        fn delete(&mut self, _id: u8) -> Result<bool, RecordError> {
            Ok(false)
        }
        fn read_payload(
            &mut self,
            _id: u8,
            _offset: u32,
            _into: &mut [u8],
        ) -> Result<usize, RecordError> {
            Ok(0)
        }
        fn read_frame(
            &mut self,
            _id: u8,
            _offset: u32,
            _out: &mut [u8],
        ) -> Result<Option<(u32, usize)>, RecordError> {
            Ok(None)
        }
    }

    #[test]
    fn a_recording_chunk_header_carries_lane_version_id_total_and_offset() {
        let mut header = [0u8; RECORDING_HEADER];
        recording_header(&mut header, 7, 0x0102_0304, 0x0000_1000);
        assert_eq!(header, [0x16, 1, 7, 1, 2, 3, 4, 0, 0, 0x10, 0]);
        let mut end = [0u8; RECORDING_HEADER];
        recording_header(&mut end, 7, 1_250, 1_250);
        assert_eq!(&end[3..7], &1_250u32.to_be_bytes());
        assert_eq!(&end[7..11], &1_250u32.to_be_bytes());
    }

    #[test]
    fn the_hub_shares_one_store_across_critical_sections() {
        let hub = RecordingHub::new(Box::new(Fake {
            recording: false,
            id: 3,
        }));
        assert!(!hub.is_recording());
        assert_eq!(hub.start().unwrap(), 3);
        assert!(hub.is_recording());
        assert_eq!(hub.active_id(), Some(3));
        assert_eq!(hub.append(&[1], 20), Ok(()));
        assert_eq!(hub.stop(), Ok(None));
        assert!(!hub.is_recording());
    }

    #[test]
    fn open_hub_prefers_the_tf_store_and_falls_back_to_flash() {
        use crate::runtime::feature::storage::SharedStorage;
        use iot_core::drivers::storage::{MemoryStorage, NoStorage};

        let tf = open_hub(
            SharedStorage::new(Box::new(MemoryStorage::new(1024 * 1024))),
            Some(Box::new(Fake {
                recording: false,
                id: 3,
            })),
        )
        .expect("a working storage opens the TF store");
        assert_eq!(tf.slots(), 8);
        assert_eq!(tf.start(), Ok(0));

        let flash = open_hub(
            SharedStorage::new(Box::new(NoStorage)),
            Some(Box::new(Fake {
                recording: false,
                id: 3,
            })),
        )
        .expect("an unavailable card falls back to flash");
        assert_eq!(flash.slots(), 1);
        assert_eq!(flash.start(), Ok(3));

        assert!(open_hub(SharedStorage::new(Box::new(NoStorage)), None).is_none());
    }
}
