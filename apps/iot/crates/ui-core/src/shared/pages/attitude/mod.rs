//! The Attitude page: the motion sample, its estimator, and the dial the tilt is drawn as.

pub use crate::drivers::motion::{MotionCapabilities, MotionSample};
pub use crate::horizon::{SCALE, horizon};
pub use crate::ui::panel::LINE;
pub use crate::ui::text::{Fmt, format_i32, format_tenths, format_u16};
pub use crate::ui::{Canvas, Children, Column, Each, Either, Rect, Row, Stack, Style, Text};

pub use crate::shared::i18n::Msg;
pub use crate::shared::i18n::words::NOT_AVAILABLE;
pub use crate::shared::page::{self, Body, Title};
pub use crate::shared::snapshot::{FrameSnapshot, PageContext};
pub use crate::shared::ui::widgets::Paint;

pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, Service};

/// The dial's box in the page's bottom-right corner: eight line boxes square.
pub const DIAL: i16 = 8 * LINE as i16;

const _: () = assert!(DIAL == 96);
pub const DIAL_TAG: u16 = 1;

/// The attitude dial reads the motion sample and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttitudePage;

impl Service for AttitudePage {}

impl LocalPage for AttitudePage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let sample = snapshot.motion;
        let error: Option<&'static [u8]> = match sample {
            None => Some(t(Msg::Wait)),
            Some(sample) if !sample.valid => Some(t(Msg::ReadFailed)),
            Some(_) => None,
        };
        Body((
            Title(t(Msg::AttitudeTitle)),
            Either::new(
                error.is_some(),
                error.map(|reason| {
                    Row::new(
                        page::FIELD,
                        (Text::new(b"ERR", page::RUN), Text::new(reason, page::RUN)),
                    )
                }),
                {
                    let sample = sample.unwrap_or_default();
                    Stack::new(
                        Style::new().grow(1),
                        (
                            Row::new(
                                Style::new().gap(8),
                                (
                                    Column::new(Style::new().width(page::FIELD_W), axes(sample)),
                                    Column::new(
                                        Style::new().width(page::FIELD_W),
                                        (estimator(sample), counters(snapshot, 0, 7)),
                                    ),
                                    Column::new(
                                        Style::new().width(page::FIELD_W),
                                        counters(snapshot, 7, MOTION_SEMANTIC_ROWS),
                                    ),
                                ),
                            ),
                            Paint::new(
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
                            ),
                        ),
                    )
                },
            ),
        ))
    }
    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::When(attitude_moved))
    }
}

/// The page draws the motion sample and its counters, not the rest of the snapshot.
pub fn attitude_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.motion != next.motion
        || prev.motion_counts != next.motion_counts
        || prev.motion_caps != next.motion_caps
}

pub fn axes(sample: MotionSample) -> impl Children {
    Each::new(
        (*b"AMGDR").into_iter().enumerate(),
        move |(group, prefix)| {
            Each::new(0..3usize, move |axis| {
                let value: Fmt<12> = match group {
                    0 => format_i32(i32::from(sample.raw_accel[axis])).widened(),
                    1 => format_i32(sample.accel_mg[axis]).widened(),
                    2 => format_i32(i32::from(sample.raw_gyro[axis])).widened(),
                    3 => format_tenths(sample.gyro_dps_x10[axis]).widened(),
                    _ => format_tenths(i32::from(sample.tilt_deg_x10[axis])).widened(),
                };
                Row::new(
                    page::FIELD,
                    (
                        Text::new([prefix, b'0' + axis as u8], page::RUN),
                        Text::new(value, page::VALUE),
                    ),
                )
            })
        },
    )
}

pub fn estimator(sample: MotionSample) -> impl Children {
    let rows: [(&[u8], Fmt<12>); 4] = [
        (b"ST", format_u16(u16::from(sample.status)).widened()),
        (b"LR", format_i32(sample.gravity_deviation_mg).widened()),
        (b"SR", format_i32(sample.shake_residual_mg).widened()),
        (b"TR", format_i32(sample.tap_residual_mg).widened()),
    ];
    Each::new(rows, |(label, value)| {
        Row::new(
            page::FIELD,
            (Text::new(label, page::RUN), Text::new(value, page::VALUE)),
        )
    })
}

pub fn counters(snapshot: &FrameSnapshot, first: usize, last: usize) -> impl Children {
    let caps = snapshot.motion_caps;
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
    Each::new(first..last, move |index| {
        let (label, capability, count) = rows[index];
        let value: Fmt<12> = if caps.contains(capability) {
            format_u16(count).widened()
        } else {
            Fmt::from_run(NOT_AVAILABLE)
        };
        Row::new(
            page::FIELD,
            (Text::new(label, page::RUN), Text::new(value, page::VALUE)),
        )
    })
}

pub fn draw_horizon(canvas: &mut Canvas<'_>, rect: Rect, sample: &MotionSample) {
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
pub fn chord(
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

pub const MOTION_SEMANTIC_ROWS: usize = 14;
