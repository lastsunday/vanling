#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod boot;
pub mod config;
pub mod cuboid;
pub mod demand;
pub mod diagnostics;
pub mod drivers;
pub mod geometry;
pub mod horizon;
pub mod light;
pub mod provision;
pub mod remote;
pub mod safe;
pub mod stats;
pub mod ui;
pub mod web;
