//! Remote-screen runtime: shared framing and per-form sessions.

pub use iot_core::remote::ScenePixels;

/// Serializes tests that touch the global capture demand.
#[cfg(test)]
pub(crate) fn capture_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(feature = "remote")]
pub mod hub;
#[cfg(feature = "remote")]
pub mod wire;

#[cfg(feature = "remote")]
pub mod mirror;
#[cfg(feature = "remote")]
pub mod scene;
#[cfg(feature = "remote")]
pub mod semantic;

#[cfg(not(feature = "remote"))]
mod off;
#[cfg(feature = "remote")]
pub use hub::RemoteHub;
#[cfg(not(feature = "remote"))]
pub use off::RemoteHub;

#[cfg(all(
    any(test, feature = "host"),
    feature = "projection",
    feature = "remote"
))]
pub mod simulation;
