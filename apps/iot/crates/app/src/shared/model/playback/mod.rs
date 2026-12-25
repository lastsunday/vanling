use crate::shared::intent::PlaybackAction;
use iot_core::drivers::mixer::PLAYBACK_PEAK_COLUMNS;
use iot_core::drivers::playback::{PlaybackPhase, Sound};

use super::Health;

/// The output level the codec and state boot at.
pub const DEFAULT_VOLUME: u8 = 60;

/// Playback state behind the Speaker page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackState {
    pub phase: PlaybackPhase,
    /// The sound last selected, and the page's `SRC` row.
    pub sound: Sound,
    /// The output latch.
    pub muted: bool,
    /// Requested output level, `0..=100`; the page slider draws this target.
    pub volume: u8,
    /// The level the speaker last reported accepting; a stale report never moves `volume`.
    pub applied_volume: u8,
    /// Whether the output is answering. A tap while it is down is still sent: that attempt
    /// is the recovery.
    pub health: Health,
    /// What the page counts: the sounds that played and the taps that lost.
    pub view: PlaybackView,
}

/// The tallies the Speaker page draws. They are the page's own numbers: nothing in the
/// playback logic reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackView {
    /// Sounds actually started; the panel's `PLY` row.
    pub plays: u16,
    /// Taps that arrived while a sound was sounding and were therefore not heard; the
    /// panel's second `PLY` figure, so a busy finger is visible as a number rather than as
    /// a sound that did not happen.
    pub dropped: u16,
    /// Newest output peaks, oldest first, as scope heights for the footer wave.
    pub peaks: [u8; PLAYBACK_PEAK_COLUMNS],
}

/// What the playback task must do to a speaker to follow the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackCommand {
    Play(Sound),
    SetMuted(bool),
    SetVolume(u8),
}

impl PlaybackState {
    /// The mute edge, if this state crossed it.
    pub fn mute_command(&self, previous: &Self) -> Option<PlaybackCommand> {
        (self.muted != previous.muted).then_some(PlaybackCommand::SetMuted(self.muted))
    }

    /// The level edge, if this state crossed it.
    pub fn volume_command(&self, previous: &Self) -> Option<PlaybackCommand> {
        (self.volume != previous.volume).then_some(PlaybackCommand::SetVolume(self.volume))
    }

    /// The start edge, if this state crossed it. A sound already playing is never sent
    /// again: a tap over it is a drop, which never leaves `Playing`.
    pub fn play_command(&self, previous: &Self) -> Option<PlaybackCommand> {
        (self.phase == PlaybackPhase::Playing && previous.phase != PlaybackPhase::Playing)
            .then_some(PlaybackCommand::Play(self.sound))
    }
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self::boot()
    }
}

impl PlaybackState {
    /// The state a board boots into: idle, on the first sound, audible.
    pub const BOOT: Self = Self {
        phase: PlaybackPhase::Idle,
        sound: Sound::Tap,
        muted: false,
        volume: DEFAULT_VOLUME,
        applied_volume: DEFAULT_VOLUME,
        health: Health::Ready,
        view: PlaybackView {
            plays: 0,
            dropped: 0,
            peaks: [0; PLAYBACK_PEAK_COLUMNS],
        },
    };

    pub const fn boot() -> Self {
        Self::BOOT
    }

    /// What the Speaker page asks, refused when the board wired no output part. A request while
    /// the part is down still leaves the state as `Playing`, so the worker gets it and can retry
    /// the part: `Started` confirms it, `Refused` takes the page back to idle with a reason.
    pub(crate) fn apply(&mut self, action: PlaybackAction, wired: bool) {
        if !wired {
            return;
        }
        match action {
            PlaybackAction::Play(sound) => match self.phase {
                PlaybackPhase::Playing => {
                    self.view.dropped = self.view.dropped.saturating_add(1);
                }
                PlaybackPhase::Idle => {
                    self.sound = sound;
                    self.phase = PlaybackPhase::Playing;
                }
            },
            PlaybackAction::SetMuted(muted) => self.muted = muted,
            PlaybackAction::SetVolume(percent) => self.volume = percent.min(100),
            PlaybackAction::Volume(percent) => self.applied_volume = percent.min(100),
            PlaybackAction::Finished => {
                if self.phase == PlaybackPhase::Playing {
                    self.phase = PlaybackPhase::Idle;
                }
            }
            PlaybackAction::Started => {
                self.health = Health::Ready;
                self.view.plays = self.view.plays.saturating_add(1);
            }
            PlaybackAction::Ready => self.health = Health::Ready,
            PlaybackAction::Refused(reason) => {
                self.health = Health::Down(reason);
                if self.phase == PlaybackPhase::Playing {
                    self.phase = PlaybackPhase::Idle;
                }
            }
        }
    }

    /// Start a sound, refused when the board wired no output or one is already playing.
    pub(crate) fn start(&mut self, sound: Sound, wired: bool) {
        if !wired || self.phase != PlaybackPhase::Idle {
            return;
        }
        self.sound = sound;
        self.phase = PlaybackPhase::Playing;
    }

    pub(crate) fn observe_peaks(&mut self, peaks: [u8; PLAYBACK_PEAK_COLUMNS]) {
        self.view.peaks = peaks;
    }
}

#[cfg(all(test, feature = "localpage"))]
mod tests;
