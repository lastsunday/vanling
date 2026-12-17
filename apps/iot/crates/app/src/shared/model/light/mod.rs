//! The light surfaces as the render loop reads them: breathing, page behavior, and the verb tables.

mod actions;
mod breath;
mod notice;
mod state;
mod tables;

#[cfg(all(test, feature = "localpage"))]
mod tests;

#[cfg(test)]
#[path = "tests/actions.rs"]
mod action_tests;
#[cfg(test)]
#[path = "tests/lamp.rs"]
mod lamp_tests;

pub use iot_core::light::Effect as GlowPattern;

pub use breath::{Backlight, Breath, GlassBreath, Glow, GlowScope};
pub use notice::{Notice, NoticeKind};
pub use state::{LampLine, LightState};
#[allow(unused_imports)]
pub use tables::{COLOR_GROUPS, ColorGroup, EFFECTS, PALETTE, PEAK_FLOOR, trough};

pub use actions::next_effect;
