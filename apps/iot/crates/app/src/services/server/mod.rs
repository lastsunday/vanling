//! The device's own web server: the switch a finger flips, and the counters the worker posts.

#[cfg(feature = "localpage")]
mod page;

#[cfg(test)]
mod tests;

#[cfg(feature = "localpage")]
pub use self::page::ServerPage;

use crate::shared::intent::{BusinessIntent, WebIntent};
use crate::shared::model::{Command, DeviceState, Effects};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerService;

impl Service for ServerService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Web(WebIntent::SetServing(serving)) => {
                state.server.serving = *serving;
            }
            BusinessIntent::Web(WebIntent::Stats {
                served,
                heap_free,
                rx_bytes,
                tx_bytes,
                ws_sessions,
                ws_rx_bytes,
                ws_tx_bytes,
                ws_rx_messages,
                ws_tx_messages,
            }) => {
                state.server.served = *served;
                state.server.rx_bytes = *rx_bytes;
                state.server.tx_bytes = *tx_bytes;
                state.server.ws_sessions = *ws_sessions;
                state.server.ws_rx_bytes = *ws_rx_bytes;
                state.server.ws_tx_bytes = *ws_tx_bytes;
                state.server.ws_rx_messages = *ws_rx_messages;
                state.server.ws_tx_messages = *ws_tx_messages;
                state.server.heap_free = *heap_free;
                state.server.heap_min = match state.server.heap_min {
                    0 => *heap_free,
                    low => low.min(*heap_free),
                };
            }
            BusinessIntent::Web(WebIntent::Key(key)) => state.server.key = Some(*key),
            _ => (),
        }
        (None, Effects::NONE)
    }
}
