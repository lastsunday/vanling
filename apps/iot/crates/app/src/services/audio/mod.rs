//! The Audio page: capture control and the meter the capture's envelope is drawn as.

mod sweep;

#[cfg(test)]
mod tests;

use iot_core::drivers::audio::{dbfs, spl};
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::text::{format_dba, format_i32, format_u16};
use iot_core::ui::{Either, Mount, Row, Style, Text, Ui};

use crate::shared::i18n::Msg;
use crate::shared::intent::{AudioIntent, BusinessIntent, InputIntent};
use crate::shared::model::{AudioPhase, Command, DeviceState, Effects};
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::FrameSnapshot;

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

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        let lang = snapshot.lang;
        let audio = &snapshot.audio;
        let fault = audio.health.fault();
        let offset = ui.screen().spl_offset_db;
        let mut dba = [0u8; 12];
        let dba = format_dba(spl(dbfs(audio.dba_lsb), offset), &mut dba);
        ui.add(Body((
            Row::new(
                Style::new().between(),
                (
                    Title(Msg::AudioTitle.bytes(lang)),
                    Text::new(dba, Style::new().nowrap()),
                ),
            ),
            Mount::new(move |ui: &mut Ui<'_, '_>| {
                level(ui, b"PK", dbfs(audio.envelope.loudest()), offset);
                level(ui, b"RMS", dbfs(audio.envelope.loudest_rms()), offset);
            }),
            Row::new(
                Style::new().between(),
                (
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        page::reading(
                            ui,
                            b"ST",
                            match (fault, audio.phase) {
                                (Some(_), _) => Msg::NoIn.bytes(lang),
                                (None, AudioPhase::Idle) => Msg::Idle.bytes(lang),
                                (None, AudioPhase::Recording) => Msg::Recording.bytes(lang),
                                (None, AudioPhase::Stopped) => Msg::Stopped.bytes(lang),
                            },
                        );
                    }),
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        page::reading(
                            ui,
                            b"MS",
                            format_i32(
                                i32::try_from(audio.elapsed_ms).unwrap_or(i32::MAX),
                                &mut [0u8; 12],
                            ),
                        );
                    }),
                ),
            ),
            Row::new(
                Style::new().gap(12),
                (
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        page::reading(
                            ui,
                            b"COL",
                            format_u16(u16::from(audio.envelope.committed()), &mut [0u8; 6]),
                        );
                        page::reading(ui, b"RST", format_u16(audio.restarts, &mut [0u8; 6]));
                    }),
                    audio
                        .envelope
                        .clipped()
                        .then(|| Text::new(Msg::Clip.bytes(lang), Style::new().nowrap())),
                ),
            ),
            Either::pick(
                fault.is_some(),
                || {
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        if let Some(reason) = fault {
                            ui.add(Text::new(reason.as_bytes(), Style::new()));
                        }
                        ui.add(Text::new(Msg::TapRetry.bytes(lang), Style::new().nowrap()));
                    })
                },
                || {
                    Either::pick(
                        audio.phase == AudioPhase::Idle,
                        || Text::new(Msg::TapToRec.bytes(lang), Style::new().nowrap()),
                        || {
                            Mount::new(move |ui: &mut Ui<'_, '_>| {
                                let audio = snapshot.audio;
                                ui.custom(
                                    Style::new().grow(1).stretch(),
                                    move |canvas, rect, screen| {
                                        let envelope = &audio.envelope;
                                        sweep::draw(
                                            canvas,
                                            rect,
                                            &envelope.weighted_released_peaks(),
                                            &envelope.weighted_rms_columns(),
                                            envelope.clipped_age(),
                                            screen.probe,
                                        );
                                    },
                                );
                            })
                        },
                    )
                },
            ),
        )));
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
fn level(ui: &mut Ui<'_, '_>, label: &[u8], decibels: i16, offset: i16) {
    let mut buf = [0u8; 48];
    let take = label.len().min(page::LABEL_BYTES);
    buf[..take].copy_from_slice(&label[..take]);
    let mut end = take;
    while end < page::LABEL_BYTES {
        buf[end] = b' ';
        end += 1;
    }
    end = append(&mut buf, end, b" ");
    end = append(
        &mut buf,
        end,
        format_i32(i32::from(decibels), &mut [0u8; 12]),
    );
    end = append(&mut buf, end, b" DBFS ");
    end = append(
        &mut buf,
        end,
        format_i32(i32::from(spl(decibels, offset)), &mut [0u8; 12]),
    );
    end = append(&mut buf, end, b" SPL");
    ui.text(&buf[..end], Style::new().nowrap());
}

fn append(buf: &mut [u8], at: usize, run: &[u8]) -> usize {
    let end = (at + run.len()).min(buf.len());
    let take = end - at;
    buf[at..end].copy_from_slice(&run[..take]);
    end
}
