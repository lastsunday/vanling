//! One leaked storage handle shared by recordings and the file feature, serialized by a
//! spin lock that leaves interrupts enabled while the card transfer completes.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use iot_core::drivers::storage::{Storage, StorageEntry, StorageError, StorageSpace};

/// Serializes synchronous state behind a spin lock without masking interrupts.
///
/// SDMMC transfers complete from interrupts, so a storage call must never sit inside a
/// critical section. Tasks all run on core 0 and never yield while the lock is held.
pub struct SpinCell<T> {
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: every access goes through `with`, which holds `busy` across the synchronous closure.
// The values stored here (storage backends, recording store, file transfer table) are only
// used from core 0.
unsafe impl<T: Send> Sync for SpinCell<T> {}

impl<T> SpinCell<T> {
    pub const fn new(value: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    pub fn with<R>(&self, operation: impl FnOnce(&mut T) -> R) -> R {
        while self
            .busy
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let _busy = Busy(&self.busy);
        // SAFETY: `busy` is held for the whole closure.
        let value = unsafe { &mut *self.value.get() };
        operation(value)
    }
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Copyable handle: callers take turns through the spin lock and run one operation at a time.
#[derive(Clone, Copy)]
pub struct SharedStorage(&'static SpinCell<Box<dyn Storage>>);

impl SharedStorage {
    pub fn new(storage: Box<dyn Storage>) -> Self {
        Self(Box::leak(Box::new(SpinCell::new(storage))))
    }

    fn with<T>(&self, operation: impl FnOnce(&mut dyn Storage) -> T) -> T {
        self.0.with(|storage| operation(&mut **storage))
    }

    /// Runs a synchronous multi-step operation under the one storage lock.
    pub(crate) fn with_storage<T>(&self, operation: impl FnOnce(&mut dyn Storage) -> T) -> T {
        self.with(operation)
    }
}

impl Storage for SharedStorage {
    fn list(&mut self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        self.with(|storage| storage.list(path))
    }

    fn stat(&mut self, path: &str) -> Result<StorageEntry, StorageError> {
        self.with(|storage| storage.stat(path))
    }

    fn read(&mut self, path: &str, offset: u64, out: &mut [u8]) -> Result<usize, StorageError> {
        self.with(|storage| storage.read(path, offset, out))
    }

    fn write(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<usize, StorageError> {
        self.with(|storage| storage.write(path, offset, data))
    }

    fn append(&mut self, path: &str, data: &[u8]) -> Result<u64, StorageError> {
        self.with(|storage| storage.append(path, data))
    }

    fn remove(&mut self, path: &str) -> Result<(), StorageError> {
        self.with(|storage| storage.remove(path))
    }

    fn mkdir(&mut self, path: &str) -> Result<(), StorageError> {
        self.with(|storage| storage.mkdir(path))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), StorageError> {
        self.with(|storage| storage.rename(from, to))
    }

    fn space(&mut self) -> Result<StorageSpace, StorageError> {
        self.with(|storage| storage.space())
    }
}
