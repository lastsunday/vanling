//! The Camera page: the sensor's frame, and the readout drawn over it.

#[cfg(test)]
mod tests;

use iot_core::drivers::camera::CameraSnapshot;
use iot_core::light::Rgb;
use iot_core::ui::text::{format_pair, format_u32, frame_fingerprint, write_ratio};
use iot_core::ui::{Either, Row, Style, Text, Ui};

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
        let geometry = readout.geometry;
        let counters = readout.counters;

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
            Either::new(
                fault.is_some(),
                (
                    fault.map(|reason| Text::new(reason.as_bytes(), Style::new().nowrap())),
                    Text::new(Msg::Retrying.bytes(lang), Style::new().nowrap()),
                ),
                (
                    Either::new(
                        geometry.is_some(),
                        (
                            geometry.map(|g| {
                                Row::new(
                                    page::FIELD,
                                    (
                                        Text::new(b"WIN", page::RUN),
                                        Text::new(write_ratio(g.subsample), page::RUN),
                                    ),
                                )
                            }),
                            geometry.map(|g| {
                                Row::new(
                                    page::FIELD,
                                    (
                                        Text::new(b"OUT", page::RUN),
                                        Text::new(
                                            format_pair(Some((g.out_width, g.out_height))),
                                            page::RUN,
                                        ),
                                    ),
                                )
                            }),
                            geometry.map(|g| {
                                Row::new(
                                    page::FIELD,
                                    (
                                        Text::new(b"RD", page::RUN),
                                        Text::new(
                                            format_pair(Some((g.win_width, g.win_height))),
                                            page::RUN,
                                        ),
                                    ),
                                )
                            }),
                        ),
                        Either::new(
                            readout.starting,
                            Row::new(
                                page::FIELD,
                                (Text::new(b"BUS", page::RUN), Text::new(b"----", page::RUN)),
                            ),
                            Row::new(
                                page::FIELD,
                                (Text::new(b"BUS", page::RUN), Text::new(b"NOBUS", page::RUN)),
                            ),
                        ),
                    ),
                    Text::new(b"", Style::new()),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"FRM", page::RUN),
                            Text::new(format_u32(counters.frames), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"RM", page::RUN),
                            Text::new(format_u32(counters.restarts), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"MOD", page::RUN),
                            Text::new(light_mode_word(snapshot.lights[0].mode), page::RUN),
                        ),
                    ),
                    fingerprint.map(|fingerprint| {
                        Row::new(
                            page::FIELD,
                            (
                                Text::new(b"FP", page::RUN),
                                Text::new(format_u32(fingerprint), page::RUN),
                            ),
                        )
                    }),
                ),
            ),
        )));
    }
}
