//! Shared page declarations, page-layer traits and device-independent view registry.

pub mod advanced;
pub mod attitude;
pub mod audio;
pub mod camera;
pub mod chart;
pub mod clock;
pub mod data;
pub mod env;
pub mod extended;
pub mod feedback;
pub mod files;
pub mod gesture;
pub mod http;
pub mod input;
pub mod layer;
pub mod lighting;
pub mod list;
pub mod menu;
pub mod network;
pub mod planner;
pub mod records;
pub mod registry;
pub mod rgb;
pub mod scroll;
pub mod server;
pub mod speaker;
pub mod splash;
pub mod system;
pub mod text;
pub mod video;
pub mod widgets;

pub use layer::*;
