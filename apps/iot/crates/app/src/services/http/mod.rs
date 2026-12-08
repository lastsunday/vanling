//! The HTTP test page's business: one request, one candidate added or dropped, or a run over all.

#[cfg(feature = "localpage")]
mod page;

#[cfg(test)]
mod tests;

#[cfg(feature = "localpage")]
pub use self::page::HttpPage;

use crate::shared::intent::{BusinessIntent, HttpIntent};
use crate::shared::model::{Command, DeviceState, Effects, HttpCommand};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpService;

impl super::Service for HttpService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Http(HttpIntent::Get(url)) if !state.http.pending => {
                state.http.start(*url);
                (
                    Some(Command::Http(HttpCommand::Get { url: *url })),
                    Effects::NONE,
                )
            }
            BusinessIntent::Http(HttpIntent::Add(url)) if !state.http.pending => {
                state.http.push(*url);
                (None, Effects::NONE)
            }
            BusinessIntent::Http(HttpIntent::Remove(url)) if !state.http.pending => {
                state.http.remove(*url);
                (None, Effects::NONE)
            }
            BusinessIntent::Http(HttpIntent::CheckAll) => match state.http.start_batch() {
                Some(url) => (Some(Command::Http(HttpCommand::Get { url })), Effects::NONE),
                None => (None, Effects::NONE),
            },
            BusinessIntent::Http(HttpIntent::Stop) => {
                state.http.stop();
                let command = state
                    .http
                    .pending
                    .then_some(Command::Http(HttpCommand::Cancel));
                (command, Effects::NONE)
            }
            _ => (None, Effects::NONE),
        }
    }
}
