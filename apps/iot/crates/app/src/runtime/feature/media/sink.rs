//! Where a media session puts what it decodes: speaker PCM for music today, and the shared
//! panel/document surfaces as their sessions arrive.

use iot_core::drivers::media;
use iot_core::drivers::mixer::MixHandle;

use crate::runtime::feature::playback::{self, Shared};
use crate::runtime::workers::Media;
use crate::shared::model::{LocalMediaError, LocalMediaKind};
use crate::shared::text::TextPageData;

pub trait MediaSink {
    fn open(&mut self, kind: LocalMediaKind) -> Result<(), LocalMediaError>;

    /// Samples the sink can accept right now; audio sessions pace their prefill on it.
    fn room(&self) -> usize {
        usize::MAX
    }

    /// Samples still queued ahead of the speaker; a music session waits for zero before it
    /// reports a natural finish so the tail is not cut by closing the channel.
    fn pending(&self) -> usize {
        0
    }

    /// Queued samples required before audible playback starts; zero releases the gate.
    fn set_start_threshold(&mut self, _samples: usize) {}

    fn pcm(&mut self, samples: &[i16]) -> Result<(), LocalMediaError>;

    /// A text session hands the coordinator one bounded page.
    fn publish_text(&mut self, _page: &TextPageData) {}

    /// Whether a session of `kind` can take a step now; video waits while the painter pins
    /// the only buffer a new frame could be written to, so decoding never runs into a drop.
    fn step_ready(&self, _kind: LocalMediaKind) -> bool {
        true
    }

    /// A video session offers one decoded RGB888 frame; false means the slot was busy and
    /// the frame is dropped without stopping the stream.
    fn publish_video(&mut self, _rgb: &[u8]) -> bool {
        false
    }

    fn close(&mut self);
}

pub struct DeviceSink {
    speaker: Option<&'static Shared>,
    media: &'static Media,
    handle: Option<MixHandle>,
    opened: Option<LocalMediaKind>,
}

impl DeviceSink {
    pub fn new(speaker: Option<&'static Shared>, media: &'static Media) -> Self {
        Self {
            speaker,
            media,
            handle: None,
            opened: None,
        }
    }
}

impl MediaSink for DeviceSink {
    fn open(&mut self, kind: LocalMediaKind) -> Result<(), LocalMediaError> {
        match kind {
            LocalMediaKind::Music => {
                let Some(shared) = self.speaker else {
                    return Err(LocalMediaError::NoOutput);
                };
                let handle = playback::open_playback_channel(shared)
                    .map_err(|_| LocalMediaError::NoOutput)?;
                self.handle = Some(handle);
                self.opened = Some(kind);
                Ok(())
            }
            LocalMediaKind::Text => {
                self.media.text.clear();
                self.opened = Some(kind);
                Ok(())
            }
            LocalMediaKind::Video => {
                if !media::video_open() {
                    return Err(LocalMediaError::NoOutput);
                }
                self.opened = Some(kind);
                Ok(())
            }
            LocalMediaKind::None => {
                self.opened = Some(kind);
                Ok(())
            }
        }
    }

    fn room(&self) -> usize {
        self.handle.map_or(usize::MAX, |handle| handle.room())
    }

    fn pending(&self) -> usize {
        self.handle.map_or(0, |handle| handle.pending())
    }

    fn set_start_threshold(&mut self, samples: usize) {
        if let (Some(shared), Some(handle)) = (self.speaker, self.handle) {
            playback::set_start_pending(shared, handle, samples);
        }
    }

    fn pcm(&mut self, samples: &[i16]) -> Result<(), LocalMediaError> {
        let Some(handle) = self.handle else {
            return Err(LocalMediaError::NoOutput);
        };
        if !handle.push(samples) {
            return Err(LocalMediaError::Busy);
        }
        Ok(())
    }

    fn publish_text(&mut self, page: &TextPageData) {
        self.media.text.publish(*page);
    }

    fn step_ready(&self, kind: LocalMediaKind) -> bool {
        match kind {
            LocalMediaKind::Video => media::video_ready(),
            _ => true,
        }
    }

    fn publish_video(&mut self, rgb: &[u8]) -> bool {
        media::video_publish_rgb888(rgb)
    }

    fn close(&mut self) {
        match self.opened {
            Some(LocalMediaKind::Text) => self.media.text.clear(),
            Some(LocalMediaKind::Video) => media::video_close(),
            _ => {}
        }
        self.opened = None;
        let Some(handle) = self.handle.take() else {
            return;
        };
        let Some(shared) = self.speaker else {
            return;
        };
        playback::close_channel(shared, handle);
    }
}
