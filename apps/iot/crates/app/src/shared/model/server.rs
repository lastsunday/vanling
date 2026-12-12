//! The device's own web server: this boot's key, whether it answers, and the counters the
//! panel shows.

use iot_core::web::DeviceKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerState {
    /// Rebuilt on every reset, so a leaked key dies with the power; `None` with no radio.
    pub key: Option<DeviceKey>,
    pub serving: bool,
    /// Requests answered since boot.
    pub served: u32,
    /// Free heap when the worker last reported.
    pub heap_free: u32,
    /// The lowest free heap a report has seen since boot; `0` until the first one.
    pub heap_min: u32,
}

impl Default for ServerState {
    fn default() -> Self {
        Self {
            key: None,
            serving: true,
            served: 0,
            heap_free: 0,
            heap_min: 0,
        }
    }
}
