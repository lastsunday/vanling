//! Buffered append-only files over [`Storage`].
//!
//! One writer owns one long-lived path: every write goes through the same buffer and file so
//! the card pays one open/close per batch, not per event. Callers still [`flush`](AppendFile::flush)
//! when data must be durable.

use alloc::string::String;
use alloc::vec::Vec;

use super::storage::{Storage, StorageError, parent_and_name, validate_path};

/// Bytes buffered before an append is issued; matches the recording staging batch.
pub const DEFAULT_FLUSH_BYTES: usize = 4 * 1024;

/// A file opened append-only through a fixed buffer; never creates a new path per event.
pub struct AppendFile<S: Storage> {
    storage: S,
    path: String,
    buffer: Vec<u8>,
    flush_bytes: usize,
}

impl<S: Storage> AppendFile<S> {
    /// Opens a writer at `path`, creating missing parent directories first.
    pub fn new(mut storage: S, path: &str, flush_bytes: usize) -> Result<Self, StorageError> {
        validate_path(path)?;
        if path.is_empty() {
            return Err(StorageError::InvalidPath);
        }
        ensure_parent(&mut storage, path)?;
        Ok(Self {
            storage,
            path: String::from(path),
            buffer: Vec::new(),
            flush_bytes: flush_bytes.max(1),
        })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn buffered_bytes(&self) -> usize {
        self.buffer.len()
    }

    /// Buffers `bytes`, flushing first when the batch would overflow. A direct append of an
    /// oversized slice returns its error without buffering; a failed buffered flush keeps the
    /// batch for a retry.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), StorageError> {
        if bytes.is_empty() {
            return Ok(());
        }
        if !self.buffer.is_empty()
            && self.buffer.len().saturating_add(bytes.len()) > self.flush_bytes
        {
            self.flush()?;
        }
        if bytes.len() >= self.flush_bytes {
            return self.storage.append(&self.path, bytes).map(|_| ());
        }
        self.buffer.extend_from_slice(bytes);
        if self.buffer.len() >= self.flush_bytes {
            self.flush()?;
        }
        Ok(())
    }

    /// Appends the buffered batch; on failure the batch stays buffered for a retry.
    pub fn flush(&mut self) -> Result<(), StorageError> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        self.storage.append(&self.path, &self.buffer)?;
        self.buffer.clear();
        Ok(())
    }

    /// Flushes the last batch and returns the wrapped storage.
    pub fn finish(mut self) -> Result<S, StorageError> {
        self.flush()?;
        Ok(self.storage)
    }
}

fn ensure_parent<S: Storage>(storage: &mut S, path: &str) -> Result<(), StorageError> {
    let (parent, _) = parent_and_name(path)?;
    if parent.is_empty() {
        return Ok(());
    }
    let mut end = 0usize;
    for component in parent.split('/') {
        if end == 0 {
            end = component.len();
        } else {
            end += 1 + component.len();
        }
        let prefix = &parent[..end];
        match storage.stat(prefix) {
            Ok(entry) if entry.is_dir => {}
            Ok(_) => return Err(StorageError::NotADirectory),
            Err(StorageError::NotFound) => storage.mkdir(prefix)?,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drivers::storage::MemoryStorage;
    use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};

    #[derive(Clone)]
    struct Shared {
        storage: Arc<Mutex<MemoryStorage>>,
        appends: Arc<AtomicUsize>,
        fail_append: Arc<AtomicBool>,
    }

    impl Shared {
        fn new(capacity: u64) -> Self {
            Self {
                storage: Arc::new(Mutex::new(MemoryStorage::new(capacity))),
                appends: Arc::new(AtomicUsize::new(0)),
                fail_append: Arc::new(AtomicBool::new(false)),
            }
        }

        fn lock(&self) -> MutexGuard<'_, MemoryStorage> {
            self.storage.lock().expect("storage mutex")
        }

        fn read_all(&self, path: &str) -> Vec<u8> {
            let mut storage = self.lock();
            let size = storage.stat(path).expect("stat").size as usize;
            let mut out = vec![0u8; size];
            let got = storage.read(path, 0, &mut out).expect("read");
            out.truncate(got);
            out
        }
    }

    impl Storage for Shared {
        fn list(&mut self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
            self.lock().list(path)
        }

        fn stat(&mut self, path: &str) -> Result<StorageEntry, StorageError> {
            self.lock().stat(path)
        }

        fn read(&mut self, path: &str, offset: u64, out: &mut [u8]) -> Result<usize, StorageError> {
            self.lock().read(path, offset, out)
        }

        fn write(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<usize, StorageError> {
            self.lock().write(path, offset, data)
        }

        fn append(&mut self, path: &str, data: &[u8]) -> Result<u64, StorageError> {
            self.appends.fetch_add(1, Ordering::SeqCst);
            if self.fail_append.load(Ordering::SeqCst) {
                return Err(StorageError::Unavailable);
            }
            self.lock().append(path, data)
        }

        fn remove(&mut self, path: &str) -> Result<(), StorageError> {
            self.lock().remove(path)
        }

        fn mkdir(&mut self, path: &str) -> Result<(), StorageError> {
            self.lock().mkdir(path)
        }

        fn rename(&mut self, from: &str, to: &str) -> Result<(), StorageError> {
            self.lock().rename(from, to)
        }

        fn space(&mut self) -> Result<StorageSpace, StorageError> {
            self.lock().space()
        }
    }

    use crate::drivers::storage::{StorageEntry, StorageSpace};

    #[test]
    fn append_file_batches_writes_and_flushes_remaining_bytes() {
        let shared = Shared::new(1024);
        let mut file = AppendFile::new(shared.clone(), "raw.bin", 8).unwrap();
        file.write(b"abc").unwrap();
        assert_eq!(file.buffered_bytes(), 3);
        assert_eq!(shared.appends.load(Ordering::SeqCst), 0);
        file.write(b"def").unwrap();
        file.write(b"ghi").unwrap();
        assert_eq!(shared.appends.load(Ordering::SeqCst), 1);
        file.write(b"12345678").unwrap();
        assert_eq!(file.buffered_bytes(), 0);
        file.write(b"xyz").unwrap();
        file.flush().unwrap();
        assert_eq!(file.buffered_bytes(), 0);
        let _shared = file.finish().unwrap();
        assert_eq!(shared.read_all("raw.bin"), b"abcdefghi12345678xyz");
        assert_eq!(shared.appends.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn append_file_keeps_the_batch_on_flush_failure_for_retry() {
        let shared = Shared::new(1024);
        let mut file = AppendFile::new(shared.clone(), "retry.bin", 4).unwrap();
        file.write(b"ab").unwrap();
        shared.fail_append.store(true, Ordering::SeqCst);
        assert_eq!(file.write(b"cd"), Err(StorageError::Unavailable));
        assert_eq!(file.buffered_bytes(), 4);
        shared.fail_append.store(false, Ordering::SeqCst);
        file.flush().unwrap();
        drop(file);
        assert_eq!(shared.read_all("retry.bin"), b"abcd");
    }

    #[test]
    fn append_file_rejects_empty_and_traversal_paths() {
        let shared = Shared::new(1024);
        assert_eq!(
            AppendFile::new(shared.clone(), "", 16).err(),
            Some(StorageError::InvalidPath)
        );
        assert_eq!(
            AppendFile::new(shared.clone(), "../escape.csv", 16).err(),
            Some(StorageError::InvalidPath)
        );
        shared.lock().write("plain", 0, b"x").unwrap();
        assert_eq!(
            AppendFile::new(shared, "plain/child", 16).err(),
            Some(StorageError::NotADirectory)
        );
    }
}
