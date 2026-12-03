//! The modal picker: a scrim, a centred card, two answers, and the date/time body under them.
//!
//! The dialog owns its wheels, geometry and hit tests; the page only opens, commits or cancels it.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::{Canvas, Color, Rect, Style, Ui, hash_of};

#[cfg(test)]
use super::calendar;
use super::date_picker::{self, DateWheels, Kind, MonthDay};
use super::paint_state;
use super::time_picker::{self, TimeState, TimeViewData};
use super::wheel::{self, Columns, Grab, WheelViewData};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::GestureIntent;
use crate::shared::model::{TimeOfDay, days_in_month};
use crate::shared::ui::controller::{Controller, EventResult};
use crate::shared::ui::input::at_ms;
use crate::shared::ui::role;
use crate::shared::ui::tag::Slot;
use crate::shared::ui::theme::Theme;

pub const MARGIN: i32 = 8;
pub const MAX_W: i32 = 360;
pub const MAX_H: i32 = 480;
pub const TITLE_H: i32 = 24;
pub const MIN_ACTION_H: i32 = 32;
pub const MAX_ACTION_H: i32 = 44;
pub const PAD: i32 = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub card: Rect,
    pub title: Rect,
    pub body: Rect,
    pub cancel: Rect,
    pub ok: Rect,
}

pub fn frame(rect: Rect) -> Frame {
    let w = (rect.w - 2 * MARGIN).clamp(0, MAX_W);
    let h = (rect.h - 2 * MARGIN).clamp(0, MAX_H);
    let card = Rect::new(rect.x + (rect.w - w) / 2, rect.y + (rect.h - h) / 2, w, h);
    let action_h = (h / 5).clamp(MIN_ACTION_H, MAX_ACTION_H).min(h);
    let title_h = TITLE_H.min(h - action_h);
    let half = card.w / 2;
    Frame {
        card,
        title: Rect::new(card.x, card.y, card.w, title_h),
        body: Rect::new(
            card.x + PAD,
            card.y + title_h,
            card.w - 2 * PAD,
            (h - title_h - action_h - PAD).max(0),
        ),
        cancel: Rect::new(card.x, card.bottom() - action_h, half, action_h),
        ok: Rect::new(
            card.x + half,
            card.bottom() - action_h,
            card.w - half,
            action_h,
        ),
    }
}

/// The card's corner radius, and the square each corner's arc is cut from.
const RADIUS: u8 = 4;

/// Dims the page around the card. The card is opaque and paints over its own pixels, so the
/// scrim is laid in the four bands around it plus the corner squares its arcs leave showing:
/// a frame that repaints only the card's body then costs no blend at all.
fn scrim(canvas: &mut Canvas<'_>, rect: Rect, card: Rect, color: Color) {
    canvas.set_color(Some(color));
    let r = i32::from(RADIUS);
    for band in [
        Rect::new(rect.x, rect.y, rect.w, card.y - rect.y),
        Rect::new(rect.x, card.bottom(), rect.w, rect.bottom() - card.bottom()),
        Rect::new(rect.x, card.y, card.x - rect.x, card.h),
        Rect::new(card.right(), card.y, rect.right() - card.right(), card.h),
        Rect::new(card.x, card.y, r, r),
        Rect::new(card.right() - r, card.y, r, r),
        Rect::new(card.x, card.bottom() - r, r, r),
        Rect::new(card.right() - r, card.bottom() - r, r, r),
    ] {
        canvas.fill_rect(band);
    }
}

/// `Some(true)` for OK, `Some(false)` for cancel or a tap on the scrim.
pub fn action_at(rect: Rect, x: i32, y: i32) -> Option<bool> {
    let frame = frame(rect);
    if frame.ok.contains(x, y) {
        Some(true)
    } else if frame.cancel.contains(x, y) {
        Some(false)
    } else if frame.card.contains(x, y) {
        None
    } else {
        Some(false)
    }
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    title: &[u8],
    cancel: &[u8],
    ok: &[u8],
    theme: &Theme,
) {
    let frame = frame(rect);
    scrim(canvas, rect, frame.card, theme.overlay);
    canvas.set_color(Some(theme.surface));
    canvas.fill_round_rect(frame.card, RADIUS);
    canvas.set_color(Some(theme.muted));
    canvas.stroke_round_rect(frame.card, RADIUS);
    let width = canvas.measure(title) as i32;
    canvas.set_color(Some(theme.foreground));
    canvas.draw_text(
        title,
        (frame.title.x + (frame.title.w - width) / 2).max(0) as usize,
        (frame.title.y + (frame.title.h - 12) / 2).max(0) as usize,
    );
    canvas.set_color(Some(theme.muted));
    canvas.draw_line(
        frame.card.x as isize,
        frame.cancel.y as isize,
        frame.card.right() as isize,
        frame.cancel.y as isize,
    );
    label(canvas, frame.cancel, cancel, theme.muted);
    label(canvas, frame.ok, ok, theme.accent);
    canvas.set_color(None);
}

fn label(canvas: &mut Canvas<'_>, rect: Rect, run: &[u8], color: Color) {
    let width = canvas.measure(run) as i32;
    canvas.push_clip(rect);
    canvas.set_color(Some(color));
    canvas.draw_text(
        run,
        (rect.x + (rect.w - width) / 2).max(0) as usize,
        (rect.y + (rect.h - 12) / 2).max(0) as usize,
    );
    canvas.pop_clip();
}

/// Which picker dialog is up; `None` keeps the page alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerOpen {
    #[default]
    None,
    Date,
    Month,
    Time,
}

/// A picker dialog's drawn state: its kind, the wheels it shows, and whether it still moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickerViewData {
    pub open: PickerOpen,
    pub date: [WheelViewData; 3],
    pub month: MonthDay,
    pub time: TimeViewData,
    pub moving: bool,
}

/// What OK writes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commit {
    Date(MonthDay),
    Time(TimeOfDay),
}

/// What one tap on the dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Ok,
    Cancel,
    PrevMonth,
    NextMonth,
    Day(u8),
}

/// The dialog's controls, as the intent's `tag`.
pub const OK: u16 = 200;
pub const CANCEL: u16 = 201;
pub const PREV: u16 = 202;
pub const NEXT: u16 = 203;
pub const DAY: u16 = 210;

/// The dialog's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Picker as u16;

fn picker_tap(hit: iot_core::ui::Hit, body: Rect, x: i32, y: i32) -> Option<(u16, u16)> {
    if hit.interaction.role == role::PICKER_MONTH {
        let month = MonthDay {
            year: hit.interaction.a,
            month: hit.interaction.b as u8,
            day: 0,
        };
        if let Some(day) = date_picker::day_at(body, month, x, y) {
            return Some((DAY, u16::from(day)));
        }
        if let Some(direction) = date_picker::nav_at(body, x, y) {
            return Some((if direction < 0 { PREV } else { NEXT }, 0));
        }
    }
    match action_at(hit.rect, x, y) {
        Some(true) => Some((OK, 0)),
        Some(false) => Some((CANCEL, 0)),
        None => None,
    }
}

/// The wheel, month or answer a gesture asks for.
pub fn resolve(hit: iot_core::ui::Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let body = frame(hit.rect).body;
    let y = |value: u16| i16::try_from(value).unwrap_or(i16::MAX);
    match gesture {
        GestureEvent::Press { id, x, y: at, .. } => {
            let columns = match hit.interaction.role {
                role::PICKER_DATE => 3,
                role::PICKER_TIME => hit.interaction.a as u8,
                _ => return None,
            };
            let column = wheel::column_at(body, columns, i32::from(*x), i32::from(*at))?;
            Some(GestureIntent::Wheel {
                id: *id,
                tag: TAG,
                column,
                y: y(*at),
                at_ms: 0,
                rect: body,
            })
        }
        GestureEvent::Drag {
            id, y: at, at_ms, ..
        } => Some(GestureIntent::Wheel {
            id: *id,
            tag: TAG,
            column: 0,
            y: y(*at),
            at_ms: *at_ms,
            rect: body,
        }),
        GestureEvent::Tap { id, x, y: at, .. } => {
            if hit.interaction.role != role::PICKER_MONTH
                && body.contains(i32::from(*x), i32::from(*at))
            {
                return Some(GestureIntent::WheelEnd {
                    id: *id,
                    tag: TAG,
                    y: y(*at),
                    at_ms: at_ms(gesture),
                    rect: body,
                });
            }
            let (tag, value) = picker_tap(hit, body, i32::from(*x), i32::from(*at))?;
            Some(GestureIntent::Tap {
                id: *id,
                tag,
                value,
                rect: hit.rect,
            })
        }
        GestureEvent::Swipe {
            id, end_y, at_ms, ..
        } => Some(GestureIntent::WheelEnd {
            id: *id,
            tag: TAG,
            y: y(*end_y),
            at_ms: *at_ms,
            rect: body,
        }),
        _ => None,
    }
}

/// The date/time dialog: its card, the wheels or month grid in the body, and the finger on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialog {
    overlay: Rect,
    open: PickerOpen,
    date: DateWheels,
    month: MonthDay,
    time: TimeState,
    grab: Option<Grab>,
    /// What OK settled, waiting for the page to pull it on the same event.
    pending_commit: Option<Commit>,
}

impl Dialog {
    pub fn new(
        overlay: Rect,
        year: u16,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
    ) -> Self {
        Self {
            overlay,
            open: PickerOpen::None,
            date: DateWheels::new(year, month, day),
            month: MonthDay { year, month, day },
            time: TimeState::new(hour, minute, second, 3),
            grab: None,
            pending_commit: None,
        }
    }

    pub fn open(&self) -> PickerOpen {
        self.open
    }

    pub fn date(&self) -> (u16, u8, u8) {
        self.date.date()
    }

    pub fn time(&self) -> (u8, u8, u8) {
        self.time.value()
    }

    pub fn view(&self) -> PickerViewData {
        PickerViewData {
            open: self.open,
            date: self.date.views(),
            month: self.month,
            time: self.time.view(),
            moving: self.date.moving() || self.time.moving(),
        }
    }

    fn body(&self) -> Rect {
        frame(self.overlay).body
    }

    pub fn open_date(&mut self, year: u16, month: u8, day: u8) {
        self.grab = None;
        self.date = DateWheels::new(year, month, day);
        self.month = MonthDay { year, month, day };
        self.open = match date_picker::kind(self.overlay) {
            Kind::Month => PickerOpen::Month,
            Kind::Wheels => PickerOpen::Date,
        };
    }

    pub fn open_time(&mut self, hour: u8, minute: u8, second: u8) {
        self.grab = None;
        self.time = TimeState::new(hour, minute, second, 3);
        self.open = PickerOpen::Time;
    }

    pub fn cancel(&mut self) {
        self.grab = None;
        self.open = PickerOpen::None;
        self.pending_commit = None;
    }

    /// Takes what OK left for the page; the page pulls it once per commit.
    pub fn take_commit(&mut self) -> Option<Commit> {
        self.pending_commit.take()
    }

    /// Closes the dialog and answers what OK writes back.
    pub fn commit(&mut self) -> Option<Commit> {
        let answer = match self.open {
            PickerOpen::Date => {
                let (year, month, day) = self.date.date();
                Some(Commit::Date(MonthDay { year, month, day }))
            }
            PickerOpen::Month => Some(Commit::Date(self.month)),
            PickerOpen::Time => {
                let (hour, minute, second) = self.time.value();
                Some(Commit::Time(TimeOfDay {
                    hour,
                    minute,
                    second,
                }))
            }
            PickerOpen::None => None,
        };
        self.grab = None;
        self.open = PickerOpen::None;
        answer
    }

    pub fn turn(&mut self, delta: i32) {
        if self.open == PickerOpen::Month {
            self.month.shift(delta);
        }
    }

    pub fn pick_day(&mut self, day: u8) {
        if self.open == PickerOpen::Month {
            let days = days_in_month(self.month.year, self.month.month).max(1);
            if day <= days {
                self.month.day = day;
            }
        }
    }

    /// What one tap at `(x, y)` asks for, as the intent's `(tag, value)`.
    pub fn tap(&self, x: i32, y: i32) -> Option<(u16, u16)> {
        Some(match self.hit(x, y)? {
            Hit::Ok => (OK, 0),
            Hit::Cancel => (CANCEL, 0),
            Hit::PrevMonth => (PREV, 0),
            Hit::NextMonth => (NEXT, 0),
            Hit::Day(day) => (DAY, u16::from(day)),
        })
    }

    /// What one tap at `(x, y)` asks for.
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        let body = self.body();
        if self.open == PickerOpen::Month {
            if let Some(day) = date_picker::day_at(body, self.month, x, y) {
                return Some(Hit::Day(day));
            }
            if let Some(direction) = date_picker::nav_at(body, x, y) {
                return Some(if direction < 0 {
                    Hit::PrevMonth
                } else {
                    Hit::NextMonth
                });
            }
        }
        match action_at(self.overlay, x, y) {
            Some(true) => Some(Hit::Ok),
            Some(false) => Some(Hit::Cancel),
            None => None,
        }
    }

    /// The wheel column under `(x, y)`, when the dialog shows wheels.
    pub fn column_at(&self, x: i32, y: i32) -> Option<u8> {
        let body = self.body();
        match self.open {
            PickerOpen::Date => date_picker::column_at(body, x, y),
            PickerOpen::Time => time_picker::column_at(body, self.time.columns(), x, y),
            PickerOpen::None | PickerOpen::Month => None,
        }
    }

    /// The column this finger holds, when it holds one.
    pub fn held(&self, id: u8) -> Option<u8> {
        self.grab
            .filter(|grab| grab.id == id)
            .map(|grab| grab.column)
    }

    pub fn step(&mut self, id: u8, column: u8, y: i16, at_ms: u32) {
        let body = self.body();
        let wheels: &mut dyn Columns = match self.open {
            PickerOpen::Date => &mut self.date,
            PickerOpen::Time => &mut self.time,
            PickerOpen::None | PickerOpen::Month => return,
        };
        match self.grab.filter(|grab| grab.id == id) {
            Some(mut grab) => {
                grab.step(wheels, body, y, at_ms);
                self.grab = Some(grab);
            }
            None => self.grab = Some(Grab::press(wheels, id, column, y, at_ms)),
        }
    }

    /// Takes the finger's lift; answers whether this dialog held it.
    pub fn end(&mut self, id: u8, y: i16, at_ms: u32) -> bool {
        let Some(grab) = self.grab.take_if(|grab| grab.id == id) else {
            return false;
        };
        let body = self.body();
        match self.open {
            PickerOpen::Date => grab.end(&mut self.date, body, y, at_ms),
            PickerOpen::Time => grab.end(&mut self.time, body, y, at_ms),
            PickerOpen::None | PickerOpen::Month => {}
        }
        true
    }

    /// The dialog's own buttons, by their tags; answers whether the tag was the dialog's.
    fn apply(&mut self, tag: u16, value: u16) -> bool {
        match tag {
            OK => self.pending_commit = self.commit(),
            CANCEL => self.cancel(),
            PREV => self.turn(-1),
            NEXT => self.turn(1),
            DAY => self.pick_day(value as u8),
            _ => return false,
        }
        true
    }
}

impl Controller for Dialog {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        if self.open == PickerOpen::None {
            return EventResult::Ignored;
        }
        match *intent {
            GestureIntent::Wheel {
                id,
                tag,
                column,
                y,
                at_ms,
                ..
            } => {
                if tag == TAG {
                    self.step(id, column, y, at_ms);
                }
                EventResult::Handled
            }
            // The card is modal: every lift is the dialog's, including a wheel behind it.
            GestureIntent::WheelEnd {
                id, tag, y, at_ms, ..
            } => {
                if tag == TAG {
                    self.end(id, y, at_ms);
                }
                EventResult::Handled
            }
            GestureIntent::Tap { tag, value, .. } => {
                if self.apply(tag, value) {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn tick(&mut self, step_ms: u16) {
        self.date.tick(step_ms);
        self.time.tick(step_ms);
    }

    fn reset(&mut self) {
        self.cancel();
    }
}

impl PickerViewData {
    fn body(self, overlay: Rect) -> Rect {
        frame(overlay).body
    }

    /// Declares the card and one leaf per body column; the card's copy is per language.
    pub fn declare(self, ui: &mut Ui<'_, '_>, overlay: Rect, lang: Lang) {
        let layer = match self.open {
            PickerOpen::None => Style::new().at(overlay),
            PickerOpen::Date => {
                Style::new()
                    .at(overlay)
                    .z_index(10)
                    .tag(TAG)
                    .interact(role::PICKER_DATE, 0, 0)
            }
            PickerOpen::Month => Style::new().at(overlay).z_index(10).tag(TAG).interact(
                role::PICKER_MONTH,
                self.month.year,
                u16::from(self.month.month),
            ),
            PickerOpen::Time => Style::new().at(overlay).z_index(10).tag(TAG).interact(
                role::PICKER_TIME,
                u16::from(self.time.columns),
                0,
            ),
        };
        paint_state(
            ui,
            layer,
            (self.open as u32) | ((lang as u32) << 8),
            move |canvas, rect, theme| {
                if self.open == PickerOpen::None {
                    return;
                }
                let title = match self.open {
                    PickerOpen::Date | PickerOpen::Month => Msg::PickerDate.bytes(lang),
                    PickerOpen::Time => Msg::PickerTime.bytes(lang),
                    PickerOpen::None => return,
                };
                draw(
                    canvas,
                    rect,
                    title,
                    Msg::Cancel.bytes(lang),
                    Msg::Ok.bytes(lang),
                    theme,
                );
            },
        );
        let body = self.body(overlay);
        match self.open {
            PickerOpen::Time => {
                let columns = self.time.columns;
                for column in 0..columns {
                    let rect = time_picker::column_rect(body, columns, column);
                    paint_state(
                        ui,
                        Style::new().at(rect).cover(),
                        self.time.wheels[usize::from(column)].state(),
                        move |canvas, rect, theme| {
                            self.draw(canvas, overlay, rect, column, theme);
                        },
                    );
                }
            }
            PickerOpen::Date => {
                for column in 0..date_picker::COLUMNS {
                    let rect = date_picker::column_rect(body, column);
                    paint_state(
                        ui,
                        Style::new().at(rect).cover(),
                        self.date[usize::from(column)].state(),
                        move |canvas, rect, theme| {
                            self.draw(canvas, overlay, rect, column, theme);
                        },
                    );
                }
            }
            PickerOpen::Month => {
                paint_state(
                    ui,
                    Style::new().at(body).cover(),
                    hash_of(&self.month),
                    move |canvas, rect, theme| {
                        self.draw(canvas, overlay, rect, 0, theme);
                    },
                );
            }
            PickerOpen::None => {}
        }
    }

    /// One body column, card surface first: a frame that repaints only this column starts from
    /// the ground, and the column owns every pixel it covers.
    pub fn draw(
        self,
        canvas: &mut Canvas<'_>,
        overlay: Rect,
        rect: Rect,
        column: u8,
        theme: &Theme,
    ) {
        let body = self.body(overlay);
        canvas.push_clip(rect);
        canvas.set_color(Some(theme.surface));
        canvas.fill_rect(rect);
        match self.open {
            PickerOpen::Time => time_picker::draw_column(canvas, body, self.time, column, theme),
            PickerOpen::Date => date_picker::draw_column(canvas, body, self.date, column, theme),
            PickerOpen::Month => date_picker::draw_month(canvas, body, self.month, theme),
            PickerOpen::None => {}
        }
        canvas.set_color(None);
        canvas.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [Rect; 4] = [
        Rect::new(0, 0, 320, 228),
        Rect::new(0, 0, 480, 320),
        Rect::new(0, 0, 800, 600),
        Rect::new(0, 0, 240, 180),
    ];

    #[test]
    fn the_card_stays_inside_every_screen_and_keeps_a_body() {
        for rect in SIZES {
            let f = frame(rect);
            assert!(rect.contains(f.card.x, f.card.y), "{rect:?}");
            assert!(f.card.right() <= rect.right() && f.card.bottom() <= rect.bottom());
            assert!(f.card.w <= MAX_W && f.card.h <= MAX_H, "{rect:?}");
            assert!(f.body.h > 0, "{rect:?}: {:?}", f.body);
            assert!(f.cancel.h >= MIN_ACTION_H, "{rect:?}");
        }
    }

    #[test]
    fn the_two_answers_split_the_action_band() {
        let f = frame(SIZES[0]);
        assert_eq!(f.cancel.w + f.ok.w, f.card.w);
        assert_eq!(f.cancel.bottom(), f.card.bottom());
        assert_eq!(f.ok.x, f.cancel.right());
    }

    #[test]
    fn a_tall_overlay_opens_the_month_grid_and_commits_the_day() {
        let overlay = Rect::new(0, 0, 480, 320);
        let mut dialog = Dialog::new(overlay, 2026, 1, 31, 0, 0, 0);
        dialog.open_date(2026, 1, 31);
        assert_eq!(dialog.open(), PickerOpen::Month);

        let body = frame(overlay).body;
        let grid = date_picker::month_layout(body).grid;
        let (x, y) = (0..42u8)
            .find_map(|index| {
                let cell = calendar::cell_rect(grid, index);
                let (x, y) = (cell.x + cell.w / 2, cell.y + cell.h / 2);
                (date_picker::day_at(body, dialog.month, x, y) == Some(15)).then_some((x, y))
            })
            .expect("day 15 sits on the grid");
        assert_eq!(dialog.hit(x, y), Some(Hit::Day(15)));

        let header = date_picker::month_layout(body);
        assert_eq!(
            dialog.hit(
                header.next.x + header.next.w / 2,
                header.next.y + header.next.h / 2
            ),
            Some(Hit::NextMonth)
        );

        dialog.pick_day(15);
        dialog.turn(1);
        assert_eq!(
            dialog.commit(),
            Some(Commit::Date(MonthDay {
                year: 2026,
                month: 2,
                day: 15,
            }))
        );
        assert_eq!(dialog.open(), PickerOpen::None);

        dialog.open_date(2026, 1, 31);
        dialog.turn(1);
        dialog.pick_day(31);
        assert_eq!(
            dialog.commit(),
            Some(Commit::Date(MonthDay {
                year: 2026,
                month: 2,
                day: 28,
            })),
            "a day past the month's end stays where the month turns it"
        );
    }

    #[test]
    fn every_answer_point_reaches_its_own_action() {
        for rect in SIZES {
            let f = frame(rect);
            assert_eq!(
                action_at(rect, f.ok.x + f.ok.w / 2, f.ok.y + f.ok.h / 2),
                Some(true)
            );
            assert_eq!(
                action_at(
                    rect,
                    f.cancel.x + f.cancel.w / 2,
                    f.cancel.y + f.cancel.h / 2
                ),
                Some(false)
            );
            assert_eq!(action_at(rect, 0, 0), Some(false), "the scrim cancels");
            assert_eq!(
                action_at(rect, f.body.x + 2, f.body.y + 2),
                None,
                "the body is not an answer"
            );
        }
    }
}
