//! A month grid: seven columns, six rows, every geometry derived from the rect it is given.
//!
//! Drawing and hit testing share [`Metrics`], so the cell a finger lands on is the cell drawn.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::{LINE, TOUCH_MIN};
use iot_core::ui::text::format_u16;
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::model::{days_in_month, first_weekday};
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{id, tap};

use super::paint_state;

pub const COLUMNS: usize = 7;
pub const ROWS: usize = 6;
pub const GAP: i16 = 1;
pub const HEADER_H: i16 = LINE as i16;
pub const MIN_CELL: i16 = 2 * LINE as i16 + 4;
pub const MAX_CELL: i16 = 4 * LINE as i16;

const _: () = assert!(HEADER_H == 12 && MIN_CELL == 28 && MAX_CELL == 48);
pub const MIN_WIDTH: i16 = COLUMNS as i16 * MIN_CELL + (COLUMNS as i16 - 1) * GAP;
pub const MIN_HEIGHT: i16 = HEADER_H + ROWS as i16 * MIN_CELL;

/// The grid's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Calendar as u16;

/// Six full-height rows under the weekday header; the width is the panel's.
pub const HEIGHT: i16 = HEADER_H + ROWS as i16 * TOUCH_MIN as i16;

const WEEKDAYS: [u8; COLUMNS] = *b"MTWTFSS";

/// The grid as the page declares it: the month it shows and the day it marks.
pub struct Calendar {
    tag: u16,
    width: i16,
    year: u16,
    month: u8,
    day: u8,
}

impl Calendar {
    pub const fn new(tag: u16, year: u16, month: u8, day: u8) -> Self {
        Self {
            tag,
            width: MIN_WIDTH,
            year,
            month,
            day,
        }
    }

    /// Fills the page's content column instead of the grid's own minimum.
    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl Widget for Calendar {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let state =
            (u32::from(self.year) << 16) | (u32::from(self.month) << 8) | u32::from(self.day);
        paint_state(
            ui,
            Style::new()
                .width(self.width)
                .height(HEIGHT)
                .tag(self.tag)
                .interact(role::CALENDAR, self.year, u16::from(self.month)),
            state,
            move |canvas, rect, theme| {
                draw(canvas, rect, self.year, self.month, Some(self.day), theme);
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub header_h: i16,
    pub cell_w: i16,
    pub cell_h: i16,
    pub gap: i16,
    pub left: i32,
    pub top: i32,
}

pub fn metrics(rect: Rect) -> Metrics {
    let gap = GAP;
    let cell_w = ((rect.w - i32::from(gap) * (COLUMNS as i32 - 1)) / COLUMNS as i32)
        .clamp(1, i32::from(MAX_CELL)) as i16;
    let cell_h =
        ((rect.h - i32::from(HEADER_H)) / ROWS as i32).clamp(1, i32::from(MAX_CELL)) as i16;
    let grid_w = COLUMNS as i32 * i32::from(cell_w) + (COLUMNS as i32 - 1) * i32::from(gap);
    let grid_h = i32::from(HEADER_H) + ROWS as i32 * i32::from(cell_h);
    Metrics {
        header_h: HEADER_H,
        cell_w,
        cell_h,
        gap,
        left: rect.x + (rect.w - grid_w) / 2,
        top: rect.y + (rect.h - grid_h) / 2,
    }
}

/// Whether the rect can hold a comfortable cell in both axes.
pub fn fits(rect: Rect) -> bool {
    let m = metrics(rect);
    m.cell_w >= MIN_CELL && m.cell_h >= MIN_CELL
}

pub fn cell_rect(rect: Rect, index: u8) -> Rect {
    let m = metrics(rect);
    let column = i32::from(index % COLUMNS as u8);
    let row = i32::from(index / COLUMNS as u8);
    Rect::new(
        m.left + column * (i32::from(m.cell_w) + i32::from(m.gap)),
        m.top + i32::from(m.header_h) + row * i32::from(m.cell_h),
        i32::from(m.cell_w),
        i32::from(m.cell_h),
    )
}

/// The day a panel point picks, or `None` on the header, a gap, or a blank cell.
/// The day a tap asks for, when the frame's role carries the month it shows.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    tap(gesture, |x, y| {
        day_at(hit.rect, hit.interaction.a, hit.interaction.b as u8, x, y)
    })
    .map(|value| GestureIntent::Tap {
        id: finger,
        tag: hit.tag,
        value: u16::from(value),
        rect: hit.rect,
    })
}

pub fn day_at(rect: Rect, year: u16, month: u8, x: i32, y: i32) -> Option<u8> {
    let m = metrics(rect);
    let top = m.top + i32::from(m.header_h);
    let pitch = i32::from(m.cell_w + m.gap);
    let bottom = top + ROWS as i32 * i32::from(m.cell_h);
    if x < m.left
        || x >= m.left + COLUMNS as i32 * pitch - i32::from(m.gap)
        || y < top
        || y >= bottom
    {
        return None;
    }
    if (x - m.left) % pitch >= i32::from(m.cell_w) {
        return None;
    }
    let index = (y - top) / i32::from(m.cell_h) * COLUMNS as i32 + (x - m.left) / pitch;
    let day = index - i32::from(first_weekday(year, month)) + 1;
    (1..=i32::from(days_in_month(year, month)))
        .contains(&day)
        .then_some(day as u8)
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    year: u16,
    month: u8,
    selected: Option<u8>,
    theme: &Theme,
) {
    let m = metrics(rect);
    canvas.set_color(Some(theme.muted));
    for (column, letter) in WEEKDAYS.iter().enumerate() {
        let cell = cell_rect(rect, u8::try_from(column).unwrap_or(0));
        let glyph = [*letter];
        let width = canvas.measure(&glyph) as i32;
        canvas.draw_text(
            &glyph,
            (cell.x + (cell.w - width) / 2).max(0) as usize,
            m.top.max(0) as usize,
        );
    }
    let first = i32::from(first_weekday(year, month));
    let days = i32::from(days_in_month(year, month));
    for day in 1..=days {
        let index = first + day - 1;
        let cell = cell_rect(rect, u8::try_from(index).unwrap_or(0));
        let picked = selected == Some(day as u8);
        if picked {
            canvas.set_color(Some(theme.accent));
            canvas.fill_round_rect(cell, 4);
        }
        let text = format_u16(day as u16);
        let width = canvas.measure(&text) as i32;
        canvas.set_color(Some(if picked {
            theme.on_accent
        } else {
            theme.foreground
        }));
        canvas.draw_text(
            &text,
            (cell.x + (cell.w - width) / 2).max(0) as usize,
            (cell.y + (cell.h - 12) / 2).max(0) as usize,
        );
    }
    canvas.set_color(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [Rect; 4] = [
        Rect::new(10, 20, 306, HEIGHT as i32),
        Rect::new(0, 0, 300, 204),
        Rect::new(0, 0, 700, 500),
        Rect::new(0, 0, 202, 180),
    ];

    #[test]
    fn the_gregorian_month_length_and_leap_rule_hold() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(2026, 11), 30);
        assert_eq!(days_in_month(2026, 12), 31);
    }

    #[test]
    fn the_first_weekday_is_monday_zero() {
        assert_eq!(first_weekday(2026, 11), 6, "2026-11-01 is a Sunday");
        assert_eq!(first_weekday(2026, 6), 0, "2026-06-01 is a Monday");
    }

    #[test]
    fn every_day_lands_on_its_own_cell_in_every_size() {
        let (year, month) = (2026, 11);
        for rect in SIZES {
            let first = i32::from(first_weekday(year, month));
            for day in 1..=days_in_month(year, month) {
                let index = u8::try_from(first + i32::from(day) - 1).unwrap();
                let cell = cell_rect(rect, index);
                assert_eq!(
                    day_at(rect, year, month, cell.x + cell.w / 2, cell.y + cell.h / 2),
                    Some(day),
                    "{rect:?}"
                );
            }
            let blank = cell_rect(rect, 0);
            assert_eq!(day_at(rect, year, month, blank.x + 1, blank.y + 1), None);
            assert_eq!(
                day_at(rect, year, month, rect.x, rect.y),
                None,
                "the header"
            );
        }
    }

    #[test]
    fn the_gap_between_cells_belongs_to_nobody() {
        for rect in SIZES {
            let cell = cell_rect(rect, 7);
            assert_eq!(day_at(rect, 2026, 11, cell.right(), cell.y + 2), None);
        }
    }

    #[test]
    fn the_grid_answers_whether_it_fits() {
        assert!(fits(SIZES[0]));
        assert!(fits(SIZES[2]));
        assert!(!fits(Rect::new(0, 0, 201, 180)), "one pixel short");
        assert!(!fits(Rect::new(0, 0, 202, 179)), "one row short");
        let m = metrics(Rect::new(0, 0, 700, 500));
        assert_eq!(
            (m.cell_w, m.cell_h),
            (MAX_CELL, MAX_CELL),
            "cells are capped"
        );
        assert_eq!(m.left, (700 - 342) / 2, "a capped grid centres");
    }

    #[test]
    fn a_full_height_grid_gives_every_cell_a_touch_target() {
        let rect = Rect::new(0, 0, MIN_WIDTH as i32, HEIGHT as i32);
        let metrics = metrics(rect);
        assert_eq!(metrics.cell_h, iot_core::ui::panel::TOUCH_MIN as i16);
        assert!(metrics.cell_w >= MIN_CELL);
    }
}
