//! The Input page: the debug overlay over an empty ground, and nothing on a release build.

use crate::shared::i18n::words::light_mode_word;
use crate::shared::page::{self, Body};
use crate::shared::snapshot::FrameSnapshot;
use iot_core::drivers::input::{FINGER_LONG_PRESS, FINGER_SWIPE, FINGER_TAP};
use iot_core::light::{MODE_BREATH, MODE_SOLID, Rgb, brightness_of, rgb_hue};
use iot_core::ui::text::{Fmt, format_pair, format_u16};
use iot_core::ui::{Children, Column, Each, Either, Row, Style, Text, Ui};

/// The Input page owns no state: the debug overlay is its whole view, and it answers no gesture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputPage;

impl super::Service for InputPage {}

impl super::LocalPage for InputPage {
    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        if !ui.screen().debug {
            return;
        }
        let instance = ui.screen().instance;
        let light = snapshot.lights[usize::from(instance)];
        let live = if light.mode == MODE_BREATH {
            let color = ui
                .canvas()
                .and_then(|canvas| canvas.ground())
                .unwrap_or(Rgb(0, 0, 0));
            (brightness_of(color), rgb_hue(color))
        } else {
            (light.brightness, light.hue)
        };
        ui.add(Body(overlay(snapshot, live, instance)));
    }

    fn descriptor() -> super::PageDescriptor {
        super::PageDescriptor::new(Self::view).with_repaints(super::Repaint::Overlay)
    }
}

fn direction_arrow(dir: u8) -> u8 {
    match dir {
        0 => b'-',
        d @ 1..=9 => b'0' + d,
        _ => b'-',
    }
}

fn gesture_glyph(kind: u8) -> u8 {
    match kind {
        FINGER_TAP => b'1',
        FINGER_LONG_PRESS => b'2',
        FINGER_SWIPE => b'3',
        _ => b'-',
    }
}

fn overlay(snapshot: &FrameSnapshot, live: (u8, u8), instance: u8) -> impl Children {
    let touch = snapshot.touch;
    let light = snapshot.lights[usize::from(instance)];
    Row::new(
        Style::new().gap(8),
        (
            Column::new(
                Style::new().grow(1),
                (
                    Each::new(
                        [
                            (b"GST".as_slice(), u16::from(touch.ghost)),
                            (b"2F".as_slice(), u16::from(touch.two_finger_runs)),
                            (b"PRS".as_slice(), u16::from(touch.presses)),
                            (b"TAP".as_slice(), u16::from(touch.taps)),
                            (b"LNG".as_slice(), u16::from(touch.long_presses)),
                            (b"SWP".as_slice(), u16::from(touch.swipes)),
                        ],
                        |(label, value)| {
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(label, page::RUN),
                                    Text::new(format_u16(value), page::RUN),
                                ),
                            )
                        },
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"DIR", page::RUN),
                            Row::new(
                                Style::new().gap(2),
                                (
                                    Text::new([direction_arrow(touch.last_swipe_dir)], page::RUN),
                                    Text::new(format_u16(touch.last_swipe_dist), page::RUN),
                                ),
                            ),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"XY", page::RUN),
                            Text::new(format_pair(touch.last_gesture_origin), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"XY2", page::RUN),
                            Text::new(format_pair(touch.last_gesture_end), page::RUN),
                        ),
                    ),
                ),
            ),
            Column::new(
                Style::new().grow(1),
                Each::new(
                    [["P0", "P0G", "P0D", "P0V"], ["P1", "P1G", "P1D", "P1V"]]
                        .into_iter()
                        .enumerate(),
                    move |(slot, labels): (usize, [&'static str; 4])| {
                        let last = touch.finger[slot];
                        let value = if last.kind == 0 {
                            Fmt::from_run(b"-")
                        } else {
                            format_u16(last.value)
                        };
                        (
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(labels[0].as_bytes(), page::RUN),
                                    Text::new(format_pair(touch.points[slot]), page::RUN),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(labels[1].as_bytes(), page::RUN),
                                    Text::new([gesture_glyph(last.kind)], page::RUN),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(labels[2].as_bytes(), page::RUN),
                                    Text::new(value, page::RUN),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(labels[3].as_bytes(), page::RUN),
                                    Text::new([direction_arrow(touch.live_dir[slot])], page::RUN),
                                ),
                            ),
                        )
                    },
                ),
            ),
            Column::new(
                Style::new().grow(1),
                (
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"CHP", page::RUN),
                            Text::new(format_u16(u16::from(touch.chip_gesture_id)), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"FRM", page::RUN),
                            Text::new(format_u16(touch.frames), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"MOD", page::RUN),
                            Text::new(light_mode_word(light.mode), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(b"BRI", page::RUN),
                            Text::new(format_u16(u16::from(live.0)), page::RUN),
                        ),
                    ),
                    Either::new(
                        light.mode == MODE_BREATH,
                        (
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"LOHI", page::RUN),
                                    Text::new(
                                        format_pair(Some((
                                            u16::from(light.breath.min_brightness),
                                            u16::from(light.breath.max_brightness),
                                        ))),
                                        page::RUN,
                                    ),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"PER", page::RUN),
                                    Text::new(format_u16(light.breath.period_ms), page::RUN),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"HUE", page::RUN),
                                    Text::new(format_u16(u16::from(live.1)), page::RUN),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"HPR", page::RUN),
                                    Text::new(format_u16(light.breath.hue_period_ms), page::RUN),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"SPN", page::RUN),
                                    Text::new(
                                        format_u16(u16::from(light.breath.hue_span)),
                                        page::RUN,
                                    ),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"GRP", page::RUN),
                                    Text::new(
                                        format_u16(u16::from(light.breath.group_len)),
                                        page::RUN,
                                    ),
                                ),
                            ),
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"SAT", page::RUN),
                                    Text::new(
                                        format_u16(u16::from(light.breath.saturation)),
                                        page::RUN,
                                    ),
                                ),
                            ),
                        ),
                        Either::new(
                            light.mode == MODE_SOLID,
                            Row::new(
                                page::FIELD,
                                (
                                    Text::new(b"HUE", page::RUN),
                                    Text::new(format_u16(u16::from(live.1)), page::RUN),
                                ),
                            ),
                            (),
                        ),
                    ),
                ),
            ),
        ),
    )
}
