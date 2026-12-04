//! The Audio page: capture control and the meter the capture's envelope is drawn as.

mod sweep;

#[cfg(test)]
mod tests;

use iot_core::drivers::audio::{dbfs, spl};
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::text::{format_dba, format_i32, format_u16};
use iot_core::ui::{Children, Column, Either, Row, Style, Text, Widget};

use crate::shared::i18n::Msg;
use crate::shared::intent::{AudioIntent, BusinessIntent, InputIntent};
use crate::shared::model::{AudioPhase, Command, DeviceState, Effects};
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::{FrameSnapshot, PageContext};
use crate::shared::ui::widgets::Paint;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioPage;

impl super::Service for AudioPage {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        if let BusinessIntent::Audio(intent) = intent {
            state.audio.apply(*intent, state.backed.audio);
        }
        (None, Effects::NONE)
    }
}

impl super::LocalPage for AudioPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Tap { .. }) => {
                let intent = if state.audio.phase == AudioPhase::Recording {
                    AudioIntent::Stop
                } else {
                    AudioIntent::Start
                };
                Some(BusinessIntent::Audio(intent))
            }
            _ => None,
        }
    }

    fn root<'a>(ctx: &'a PageContext<'a>) -> impl Children + 'a {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let audio = &snapshot.audio;
        let fault = audio.health.fault();
        let offset = ctx.screen.spl_offset_db;
        let status = match (fault, audio.phase) {
            (Some(_), _) => Msg::NoIn.bytes(lang),
            (None, AudioPhase::Idle) => Msg::Idle.bytes(lang),
            (None, AudioPhase::Recording) => Msg::Recording.bytes(lang),
            (None, AudioPhase::Stopped) => Msg::Stopped.bytes(lang),
        };
        let state = snapshot.audio;
        Body((
            Row::new(
                Style::new().between(),
                (
                    Title(Msg::AudioTitle.bytes(lang)),
                    Text::new(
                        format_dba(spl(dbfs(audio.dba_lsb), offset)),
                        Style::new().nowrap(),
                    ),
                ),
            ),
            (
                level(b"PK", dbfs(audio.envelope.loudest()), offset),
                level(b"RMS", dbfs(audio.envelope.loudest_rms()), offset),
            ),
            Row::new(
                Style::new().gap(12),
                (
                    Row::new(
                        page::FIELD,
                        (Text::new(b"ST", page::RUN), Text::new(status, page::RUN)),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"MS", page::RUN),
                            Text::new(
                                format_i32(i32::try_from(audio.elapsed_ms).unwrap_or(i32::MAX)),
                                page::RUN,
                            ),
                        ),
                    ),
                ),
            ),
            Row::new(
                Style::new().gap(12),
                (
                    Column::new(
                        Style::new(),
                        (
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"COL", page::RUN),
                                    Text::new(
                                        format_u16(u16::from(audio.envelope.committed())),
                                        page::RUN,
                                    ),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"RST", page::RUN),
                                    Text::new(format_u16(audio.restarts), page::RUN),
                                ),
                            ),
                        ),
                    ),
                    audio
                        .envelope
                        .clipped()
                        .then(|| Text::new(Msg::Clip.bytes(lang), Style::new().nowrap())),
                ),
            ),
            Either::new(
                fault.is_some(),
                (
                    fault.map(|reason| Text::new(reason.as_bytes(), Style::new().nowrap())),
                    Text::new(Msg::TapRetry.bytes(lang), Style::new().nowrap()),
                ),
                Either::new(
                    audio.phase == AudioPhase::Idle,
                    Text::new(Msg::TapToRec.bytes(lang), Style::new().nowrap()),
                    Paint::new(
                        Style::new().grow(1).stretch(),
                        move |canvas, rect, screen| {
                            let envelope = &state.envelope;
                            sweep::draw(
                                canvas,
                                rect,
                                &envelope.weighted_released_peaks(),
                                &envelope.weighted_rms_columns(),
                                envelope.clipped_age(),
                                screen.probe,
                            );
                        },
                    ),
                ),
            ),
        ))
    }
    fn descriptor() -> super::PageDescriptor {
        // A capture poll closes two envelope columns every 20 ms; at the default step the
        // sweep would hold the executor 40% of the wall time on the S3.
        super::PageDescriptor::new(Self::view)
            .with_repaint_ms(super::REPAINT_FLOOR_MS * 2)
            .with_repaints(super::Repaint::When(audio_moved))
    }
}

fn audio_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.audio.phase != next.audio.phase
        || prev.audio.envelope != next.audio.envelope
        || prev.audio.restarts != next.audio.restarts
        || prev.audio.dba_lsb != next.audio.dba_lsb
}

/// One level row: the decibels and the sound pressure they mean.
fn level(label: &'static [u8], decibels: i16, offset: i16) -> impl Widget {
    Row::new(
        Style::new().gap(4),
        (
            Text::new(label, page::RUN),
            Text::new(format_i32(i32::from(decibels)), page::RUN),
            Text::new(b"DBFS", page::RUN),
            Text::new(format_i32(i32::from(spl(decibels, offset))), page::RUN),
            Text::new(b"SPL", page::RUN),
        ),
    )
}
