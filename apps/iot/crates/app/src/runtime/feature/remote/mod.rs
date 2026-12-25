//! Remote-screen runtime: shared stateless framing and per-form sessions.
//! Each form exposes its own channel and state machine; nothing here switches on a mode.

pub mod hub;
pub mod wire;

/// The painted RGB565 frame a scene projection can crop bitmap leaves from.
#[derive(Clone, Copy)]
pub struct ScenePixels<'a> {
    pub pixels: &'a [u8],
    pub width: usize,
    pub height: usize,
}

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
