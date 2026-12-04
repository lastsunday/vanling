//! The Attitude page: the motion sample, its estimator, and the dial the tilt is drawn as.

#[cfg(test)]
mod tests;

use iot_core::drivers::motion::{MotionCapabilities, MotionSample};
use iot_core::horizon::{SCALE, horizon};
use iot_core::ui::text::{format_i32, format_tenths, format_u16};
use iot_core::ui::{Canvas, Column, Either, Mount, Rect, Row, Stack, Style, Ui};

use crate::shared::i18n::Msg;
use crate::shared::i18n::words::NOT_AVAILABLE;
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::ui::widgets::paint;

/// The dial's box in the page's bottom-right corner.
const DIAL: i16 = 96;
const DIAL_TAG: u16 = 1;

/// The attitude dial reads the motion sample and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttitudePage;

impl super::Service for AttitudePage {}

impl super::LocalPage for AttitudePage {
    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        let lang = snapshot.lang;
        let sample = snapshot.motion;
        ui.add(Body((
            Title(Msg::AttitudeTitle.bytes(lang)),
            Either::pick(
                sample.is_none(),
                || {
                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                        page::reading(ui, b"ERR", Msg::Wait.bytes(lang));
                    })
                },
                || {
                    let sample = sample.unwrap_or_default();
                    Either::pick(
                        !sample.valid,
                        || {
                            Mount::new(move |ui: &mut Ui<'_, '_>| {
                                page::reading(ui, b"ERR", Msg::ReadFailed.bytes(lang));
                            })
                        },
                        || {
                            Stack::new(
                                Style::new().grow(1),
                                (
                                    Row::new(
                                        Style::new().gap(8),
                                        (
                                            Column::new(
                                                Style::new().width(page::READING),
                                                Mount::new(move |ui: &mut Ui<'_, '_>| {
                                                    axes(ui, &sample);
                                                }),
                                            ),
                                            Column::new(
                                                Style::new().width(page::READING),
                                                Mount::new(move |ui: &mut Ui<'_, '_>| {
                                                    estimator(ui, &sample);
                                                    counters(ui, snapshot, 0, 7);
                                                }),
                                            ),
                                            Column::new(
                                                Style::new().width(page::READING),
                                                Mount::new(move |ui: &mut Ui<'_, '_>| {
                                                    counters(ui, snapshot, 7, MOTION_SEMANTIC_ROWS);
                                                }),
                                            ),
                                        ),
                                    ),
                                    Mount::new(move |ui: &mut Ui<'_, '_>| {
                                        paint(
                                            ui,
                                            Style::new()
                                                .absolute()
                                                .right(page::MARGIN)
                                                .bottom(0)
                                                .size(DIAL, DIAL)
                                                .tag(DIAL_TAG),
                                            move |canvas, rect, _| {
                                                if sample.valid {
                                                    draw_horizon(canvas, rect, &sample);
                                                }
                                            },
                                        );
                                    }),
                                ),
                            )
                        },
                    )
                },
            ),
        )));
    }
    fn descriptor() -> super::PageDescriptor {
        super::PageDescriptor::new(Self::view).with_repaints(super::Repaint::Always)
    }
}

fn axes(ui: &mut Ui<'_, '_>, sample: &MotionSample) {
    for (group, prefix) in (*b"AMGDR").into_iter().enumerate() {
        for axis in 0..3 {
            let mut buf = [0u8; 12];
            let value: &[u8] = match group {
                0 => format_i32(i32::from(sample.raw_accel[axis]), &mut buf),
                1 => format_i32(sample.accel_mg[axis], &mut buf),
                2 => format_i32(i32::from(sample.raw_gyro[axis]), &mut buf),
                3 => format_tenths(sample.gyro_dps_x10[axis], &mut buf),
                _ => format_tenths(i32::from(sample.tilt_deg_x10[axis]), &mut buf),
            };
            let label = [prefix, b'0' + axis as u8];
            page::reading(ui, &label, value);
        }
    }
}

fn estimator(ui: &mut Ui<'_, '_>, sample: &MotionSample) {
    let counters: [(&[u8], i32); 4] = [
        (b"ST", i32::from(sample.status)),
        (b"LR", sample.gravity_deviation_mg),
        (b"SR", sample.shake_residual_mg),
        (b"TR", sample.tap_residual_mg),
    ];
    for (label, value) in counters {
        if label == b"ST" {
            page::reading(
                ui,
                label,
                format_u16(u16::from(sample.status), &mut [0u8; 6]),
            );
        } else {
            page::reading(ui, label, format_i32(value, &mut [0u8; 12]));
        }
    }
}

fn counters(ui: &mut Ui<'_, '_>, snapshot: &FrameSnapshot, first: usize, last: usize) {
    let rows: [(&[u8], MotionCapabilities, u16); MOTION_SEMANTIC_ROWS] = [
        (
            b"TAP".as_slice(),
            MotionCapabilities::TAP,
            snapshot.motion_counts.taps,
        ),
        (
            b"2T".as_slice(),
            MotionCapabilities::TAP,
            snapshot.motion_counts.double_taps,
        ),
        (
            b"3T".as_slice(),
            MotionCapabilities::TAP,
            snapshot.motion_counts.triple_taps,
        ),
        (
            b"STL".as_slice(),
            MotionCapabilities::STILL,
            snapshot.motion_counts.still,
        ),
        (
            b"MOV".as_slice(),
            MotionCapabilities::MOVING,
            snapshot.motion_counts.moving,
        ),
        (
            b"ACT".as_slice(),
            MotionCapabilities::ACTIVITY,
            snapshot.motion_counts.activity,
        ),
        (
            b"STP".as_slice(),
            MotionCapabilities::STEP,
            snapshot.motion_counts.steps,
        ),
        (
            b"TIN".as_slice(),
            MotionCapabilities::TILT,
            snapshot.motion_counts.tilt_enters,
        ),
        (
            b"TOX".as_slice(),
            MotionCapabilities::TILT,
            snapshot.motion_counts.tilt_exits,
        ),
        (
            b"SHK".as_slice(),
            MotionCapabilities::SHAKE,
            snapshot.motion_counts.shakes,
        ),
        (
            b"LFT".as_slice(),
            MotionCapabilities::LIFT_PLACE,
            snapshot.motion_counts.lifts,
        ),
        (
            b"PLC".as_slice(),
            MotionCapabilities::LIFT_PLACE,
            snapshot.motion_counts.places,
        ),
        (
            b"PRT".as_slice(),
            MotionCapabilities::POSTURE,
            snapshot.motion_counts.portraits,
        ),
        (
            b"LND".as_slice(),
            MotionCapabilities::POSTURE,
            snapshot.motion_counts.landscapes,
        ),
    ];
    for (label, capability, count) in &rows[first..last] {
        let mut buf = [0u8; 6];
        let value: &[u8] = if snapshot.motion_caps.contains(*capability) {
            format_u16(*count, &mut buf)
        } else {
            NOT_AVAILABLE
        };
        page::reading(ui, label, value);
    }
}

fn draw_horizon(canvas: &mut Canvas<'_>, rect: Rect, sample: &MotionSample) {
    let geo = horizon(sample.tilt_deg_x10[0], sample.tilt_deg_x10[1]);
    let cx = rect.x as isize + rect.w as isize / 2;
    let cy = rect.y as isize + rect.h as isize / 2;
    let r = (rect.w.min(rect.h) as isize / 2 - 2).max(1);
    canvas.draw_circle(cx, cy, r);
    canvas.draw_line(cx - 4, cy - r + 2, cx + 4, cy - r + 2);
    canvas.draw_line(cx - 10, cy, cx + 10, cy);
    let scale = SCALE as isize;
    let (hx, hy) = (
        geo.unit.0 as isize * r / scale,
        geo.unit.1 as isize * r / scale,
    );
    let offset = geo.offset as isize * r / scale;
    if let Some((a, b)) = chord(hx, hy, offset, r - 1) {
        canvas.draw_line(cx + a.0, cy + offset + a.1, cx + b.0, cy + offset + b.1);
    }
}

/// Both ends of the horizon's chord, as offsets from the line's base point. The line runs
/// through the base point along `(hx, hy)`; where it crosses the circle is the roots of
/// `|base + s·(hx, hy)|² = r²`. `None` when the line misses the circle.
fn chord(
    hx: isize,
    hy: isize,
    offset: isize,
    r: isize,
) -> Option<((isize, isize), (isize, isize))> {
    let (hx, hy, o) = (hx as i64, hy as i64, offset as i64);
    let rr = hx * hx + hy * hy;
    let r = i64::from(r.max(1) as i32);
    let disc = rr * (r * r - o * o) + o * o * hy * hy;
    if rr == 0 || disc <= 0 {
        return None;
    }
    let root = (disc as u64).isqrt() as i64;
    let end = |sign: i64| {
        let along = sign * root - o * hy;
        ((hx * along / rr) as isize, (hy * along / rr) as isize)
    };
    Some((end(1), end(-1)))
}

const MOTION_SEMANTIC_ROWS: usize = 14;
