// The Server service and its shared page declaration.
#[cfg(feature = "projection")]
pub use iot_ui_core::shared::pages::server::page::ServerPage;
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The device's own web server: the switch a finger flips, and the counters the worker posts.

use crate::shared::intent::{BusinessIntent, WebIntent};
use crate::shared::model::{Command, DeviceState, Effects, NetworkCommand, SERVER_PAUSE_SECS};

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
                // A headless board may not hold the server stopped: it can only pause.
                state.server.resume_secs = if *serving || state.has_screen() {
                    0
                } else {
                    SERVER_PAUSE_SECS
                };
            }
            BusinessIntent::Web(WebIntent::Pause) => {
                state.server.serving = false;
                state.server.resume_secs = SERVER_PAUSE_SECS;
            }
            BusinessIntent::Web(WebIntent::ResumeIn(secs)) => {
                if !state.server.serving && state.server.resume_secs > 0 {
                    state.server.resume_secs = *secs;
                }
            }
            BusinessIntent::Web(WebIntent::AutoResume) => {
                if !state.server.serving {
                    state.server.serving = true;
                    state.server.resume_secs = 0;
                }
            }
            BusinessIntent::Web(WebIntent::SetWeb(web)) => {
                state.server.web = *web;
                return (
                    Some(Command::Network(NetworkCommand::SetWeb(*web))),
                    Effects::NONE,
                );
            }
            BusinessIntent::Web(WebIntent::SetKey(key)) => {
                state.server.key = Some(*key);
                return (
                    Some(Command::Network(NetworkCommand::SetKey(*key))),
                    Effects::NONE,
                );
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
                web,
            }) => {
                state.server.web = *web;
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
