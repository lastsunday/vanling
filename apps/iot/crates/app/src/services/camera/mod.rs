//! The Camera page: the sensor's frame, and the readout drawn over it.

#[cfg(test)]
mod tests;

use iot_core::drivers::camera::CameraSnapshot;
use iot_core::light::Rgb;
use iot_core::ui::text::{format_pair, format_u32, frame_fingerprint, write_ratio};
use iot_core::ui::{Either, Mount, Row, Style, Text, Ui};

use crate::shared::i18n::Msg;
use crate::shared::i18n::words::light_mode_word;
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::FrameSnapshot;

/// The camera page draws the sensor's frames and its own readout over them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CameraPage;

impl super::Service for CameraPage {}

impl super::LocalPage for CameraPage {
    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        Self::view_frame(snapshot, ui, CameraSnapshot::STARTING);
    }

    /// A frame arriving is a data event and not anything a snapshot diff can see. Forcing a
    /// repaint here would ship a full frame that is a copy of the last one — ~15 ms of
    /// blocking SPI.
    fn descriptor() -> super::PageDescriptor {
        super::PageDescriptor::new(Self::view)
            .with_ground(Some(Rgb(0, 0, 0)))
            .with_camera_frames()
    }
}

impl CameraPage {
    /// The camera's own frame, after the sensor has filled it.
    pub(crate) fn view_frame(
        snapshot: &FrameSnapshot,
        ui: &mut Ui<'_, '_>,
        readout: CameraSnapshot,
    ) {
        let lang = snapshot.lang;
        let fault = readout.fault;
        let fingerprint = (!readout.starting && fault.is_none())
            .then(|| ui.canvas().map(|canvas| frame_fingerprint(canvas.frame())))
            .flatten();

        ui.add(Body((
            Row::new(
                Style::new().between(),
                (
                    Title(Msg::CameraTitle.bytes(lang)),
                    Text::new(
                        match (fault, readout.starting) {
                            (Some(_), _) => Msg::NoCam.bytes(lang),
                            (None, true) => Msg::Wait.bytes(lang),
                            (None, false) => b"",
                        },
                        Style::new().nowrap(),
                    ),
                ),
            ),
            Either::pick(
                fault.is_some(),
                || {
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        if let Some(reason) = fault {
                            ui.add(Text::new(reason.as_bytes(), Style::new().nowrap()));
                        }
                        ui.add(Text::new(Msg::Retrying.bytes(lang), Style::new().nowrap()));
                    })
                },
                || {
                    (
                        Mount::new(move |ui: &mut Ui<'_, '_>| {
                            if let Some(geometry) = readout.geometry {
                                page::reading(
                                    ui,
                                    b"WIN",
                                    write_ratio(&mut [0u8; 6], geometry.subsample),
                                );
                                page::reading(
                                    ui,
                                    b"OUT",
                                    format_pair(
                                        Some((geometry.out_width, geometry.out_height)),
                                        &mut [0u8; 12],
                                    ),
                                );
                                page::reading(
                                    ui,
                                    b"RD",
                                    format_pair(
                                        Some((geometry.win_width, geometry.win_height)),
                                        &mut [0u8; 12],
                                    ),
                                );
                            } else if readout.starting {
                                page::reading(ui, b"BUS", b"----");
                            } else {
                                page::reading(ui, b"BUS", b"NOBUS");
                            }
                        }),
                        Text::new(b"", Style::new()),
                        Mount::new(move |ui: &mut Ui<'_, '_>| {
                            page::reading(
                                ui,
                                b"FRM",
                                format_u32(readout.counters.frames, &mut [0u8; 12]),
                            );
                            page::reading(
                                ui,
                                b"RM",
                                format_u32(readout.counters.restarts, &mut [0u8; 12]),
                            );
                            page::reading(ui, b"MOD", light_mode_word(snapshot.lights[0].mode));
                        }),
                        fingerprint.map(|fingerprint| {
                            Mount::new(move |ui: &mut Ui<'_, '_>| {
                                page::reading(ui, b"FP", format_u32(fingerprint, &mut [0u8; 12]));
                            })
                        }),
                    )
                },
            ),
        )));
    }
}
