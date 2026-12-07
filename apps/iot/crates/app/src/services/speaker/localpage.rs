//! The Speaker page: what a tap plays, the mute latch, and the readout the output reports.

use crate::shared::i18n::Msg;
use crate::shared::i18n::words::sound_label;
use crate::shared::intent::{BusinessIntent, InputIntent, PlaybackAction};
use crate::shared::model::{DeviceState, PlaybackPhase};
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::{FrameSnapshot, PageContext};
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::text::format_u16;
use iot_core::ui::{Children, Either, Row, Style, Text};

use super::super::{LocalPage, PageDescriptor, Repaint};
use super::SpeakerService;

impl LocalPage for SpeakerService {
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
            Text::new(b"", Style::new()),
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
