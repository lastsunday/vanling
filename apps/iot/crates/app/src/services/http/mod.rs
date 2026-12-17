//! The HTTP test page's business: one request, one candidate added or dropped, or a run over all.

#[cfg(feature = "localpage")]
mod env;

#[cfg(feature = "localpage")]
mod page;

#[cfg(test)]
mod tests;

#[cfg(feature = "localpage")]
pub use self::page::HttpPage;

use crate::shared::intent::{BusinessIntent, HttpIntent};
use crate::shared::model::{Command, DeviceState, Effects};

use super::Service;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpService;

impl Service for HttpService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        match intent {
            BusinessIntent::Http(HttpIntent::Get(url)) => {
                state.http.start_one(*url);
            }
            BusinessIntent::Http(HttpIntent::Add(url)) if !state.http.is_running() => {
                state.http.add(*url);
            }
            BusinessIntent::Http(HttpIntent::Remove(url)) => {
                state.http.remove(*url);
            }
            BusinessIntent::Http(HttpIntent::CheckAll) => {
                state.http.start_batch();
            }
            BusinessIntent::Http(HttpIntent::Stop) => state.http.stop(),
            _ => (),
        }
        (None, Effects::NONE)
    }
}
