//! The Camera page: the sensor's frame, and the readout drawn over it.

#[cfg(test)]
mod tests;

use iot_core::drivers::camera::CameraSnapshot;
use iot_core::light::Rgb;
use iot_core::ui::text::{format_pair, format_u32, frame_fingerprint, write_ratio};
use iot_core::ui::{Style, Ui};

use crate::shared::i18n::Msg;
use crate::shared::i18n::words::light_mode_word;
use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page;
use crate::shared::snapshot::FrameSnapshot;

/// The camera page draws the sensor's frames and its own readout over them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CameraPage;

impl super::Service for CameraPage {}

impl super::LocalPage for CameraPage {
    fn on_input(
        &mut self,
        _op: &InputIntent,
        _state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        None
    }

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

        page::body(ui, |ui| {
            ui.row(Style::new().between(), |ui| {
                page::title(ui, Msg::CameraTitle.bytes(lang));
                match (fault, readout.starting) {
                    (Some(_), _) => ui.text(Msg::NoCam.bytes(lang), Style::new().nowrap()),
                    (None, true) => ui.text(Msg::Wait.bytes(lang), Style::new().nowrap()),
                    (None, false) => ui.text(b"", Style::new()),
                };
            });
            if fault.is_none() {
                if let Some(geometry) = readout.geometry {
                    page::reading(ui, b"WIN", write_ratio(&mut [0u8; 6], geometry.subsample));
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
                ui.text(b"", Style::new());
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
                if let Some(fingerprint) = fingerprint {
                    page::reading(ui, b"FP", format_u32(fingerprint, &mut [0u8; 12]));
                }
            } else if let Some(reason) = fault {
                ui.text(reason.as_bytes(), Style::new().nowrap());
                ui.text(Msg::Retrying.bytes(lang), Style::new().nowrap());
            }
        });
    }
}
