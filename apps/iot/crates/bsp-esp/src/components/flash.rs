//! One owner of the part's flash, split into the data partitions the board names.

use alloc::boxed::Box;
use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use esp_bootloader_esp_idf::partitions::{PARTITION_TABLE_MAX_LEN, read_partition_table};
use esp_hal::Blocking;
use esp_hal::flash::{Config as FlashConfig, Error as FlashError, Flash};
use esp_hal::peripherals::FLASH;
use iot_core::drivers::credentials::{FlashRegion, RegionError};

const PARTITION_LABELS: [&str; 2] = ["creds", "recordings"];
const CHUNK_BYTES: usize = 64;

type SharedFlash = Mutex<CriticalSectionRawMutex, RefCell<Flash<'static, Blocking>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partition {
    offset: u32,
    len: u32,
}

/// The flash handle and the data partitions this firmware writes.
pub struct FlashLayout {
    flash: &'static SharedFlash,
    partitions: [Option<Partition>; PARTITION_LABELS.len()],
}

impl FlashLayout {
    pub fn open(flash: FLASH<'static>) -> Option<Self> {
        let flash = match Flash::new(flash, FlashConfig::default()) {
            Ok(flash) => Box::leak(Box::new(Mutex::new(RefCell::new(flash)))),
            Err(error) => {
                log::error!("[FLASH] this part's flash would not identify: {error:?}");
                return None;
            }
        };
        let partitions = flash.lock(|cell| {
            let mut flash = cell.borrow_mut();
            let mut table = [0u8; PARTITION_TABLE_MAX_LEN];
            match read_partition_table(&mut flash, &mut table) {
                Ok(entries) => {
                    let mut partitions = [None; PARTITION_LABELS.len()];
                    for entry in entries.iter() {
                        let label = entry.label_as_str();
                        if let Some(index) =
                            PARTITION_LABELS.iter().position(|known| *known == label)
                        {
                            partitions[index] = Some(Partition {
                                offset: entry.offset(),
                                len: entry.len(),
                            });
                        }
                    }
                    Some(partitions)
                }
                Err(error) => {
                    log::error!("[FLASH] this part's partition table would not read: {error:?}");
                    None
                }
            }
        })?;
        Some(Self { flash, partitions })
    }

    pub fn creds(&self) -> Option<Partition> {
        self.partitions[0]
    }

    pub fn recordings(&self) -> Option<Partition> {
        self.partitions[1]
    }

    pub fn region(&self, partition: Partition) -> PartitionRegion {
        PartitionRegion {
            flash: self.flash,
            base: partition.offset,
            len: partition.len,
        }
    }
}

/// One data partition addressed from its own start through the shared flash handle.
pub struct PartitionRegion {
    flash: &'static SharedFlash,
    base: u32,
    len: u32,
}

impl FlashRegion for PartitionRegion {
    fn len(&self) -> u32 {
        self.len
    }

    fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError> {
        self.address(offset, into.len() as u32)?;
        if into.is_empty() {
            return Ok(());
        }
        let mut skip = (offset % 4) as usize;
        let mut at = self.base + offset - skip as u32;
        let mut remaining = into.len();
        let mut out_at = 0;
        self.flash.lock(|cell| {
            let mut flash = cell.borrow_mut();
            let mut words = [0u32; CHUNK_BYTES / 4];
            let mut staged = [0u8; CHUNK_BYTES];
            while remaining > 0 {
                let take = remaining.min(CHUNK_BYTES - skip);
                let bytes = (skip + take).next_multiple_of(4);
                let count = bytes.div_ceil(4);
                flash.read(at, &mut words[..count]).map_err(refusal)?;
                for (index, word) in words[..count].iter().enumerate() {
                    staged[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
                }
                into[out_at..out_at + take].copy_from_slice(&staged[skip..skip + take]);
                out_at += take;
                remaining -= take;
                at += bytes as u32;
                skip = 0;
            }
            Ok(())
        })
    }

    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError> {
        let at = self.address(offset, bytes.len() as u32)?;
        if !offset.is_multiple_of(4) {
            return Err(RegionError::Misaligned);
        }
        self.flash.lock(|cell| {
            let mut flash = cell.borrow_mut();
            let mut written = 0;
            let mut words = [0u32; CHUNK_BYTES / 4];
            while written < bytes.len() {
                let end = (written + CHUNK_BYTES).min(bytes.len());
                let words = &mut words[..(end - written).div_ceil(4)];
                for (word, chunk) in words.iter_mut().zip(bytes[written..end].chunks(4)) {
                    let mut padded = [0xFF; 4];
                    padded[..chunk.len()].copy_from_slice(chunk);
                    *word = u32::from_le_bytes(padded);
                }
                // SAFETY: the range is this partition, which the running image does not map; the
                // slot was erased whole by the store, and padding only writes erased bytes.
                unsafe { flash.write(at + written as u32, words) }.map_err(refusal)?;
                written = end;
            }
            Ok(())
        })
    }

    fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError> {
        let at = self.address(offset, bytes)?;
        self.flash.lock(|cell| {
            let mut flash = cell.borrow_mut();
            // SAFETY: the range is this data partition, erased a sector at a time by the store,
            // and no part of it is mapped as code or read-only data.
            unsafe { flash.erase(at, at + bytes) }.map_err(refusal)
        })
    }
}

impl PartitionRegion {
    fn address(&self, offset: u32, bytes: u32) -> Result<u32, RegionError> {
        if offset.checked_add(bytes).is_some_and(|end| end <= self.len) {
            Ok(self.base + offset)
        } else {
            Err(RegionError::OutOfRange)
        }
    }
}

fn refusal(error: FlashError) -> RegionError {
    match error {
        FlashError::NotAligned => RegionError::Misaligned,
        FlashError::OutOfBounds => RegionError::OutOfRange,
        _ => RegionError::Refused,
    }
}
