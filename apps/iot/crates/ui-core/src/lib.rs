//! Target-independent UI framework: layout, widgets, scene IR, text and pixel rasterisation.
//! Shared by the device firmware (native) and the browser renderer (WASM).

#![cfg_attr(not(any(test, target_arch = "wasm32")), no_std)]

extern crate alloc;

pub mod color;
pub mod config;
pub mod demand;
pub mod diagnostics;
pub mod drivers;
pub mod geometry;
pub mod horizon;
pub mod light;
pub mod provision;
#[cfg(feature = "localpage")]
pub mod render;
pub mod surface;
pub mod ui;
pub mod web;

pub mod shared;
