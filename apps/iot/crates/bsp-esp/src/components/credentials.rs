//! The saved networks, as this board's flash holds them.

use esp_bootloader_esp_idf::partitions::{PARTITION_TABLE_MAX_LEN, read_partition_table};
use esp_hal::Blocking;
use esp_hal::flash::{Config as FlashConfig, Error as FlashError, Flash};
use esp_hal::peripherals::FLASH;
use iot_core::drivers::credentials::{FlashRegion, Opened, RegionError, Store};

const PARTITION_LABEL: &str = "creds";

/// One word-aligned staging chunk; the ROM reads and writes whole words only.
const CHUNK_BYTES: usize = 64;

/// The store over this board's credential partition.
pub type CredentialStore = Store<CredentialRegion<'static>>;

/// One partition of flash, addressed from its own start.
pub struct CredentialRegion<'d> {
    flash: Flash<'d, Blocking>,
    base: u32,
    len: u32,
}

/// Read the partition table and open the store in the partition it names.
pub fn load(flash: FLASH<'static>) -> Option<CredentialStore> {
    let mut flash = match Flash::new(flash, FlashConfig::default()) {
        Ok(flash) => flash,
        Err(error) => {
            log::error!("[CREDS] this part's flash would not identify: {error:?}");
            return None;
        }
    };
    let mut table = [0u8; PARTITION_TABLE_MAX_LEN];
    let entry = match read_partition_table(&mut flash, &mut table) {
        Ok(table) => table
            .iter()
            .find(|entry| entry.label_as_str() == PARTITION_LABEL)
            .map(|entry| (entry.offset(), entry.len())),
        Err(error) => {
            log::error!("[CREDS] this part's partition table would not read: {error:?}");
            None
        }
    };
    let Some((base, len)) = entry else {
        log::warn!(
            "[CREDS] this board's table has no `{PARTITION_LABEL}` partition, so no network \
             will be kept"
        );
        return None;
    };

    let (store, opened) = Store::open(CredentialRegion { flash, base, len });
    match opened {
        Opened::Loaded => {
            let count = store.networks().len();
            log::info!(
                "[CREDS] {count} saved network{} on this device",
                if count == 1 { "" } else { "s" }
            );
        }
        Opened::Blank => log::info!("[CREDS] no network saved on this device yet"),
        Opened::Unreadable(error) => log::warn!(
            "[CREDS] the saved networks would not read ({error:?}), so nothing will be kept"
        ),
    }
    Some(store)
}

impl FlashRegion for CredentialRegion<'_> {
    fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError> {
        let mut at = self.address(offset, into.len() as u32)?;
        if !offset.is_multiple_of(4) {
            return Err(RegionError::Misaligned);
        }
        let mut words = [0u32; CHUNK_BYTES / 4];
        for chunk in into.chunks_mut(CHUNK_BYTES) {
            let words = &mut words[..chunk.len().div_ceil(4)];
            self.flash.read(at, words).map_err(refusal)?;
            for (to, word) in chunk.chunks_mut(4).zip(words.iter()) {
                to.copy_from_slice(&word.to_le_bytes()[..to.len()]);
            }
            at += (words.len() * 4) as u32;
        }
        Ok(())
    }

    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError> {
        let at = self.address(offset, bytes.len() as u32)?;
        if !offset.is_multiple_of(4) {
            return Err(RegionError::Misaligned);
        }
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
            unsafe { self.flash.write(at + written as u32, words) }.map_err(refusal)?;
            written = end;
        }
        Ok(())
    }

    fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError> {
        let at = self.address(offset, bytes)?;
        // SAFETY: the range is this data partition, erased a sector at a time by the store, and
        // no part of it is mapped as code or read-only data.
        unsafe { self.flash.erase(at, at + bytes) }.map_err(refusal)
    }
}

impl CredentialRegion<'_> {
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
