// The HTTP service and its shared page declaration.
#[cfg(feature = "page-model")]
pub use iot_ui_core::shared::pages::http::page::HttpPage;
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The HTTP test page's business: one request, one candidate added or dropped, or a run over all.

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
