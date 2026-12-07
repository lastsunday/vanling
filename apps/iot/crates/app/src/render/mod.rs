//! The render layer: what the device's surfaces should show, grouped by the surface that
//! shows it. `engine` holds what every surface shares, `screen` the page screen, `lamp` the
//! light; `wire` is the one place that knows all of them.

mod engine;
mod lamp;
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
