//! Bounded, chunked reads from shared storage for a media session. The worker never pulls a
//! whole file into RAM and never touches the card from a render tick.

use crate::runtime::feature::storage::SharedStorage;
use crate::shared::model::{FilePath, LocalMediaError};

pub const MEDIA_CHUNK_BYTES: usize = 4 * 1024;

pub struct MediaReader {
    storage: SharedStorage,
    path: FilePath,
    offset: u64,
    buffer: [u8; MEDIA_CHUNK_BYTES],
    start: usize,
    end: usize,
    eof: bool,
}

impl MediaReader {
    pub fn new(storage: SharedStorage, path: FilePath) -> Self {
        Self {
            storage,
            path,
            offset: 0,
            buffer: [0; MEDIA_CHUNK_BYTES],
            start: 0,
            end: 0,
            eof: false,
        }
    }

    pub fn path(&self) -> &str {
        self.path.as_str()
    }

    /// Byte offset of the next unread byte.
    pub fn position(&self) -> u64 {
        self.offset.saturating_sub((self.end - self.start) as u64)
    }

    pub fn buffered(&self) -> &[u8] {
        &self.buffer[self.start..self.end]
    }

    fn refill(&mut self) -> Result<usize, LocalMediaError> {
        if self.eof {
            return Ok(0);
        }
        self.start = 0;
        self.end = 0;
        let read = self
            .storage
            .with_storage(|storage| storage.read(self.path.as_str(), self.offset, &mut self.buffer))
            .map_err(LocalMediaError::from_storage)?;
        if read == 0 {
            self.eof = true;
            return Ok(0);
        }
        self.end = read;
        self.offset += read as u64;
        Ok(read)
    }

    /// Reads at most one bounded block, and no more than `out` can hold.
    pub fn read(&mut self, out: &mut [u8]) -> Result<usize, LocalMediaError> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.start == self.end && self.refill()? == 0 {
            return Ok(0);
        }
        let available = self.end - self.start;
        let count = available.min(out.len());
        out[..count].copy_from_slice(&self.buffer[self.start..self.start + count]);
        self.start += count;
        Ok(count)
    }

    /// Fills `out` unless the file ends first; returns whether it filled the buffer.
    pub fn read_exact(&mut self, out: &mut [u8]) -> Result<bool, LocalMediaError> {
        let mut filled = 0;
        while filled < out.len() {
            let read = self.read(&mut out[filled..])?;
            if read == 0 {
                return Ok(false);
            }
            filled += read;
        }
        Ok(true)
    }

    pub fn read_byte(&mut self) -> Result<Option<u8>, LocalMediaError> {
        let mut byte = [0u8; 1];
        match self.read(&mut byte)? {
            0 => Ok(None),
            _ => Ok(Some(byte[0])),
        }
    }

    pub fn consume(&mut self, count: usize) {
        let taken = count.min(self.end - self.start);
        self.start += taken;
    }

    /// Drops already buffered bytes and seeks to an absolute file offset.
    pub fn seek(&mut self, offset: u64) {
        self.offset = offset;
        self.start = 0;
        self.end = 0;
        self.eof = false;
    }

    pub fn skip(&mut self, mut count: u64) -> Result<u64, LocalMediaError> {
        let mut skipped = 0;
        let mut scratch = [0u8; 64];
        while count > 0 {
            let want = (count as usize).min(scratch.len());
            let read = self.read(&mut scratch[..want])?;
            if read == 0 {
                break;
            }
            skipped += read as u64;
            count -= read as u64;
        }
        Ok(skipped)
    }

    pub fn is_eof(&self) -> bool {
        self.eof && self.start == self.end
    }
}
