//! The Speaker page: the five playable tones, the mute latch, and the report the output gives.

use crate::services::gesture;
use crate::shared::i18n::Msg;
use crate::shared::i18n::words::sound_label;
use crate::shared::intent::{BusinessIntent, InputIntent, PlaybackAction};
use crate::shared::model::{DeviceState, PlaybackPhase};
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::{FrameSnapshot, PageContext};
use crate::shared::ui::interaction::target::Target;
use crate::shared::ui::widgets::Chip;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::drivers::playback::Sound;
use iot_core::ui::text::format_u16;
use iot_core::ui::{Children, Column, Either, Row, Style, Text};

use super::super::{LocalPage, PageDescriptor, Repaint};
use super::SpeakerService;

const COLUMNS: usize = 3;
const GAP: i16 = 6;
const BUTTON_W: i16 = (page::CONTENT_W - GAP * (COLUMNS as i16 - 1)) / COLUMNS as i16;
const BUTTON_H: i16 = page::TOUCH;

const _: () = assert!(BUTTON_W == 98);

/// The tag a playable tone answers on; zero means no playable sound (the bench sweep).
pub(super) fn sound_tag(sound: Sound) -> u16 {
    Sound::CYCLE
        .iter()
        .position(|&candidate| candidate == sound)
        .map_or(0, |index| index as u16 + 1)
}

fn sound_from_tag(tag: u16) -> Option<Sound> {
    let index = usize::from(tag.checked_sub(1)?);
    Sound::CYCLE.get(index).copied()
}

fn tone(sound: Sound, current: Sound) -> Chip<'static> {
    Chip::new(sound_label(sound))
        .width(BUTTON_W)
        .height(BUTTON_H)
        .tag(sound_tag(sound))
        .selected(sound == current)
}

impl LocalPage for SpeakerService {
    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        sound_from_tag(tag).map(|sound| BusinessIntent::Playback(PlaybackAction::Play(sound)))
    }

    fn on_target(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        if matches!(
            op.event,
            InputEvent::Gesture(GestureEvent::LongPress { .. })
        ) {
            return Some(BusinessIntent::Playback(PlaybackAction::SetMuted(
                !state.playback.muted,
            )));
        }
        self.handle_event(gesture::claim(op, target)?, state)
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let playback = snapshot.playback;
        let fault = playback.health.fault();
        let status = match (fault, playback.phase) {
            (Some(_), _) => t(Msg::NoOut),
            (None, PlaybackPhase::Idle) => t(Msg::Idle),
            (None, PlaybackPhase::Playing) => t(Msg::Playing),
        };
        Body((
            Row::new(
                Style::new().between(),
                (
                    Title(t(Msg::SpeakerTitle)),
                    playback
                        .muted
                        .then(|| Text::new(t(Msg::Mute), Style::new().nowrap())),
                ),
            ),
            Row::new(
                page::FIELD,
                (Text::new(b"ST", page::RUN), Text::new(status, page::RUN)),
            ),
            Row::new(
                page::FIELD,
                (
                    Text::new(b"SRC", page::RUN),
                    Text::new(sound_label(playback.sound), page::RUN),
                ),
            ),
            Row::new(
                page::FIELD,
                (
                    Text::new(b"PLY", page::RUN),
                    Text::new(format_u16(playback.plays), page::RUN),
                ),
            ),
            Row::new(
                page::FIELD,
                (
                    Text::new(b"DRP", page::RUN),
                    Text::new(format_u16(playback.dropped), page::RUN),
                ),
            ),
            Column::new(
                Style::new().gap(GAP),
                (
                    Row::new(
                        Style::new().gap(GAP),
                        (
                            tone(Sound::CYCLE[0], playback.sound),
                            tone(Sound::CYCLE[1], playback.sound),
                            tone(Sound::CYCLE[2], playback.sound),
                        ),
                    ),
                    Row::new(
                        Style::new().gap(GAP),
                        (
                            tone(Sound::CYCLE[3], playback.sound),
                            tone(Sound::CYCLE[4], playback.sound),
                        ),
                    ),
                ),
            ),
            Either::new(
                fault.is_some(),
                (
                    Text::new(t(Msg::TapRetry), Style::new().nowrap()),
                    fault.map(|reason| Text::new(reason.as_bytes(), Style::new().nowrap())),
                ),
                (
                    Text::new(t(Msg::TapPlay), Style::new().nowrap()),
                    Text::new(t(Msg::HoldMute), Style::new().nowrap()),
                ),
            ),
        ))
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::When(playback_moved))
    }
}

fn playback_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.playback != next.playback
}
