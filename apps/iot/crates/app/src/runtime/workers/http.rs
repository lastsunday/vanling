//! The HTTP worker's handles: one command queue and the newest report per lane. The loop that
//! serves a lane is `http_lane`; the transport it sends through is the network feature's.

use crate::shared::model::{HTTP_LANES, HttpCommand, Report};

use super::inbox::{Inbox, Retained};

/// How many commands one lane may hold: the request in flight and the cancel that ends it.
pub const COMMAND_SLOTS: usize = 2;

/// The coordinator's handle on the HTTP worker: one lane per request that may be in the air.
pub struct Http {
    pub lanes: [HttpLane; HTTP_LANES],
}

/// One lane's queue and its newest report. A lane serves one request at a time, so a report
/// only ever names the row that lane was given.
pub struct HttpLane {
    pub commands: Inbox<HttpCommand, COMMAND_SLOTS>,
    pub report: Retained<Report>,
}

impl Http {
    pub(crate) const fn new() -> Self {
        Self {
            lanes: [const { HttpLane::new() }; HTTP_LANES],
        }
    }

    /// How many commands the lanes gave up since boot.
    pub fn evicted(&self) -> u32 {
        self.lanes.iter().map(|lane| lane.commands.evicted()).sum()
    }

    /// Resolves when any lane has a report waiting: a park ends on the first one back.
    pub async fn ready(&self) {
        let _ =
            embassy_futures::select::select_array::<_, HTTP_LANES>(core::array::from_fn(|index| {
                self.lanes[index].report.ready()
            }))
            .await;
    }
}

impl HttpLane {
    const fn new() -> Self {
        Self {
            commands: Inbox::new(),
            report: Retained::new(),
        }
    }
}
