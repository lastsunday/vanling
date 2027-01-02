//! The media worker's side: the coordinator hands it local file commands, and every result
//! comes back as a media intent.

use super::SpinCell;
use crate::shared::model::MediaCommand;
use crate::shared::text::TextPageData;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;

pub type MediaQueue = Channel<CriticalSectionRawMutex, MediaCommand, 4>;

struct TextShare {
    seq: u32,
    data: TextPageData,
}

/// The media worker's published text page, read once per coordinator tick when `seq` moves.
pub struct MediaText {
    share: SpinCell<TextShare>,
}

impl MediaText {
    const fn new() -> Self {
        Self {
            share: SpinCell::new(TextShare {
                seq: 0,
                data: TextPageData {
                    file: false,
                    page: 0,
                    more: false,
                    limited: false,
                    len: 0,
                    window: [0; crate::shared::text::TEXT_WINDOW_BYTES],
                },
            }),
        }
    }

    pub fn publish(&self, data: TextPageData) {
        self.share.with(|share| {
            share.seq = share.seq.wrapping_add(1);
            share.data = data;
        });
    }

    pub fn clear(&self) {
        self.publish(TextPageData::cleared());
    }

    /// The newest page when it has not been seen yet; advances `seen`.
    pub fn latest(&self, seen: &mut u32) -> Option<TextPageData> {
        self.share.with(|share| {
            if share.seq == *seen || share.seq == 0 {
                return None;
            }
            *seen = share.seq;
            Some(share.data)
        })
    }
}

/// The coordinator's handle on the local media worker.
pub struct Media {
    pub to: MediaQueue,
    pub text: MediaText,
}

impl Media {
    pub(crate) const fn new() -> Self {
        Self {
            to: Channel::new(),
            text: MediaText::new(),
        }
    }
}
