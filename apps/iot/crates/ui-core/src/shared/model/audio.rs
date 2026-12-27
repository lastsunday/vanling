use crate::drivers::audio::{AudioPhase, AudioSample};
use crate::shared::intent::AudioIntent;

use super::Health;

/// Capture state behind the Audio page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioState {
    /// What the page asked for: the capture that runs, and the one that was stopped.
    pub phase: AudioPhase,
    /// Whether the capture part is answering. The page stays; the poll retries the part.
    pub health: Health,
    /// What the page draws: the samples behind the phase.
    pub view: AudioView,
}

/// The samples the Audio page draws. Nothing outside the page's own drawing reads them, so
/// they are kept apart from the phase the capture logic decides on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioView {
    /// The most recent capture poll, always current even while stopped — the driver keeps
    /// running underneath, so resuming picks the sweep up wherever it has moved to rather
    /// than where the previous capture left it.
    pub live: AudioSample,
    /// The poll latched when a capture stopped, so a stopped capture keeps showing what it
    /// caught instead of following the still-running scope.
    pub captured: AudioSample,
}

impl Default for AudioState {
    fn default() -> Self {
        Self::boot()
    }
}

impl AudioState {
    /// The state a board boots into: idle, with a blank envelope on both sides so the Audio
    /// page draws a flat line until a capture runs.
    pub const BOOT: Self = Self {
        phase: AudioPhase::Idle,
        health: Health::Ready,
        view: AudioView {
            live: AudioSample::ZERO,
            captured: AudioSample::ZERO,
        },
    };

    pub const fn boot() -> Self {
        Self::BOOT
    }

    /// The Audio page's one transition, refused when the board wired no capture part.
    pub fn apply(&mut self, intent: AudioIntent, wired: bool) {
        if !wired {
            return;
        }
        match (intent, self.phase) {
            (AudioIntent::Start, AudioPhase::Idle | AudioPhase::Stopped) => {
                self.phase = AudioPhase::Recording;
            }
            (AudioIntent::Stop, AudioPhase::Recording) => {
                self.view.captured = self.view.live;
                self.phase = AudioPhase::Stopped;
            }
            _ => {}
        }
    }

    /// A capture poll: the part's health and the live envelope, refused when nothing is wired.
    pub fn observe(&mut self, sample: AudioSample, wired: bool) {
        if !wired {
            return;
        }
        self.health = match sample.fault {
            Some(reason) => Health::Down(reason),
            None => Health::Ready,
        };
        self.view.live = sample;
    }
}
