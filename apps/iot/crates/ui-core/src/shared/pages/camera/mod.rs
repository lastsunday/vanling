//! The Camera page: the sensor's frame, and the readout drawn over it.

pub use crate::drivers::camera::{CameraSnapshot, WindowGeometry};
pub use crate::light::Rgb;
pub use crate::ui::text::{format_pair, format_u32, write_ratio};
pub use crate::ui::{Children, Either, Row, Style, Text, Ui};

pub use crate::shared::i18n::words::light_mode_word;
pub use crate::shared::i18n::{Lang, Msg};
pub use crate::shared::page::{self, Body, Title};
pub use crate::shared::snapshot::{FrameSnapshot, PageContext};

pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Service};

/// The camera page draws the sensor's frames and its own readout over them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CameraPage;

impl Service for CameraPage {}

impl LocalPage for CameraPage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        Self::frame_root(ctx, ctx.snapshot.camera)
    }

    /// A frame arriving is a data event and not anything a snapshot diff can see. Forcing a
    /// repaint here would ship a full frame that is a copy of the last one — ~15 ms of
    /// blocking SPI.
    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view)
            .with_ground(Some(Rgb(0, 0, 0)))
            .with_camera_frames()
    }
}

impl CameraPage {
    /// The camera's own frame, after the sensor has filled it. The painter calls this outside
    /// the page dispatch, so it captures the context and builds the same tree `root` does.
    pub fn view_frame(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>, readout: CameraSnapshot) {
        let ctx = PageContext::capture(snapshot, ui, true);
        Self::frame_root(&ctx, readout).build(ui);
    }

    pub fn frame_root(ctx: &PageContext<'_>, readout: CameraSnapshot) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let fault = readout.fault;
        let fingerprint = (!readout.starting && fault.is_none())
            .then_some(ctx.frame)
            .flatten();
        Body((
            header(lang, fault, readout.starting),
            Either::new(
                fault.is_some(),
                fault_body(fault, lang),
                live_body(snapshot.lights[0].mode, readout, fingerprint),
            ),
        ))
    }
}

pub fn header(lang: Lang, fault: Option<&'static str>, starting: bool) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    Row::new(
        Style::new().between(),
        (
            Title(t(Msg::CameraTitle)),
            Text::new(
                match (fault, starting) {
                    (Some(_), _) => t(Msg::NoCam),
                    (None, true) => t(Msg::Wait),
                    (None, false) => b"",
                },
                Style::new().nowrap(),
            ),
        ),
    )
}

pub fn fault_body(fault: Option<&'static str>, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    (
        fault.map(|reason| Text::new(reason.as_bytes(), Style::new().nowrap())),
        Text::new(t(Msg::Retrying), Style::new().nowrap()),
    )
}

pub fn live_body(
    light_mode: u8,
    readout: CameraSnapshot,
    fingerprint: Option<u32>,
) -> impl Children {
    let geometry = readout.geometry;
    let counters = readout.counters;
    (
        Either::new(
            geometry.is_some(),
            geometry_rows(geometry),
            bus_row(readout.starting),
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
                Text::new(light_mode_word(light_mode), page::RUN),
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
    )
}

pub fn geometry_rows(geometry: Option<WindowGeometry>) -> impl Children {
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
                    Text::new(format_pair(Some((g.out_width, g.out_height))), page::RUN),
                ),
            )
        }),
        geometry.map(|g| {
            Row::new(
                page::FIELD,
                (
                    Text::new(b"RD", page::RUN),
                    Text::new(format_pair(Some((g.win_width, g.win_height))), page::RUN),
                ),
            )
        }),
    )
}

pub fn bus_row(starting: bool) -> impl Children {
    Either::new(
        starting,
        Row::new(
            page::FIELD,
            (Text::new(b"BUS", page::RUN), Text::new(b"----", page::RUN)),
        ),
        Row::new(
            page::FIELD,
            (Text::new(b"BUS", page::RUN), Text::new(b"NOBUS", page::RUN)),
        ),
    )
}
