//! A spin lock for state shared between a worker handle and its feature without masking
//! interrupts.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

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
