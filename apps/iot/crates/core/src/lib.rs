#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod boot;
pub use iot_ui_core::config;
pub mod cuboid;
pub use iot_ui_core::demand;
pub use iot_ui_core::diagnostics;
pub mod drivers;
pub use iot_ui_core::geometry;
pub use iot_ui_core::horizon;
pub use iot_ui_core::light;
pub mod media;
pub use iot_ui_core::provision;
pub mod remote;
pub mod safe;
pub mod stats;
pub use iot_ui_core::ui;
pub mod web;
