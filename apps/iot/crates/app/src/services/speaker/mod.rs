//! The Speaker page: what a tap plays, the mute latch, and the readout the output reports.

#[cfg(test)]
mod tests;

use crate::shared::i18n::Msg;
use crate::shared::i18n::words::sound_label;
use crate::shared::intent::{BusinessIntent, InputIntent, PlaybackAction};
use crate::shared::model::{Command, DeviceState, Effects, PlaybackPhase};
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::{FrameSnapshot, PageContext};
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::text::format_u16;
use iot_core::ui::{Children, Either, Row, Style, Text};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpeakerPage;

impl super::Service for SpeakerPage {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        if let BusinessIntent::Playback(action) = intent {
            state.playback.apply(*action, state.backed.playback);
        }
        (None, Effects::NONE)
    }
}

impl super::LocalPage for SpeakerPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Tap { .. }) => {
                Some(BusinessIntent::Playback(PlaybackAction::Next))
            }
            InputEvent::Gesture(GestureEvent::LongPress { .. }) => Some(BusinessIntent::Playback(
                PlaybackAction::SetMuted(!state.playback.muted),
            )),
            _ => None,
        }
    }

    fn root<'a>(ctx: &'a PageContext<'a>) -> impl Children + 'a {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let playback = snapshot.playback;
        let fault = playback.health.fault();
        let status = match (fault, playback.phase) {
            (Some(_), _) => Msg::NoOut.bytes(lang),
            (None, PlaybackPhase::Idle) => Msg::Idle.bytes(lang),
            (None, PlaybackPhase::Playing) => Msg::Playing.bytes(lang),
        };
        Body((
            Row::new(
                Style::new().between(),
                (
                    Title(Msg::SpeakerTitle.bytes(lang)),
                    playback
                        .muted
                        .then(|| Text::new(Msg::Mute.bytes(lang), Style::new().nowrap())),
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
            Text::new(b"", Style::new()),
            Either::new(
                fault.is_some(),
                (
                    Text::new(Msg::TapRetry.bytes(lang), Style::new().nowrap()),
                    fault.map(|reason| Text::new(reason.as_bytes(), Style::new().nowrap())),
                ),
                (
                    Text::new(Msg::TapPlay.bytes(lang), Style::new().nowrap()),
                    Text::new(Msg::HoldMute.bytes(lang), Style::new().nowrap()),
                ),
            ),
        ))
    }

    fn descriptor() -> super::PageDescriptor {
        super::PageDescriptor::new(Self::view).with_repaints(super::Repaint::When(playback_moved))
    }
}

fn playback_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.playback != next.playback
}
