//! The device's own web server: this boot's key, whether it answers, and the counters the
//! panel shows.

use crate::web::{DeviceKey, WebConfig};

/// A remote pause stops serving without locking a headless board out; it resumes on its own.
pub const SERVER_PAUSE_SECS: u16 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerState {
    /// Rebuilt on every reset, so a leaked key dies with the power; `None` with no radio.
    pub key: Option<DeviceKey>,
    pub serving: bool,
    /// Seconds left on an automatic pause; `0` when serving or held stopped.
    pub resume_secs: u16,
    /// Station listeners in force, before a no-TLS build turns them plain.
    pub web: WebConfig,
    /// Whether the device carries TLS; views must not infer this from their own build.
    pub tls: bool,
    /// Requests answered since boot.
    pub served: u32,
    /// IP-layer bytes received since boot.
    pub rx_bytes: u64,
    /// IP-layer bytes sent since boot.
    pub tx_bytes: u64,
    /// Authenticated WebSocket sessions open now, both lanes.
    pub ws_sessions: u32,
    /// WebSocket frame bytes received since boot, both lanes.
    pub ws_rx_bytes: u64,
    /// WebSocket frame bytes sent since boot, both lanes.
    pub ws_tx_bytes: u64,
    /// WebSocket text/binary messages received since boot.
    pub ws_rx_messages: u64,
    /// WebSocket text/binary messages sent since boot.
    pub ws_tx_messages: u64,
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
            resume_secs: 0,
            web: WebConfig::HTTP_ONLY,
            tls: false,
            served: 0,
            rx_bytes: 0,
            tx_bytes: 0,
            ws_sessions: 0,
            ws_rx_bytes: 0,
            ws_tx_bytes: 0,
            ws_rx_messages: 0,
            ws_tx_messages: 0,
            heap_free: 0,
            heap_min: 0,
        }
    }
}
