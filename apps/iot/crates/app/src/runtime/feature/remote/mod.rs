//! Remote-screen runtime: shared stateless framing and per-form sessions.
//! Each form exposes its own channel and state machine; nothing here switches on a mode.

pub mod hub;
pub mod wire;

pub use iot_core::remote::ScenePixels;

#[cfg(feature = "remote-mirror")]
pub mod mirror;
#[cfg(feature = "remote-scene")]
pub mod scene;
#[cfg(feature = "remote-semantic")]
pub mod semantic;

#[cfg(all(
    any(test, feature = "host"),
    feature = "localpage",
    feature = "remote-mirror",
    feature = "remote-semantic",
    feature = "remote-scene"
))]
pub mod simulation;
