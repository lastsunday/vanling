//! The render layer: what the device's surfaces should show, grouped by the surface that
//! shows it. `engine` holds what every surface shares, `screen` the page screen, `lamp` the
//! light; `wire` is the one place that knows all of them.

mod engine;
mod lamp;
use crate::shared::snapshot::FrameOverrides;
use crate::shared::snapshot::FrameSnapshot;
use iot_core::drivers::capture::CapturedFrame;
use iot_core::remote::ScenePixels;

/// The render-owned seam a remote view plugs into; the entry wires the runtime handle through it.
#[cfg_attr(
    any(
        not(any(
            feature = "remote-mirror",
            feature = "remote-semantic",
            feature = "remote-scene"
        )),
        not(feature = "localpage")
    ),
    allow(dead_code)
)]
pub(crate) trait RemoteSink {
    fn offer_frame(&self, frame: CapturedFrame<'_>);
    fn has_demand(&self, screen_id: u8) -> bool;
    fn take_snapshot_request(&self, screen_id: u8) -> bool;
    fn offer_snapshot_with_pixels(
        &self,
        screen_id: u8,
        snapshot: &FrameSnapshot,
        pixels: Option<ScenePixels<'_>>,
        overrides: FrameOverrides,
    );
}
#[cfg(feature = "localpage")]
#[path = "screen/mod.rs"]
mod screen;
#[cfg(not(feature = "localpage"))]
#[path = "screen_off.rs"]
mod screen;
mod wire;

pub use self::engine::{Appearance, Drive, LightAppearance, RenderSet, Renderer, Topic};
#[cfg(test)]
pub(crate) use self::engine::{Differ, light_appearance};
pub use self::lamp::LampRenderer;
pub use self::wire::wire;
