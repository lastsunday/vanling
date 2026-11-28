//! The planner-widget page: a month grid, a draggable hour wheel, a star row, an HSV picker,
//! and the date/time picker dialog. Every mark is one canvas slot whose draw and hit test
//! share one geometry.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Canvas, Layout, Rect, Screen, ScrollId, Style, Ui, hash_of};

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GalleryIntent, InputIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::page::{self, CONTENT_W, OVERLAY};
use crate::shared::route::PageId;
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, PlannerSnapshot};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::fmt;
use crate::shared::ui::scroll::ScrollConfig;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::picker::{self, Hit, PickerOpen};
use crate::shared::ui::widgets::{
    Button, Picker, WheelState, calendar, color_picker, date_picker, rating, time_picker, wheel,
};

use super::gallery::{REPAINT_MS, Scroller};
use super::{Descriptor, Repaint};

const AREA: ScrollId = ScrollId::new(1);

/// The page's own controls, plus the families whose index travels in the intent's `value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Prev = 1,
    Next,
    DateOpen,
    TimeOpen,
    Calendar = 100,
    Wheel = 140,
    Rating = 170,
    Picker = 180,
    DialogOk = 200,
    DialogCancel,
    DialogPrev,
    DialogNext,
    MonthDay = 210,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Prev,
        Self::Next,
        Self::DateOpen,
        Self::TimeOpen,
        Self::Calendar,
        Self::Wheel,
        Self::Rating,
        Self::Picker,
        Self::DialogOk,
        Self::DialogCancel,
        Self::DialogPrev,
        Self::DialogNext,
        Self::MonthDay,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: true,
    pull: 0,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannerPage {
    scroll: Scroller,
    /// The finger that is painting the picker, so its drags do not scroll the page.
    picker_drag: Option<u8>,
    inline_grab: Option<wheel::Grab>,
    inline: WheelState,
    dialog: picker::Dialog,
    values: PlannerSnapshot,
}

impl Default for PlannerPage {
    fn default() -> Self {
        let mut ui = headless();
        declare(&FrameSnapshot::default(), &mut ui);
        finish(&mut ui);
        let mut scroll = Scroller::default();
        scroll.measure(&ui, AREA, SCROLL);
        let values = PlannerSnapshot::default();
        Self {
            scroll,
            picker_drag: None,
            inline_grab: None,
            inline: WheelState::new(u16::from(values.hour), 24, true),
            dialog: picker::Dialog::new(
                OVERLAY,
                values.year,
                values.month,
                values.day,
                values.hour,
                values.minute,
                values.second,
            ),
            values,
        }
    }
}

impl PlannerPage {
    /// Puts the page at `offset`, for tests that need a control below the fold on screen.
    #[cfg(test)]
    pub(crate) fn park(&mut self, offset: i16) {
        self.scroll.park(offset);
    }

    pub(crate) fn snapshot(&self) -> PlannerSnapshot {
        let mut view = self.values;
        view.area = self.scroll.view();
        view.moving = self.scroll.moving();
        view.hour = self.inline.index() as u8;
        view.inline = self.inline.view();
        view.dialog = self.dialog.view();
        view
    }

    fn picker_at(&self, layout: &Layout, x: i32, y: i32) -> bool {
        let area = self.scroll.area();
        area.rect.contains(x, y)
            && layout
                .slot(color_picker::PAINT_SLOT)
                .is_some_and(|picker| picker.contains(x, y))
    }

    fn sample_picker(&mut self, layout: &Layout, x: u16, y: u16) {
        let Some(picker) = layout.slot(color_picker::PAINT_SLOT) else {
            return;
        };
        match color_picker::point_at(picker, i32::from(x), i32::from(y)) {
            Some(color_picker::Sample::Square { sat, val }) => {
                self.values.sat = sat;
                self.values.val = val;
            }
            Some(color_picker::Sample::Hue(hue)) => self.values.hue = hue,
            None => {}
        }
    }

    fn tap_tag(&mut self, tag: u16, value: u16) {
        match Action::from_tag(tag) {
            Some(Action::Calendar) => {
                let days = calendar::days_in_month(self.values.year, self.values.month);
                if value > 0 && value <= u16::from(days) {
                    self.values.day = value as u8;
                }
            }
            Some(Action::Rating) => self.values.rating = value as u8 + 1,
            Some(Action::Prev) => self.shift_month(-1),
            Some(Action::Next) => self.shift_month(1),
            Some(Action::DateOpen) => {
                self.inline_grab = None;
                self.dialog
                    .open_date(self.values.year, self.values.month, self.values.day);
            }
            Some(Action::TimeOpen) => {
                self.inline_grab = None;
                self.dialog.open_time(
                    self.inline.index() as u8,
                    self.values.minute,
                    self.values.second,
                );
            }
            _ => {}
        }
    }

    fn shift_month(&mut self, delta: i32) {
        let mut view = date_picker::MonthView {
            year: self.values.year,
            month: self.values.month,
            day: self.values.day,
        };
        date_picker::shift_month(&mut view, delta);
        self.values.year = view.year;
        self.values.month = view.month;
        self.values.day = view.day;
    }

    fn commit(&mut self) {
        match self.dialog.commit() {
            Some(picker::Commit::Date(year, month, day)) => {
                self.values.year = year;
                self.values.month = month;
                self.values.day = day;
            }
            Some(picker::Commit::Time(hour, minute, second)) => {
                self.inline.set_index(u16::from(hour));
                self.values.minute = minute;
                self.values.second = second;
            }
            None => {}
        }
    }

    fn tap_dialog(&mut self, tag: u16, value: u16) {
        match Action::from_tag(tag) {
            Some(Action::DialogOk) => self.commit(),
            Some(Action::DialogCancel) => self.dialog.cancel(),
            Some(Action::DialogPrev) => self.dialog.turn(-1),
            Some(Action::DialogNext) => self.dialog.turn(1),
            Some(Action::MonthDay) => self.dialog.pick_day(value as u8),
            _ => {}
        }
    }

    fn dialog_tag(&self, x: i32, y: i32) -> Option<(u16, u16)> {
        Some(match self.dialog.hit(x, y)? {
            Hit::Ok => (Action::DialogOk.tag(), 0),
            Hit::Cancel => (Action::DialogCancel.tag(), 0),
            Hit::PrevMonth => (Action::DialogPrev.tag(), 0),
            Hit::NextMonth => (Action::DialogNext.tag(), 0),
            Hit::Day(day) => (Action::MonthDay.tag(), u16::from(day)),
        })
    }

    fn inline_point(&self, layout: &Layout, x: u16, y: u16) -> Option<(u8, i16)> {
        let area = self.scroll.area();
        let (x, y) = (i32::from(x), i32::from(y));
        if !area.rect.contains(x, y) {
            return None;
        }
        let column = wheel::column_at(layout.slot(wheel::PAINT_SLOT)?, 1, x, y)?;
        Some((
            column,
            y.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ))
    }

    fn wheel_end_tag(&self, id: u8, y: u16, at_ms: u32) -> Option<GalleryIntent> {
        let held =
            self.inline_grab.is_some_and(|grab| grab.id == id) || self.dialog.held(id).is_some();
        held.then_some(GalleryIntent::WheelEnd {
            id,
            y: i16::try_from(y).unwrap_or(i16::MAX),
            at_ms,
        })
    }
}

impl super::Service for PlannerPage {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        _state: &mut DeviceState,
        layout: &iot_core::ui::Layout,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Gallery { wire, intent } = intent else {
            return (None, Effects::default());
        };
        if *wire != PageId::Planner.code() {
            return (None, Effects::default());
        }
        match *intent {
            GalleryIntent::Tap { tag, value } => {
                self.picker_drag = None;
                if self.dialog.open() == PickerOpen::None {
                    self.tap_tag(tag, value);
                } else {
                    self.tap_dialog(tag, value);
                }
            }
            GalleryIntent::Point { id, tag, x, y } if tag == Action::Picker.tag() => {
                self.picker_drag = Some(id);
                self.sample_picker(layout, x, y);
            }
            GalleryIntent::Wheel {
                id,
                column,
                y,
                at_ms,
            } => {
                if self.dialog.open() == PickerOpen::None {
                    let rect = layout.slot(wheel::PAINT_SLOT).unwrap_or_default();
                    match self.inline_grab.filter(|grab| grab.id == id) {
                        Some(mut grab) => {
                            grab.step(&mut self.inline, rect, y, at_ms);
                            self.inline_grab = Some(grab);
                        }
                        None => {
                            self.inline_grab =
                                Some(wheel::Grab::press(&mut self.inline, id, column, y, at_ms));
                        }
                    }
                } else {
                    self.dialog.step(id, column, y, at_ms);
                }
            }
            GalleryIntent::WheelEnd { id, y, at_ms } => {
                if !self.dialog.end(id, y, at_ms) {
                    let rect = layout.slot(wheel::PAINT_SLOT).unwrap_or_default();
                    if let Some(grab) = self.inline_grab.take_if(|grab| grab.id == id) {
                        grab.end(&mut self.inline, rect, y, at_ms);
                    }
                }
            }
            _ => self.picker_drag = None,
        }
        self.scroll.apply(*intent);
        (None, Effects::default())
    }
}

impl super::LocalPage for PlannerPage {
    fn bind(
        &self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let gallery = |intent| {
            Some(BusinessIntent::Gallery {
                wire: PageId::Planner.code(),
                intent,
            })
        };
        let wheel = |id: u8, column: u8, y: u16, at_ms: u32| GalleryIntent::Wheel {
            id,
            column,
            y: i16::try_from(y).unwrap_or(i16::MAX),
            at_ms,
        };
        if self.dialog.open() != PickerOpen::None {
            match op.event {
                InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                    let column = self.dialog.column_at(i32::from(x), i32::from(y))?;
                    return gallery(wheel(id, column, y, 0));
                }
                InputEvent::Gesture(GestureEvent::Drag { id, y, at_ms, .. }) => {
                    let column = self.dialog.held(id)?;
                    return gallery(wheel(id, column, y, at_ms));
                }
                InputEvent::Gesture(GestureEvent::Tap {
                    id, x, y, at_ms, ..
                }) => {
                    if self.dialog.held(id).is_some() {
                        return self.wheel_end_tag(id, y, at_ms).and_then(gallery);
                    }
                    return self
                        .dialog_tag(i32::from(x), i32::from(y))
                        .and_then(|(tag, value)| gallery(GalleryIntent::Tap { tag, value }));
                }
                InputEvent::Gesture(GestureEvent::Swipe {
                    id, end_y, at_ms, ..
                }) => {
                    if self.dialog.held(id).is_some() {
                        return self.wheel_end_tag(id, end_y, at_ms).and_then(gallery);
                    }
                    return None;
                }
                _ => {}
            }
        }
        if let Some(grab) = self.inline_grab {
            match op.event {
                InputEvent::Gesture(GestureEvent::Drag { id, y, at_ms, .. }) if grab.id == id => {
                    return gallery(wheel(id, grab.column, y, at_ms));
                }
                InputEvent::Gesture(GestureEvent::Tap { id, y, at_ms, .. }) if grab.id == id => {
                    return self.wheel_end_tag(id, y, at_ms).and_then(gallery);
                }
                InputEvent::Gesture(GestureEvent::Swipe {
                    id, end_y, at_ms, ..
                }) if grab.id == id => {
                    return self.wheel_end_tag(id, end_y, at_ms).and_then(gallery);
                }
                _ => {}
            }
        }
        match op.event {
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                if let Some((column, content)) = self.inline_point(layout, x, y) {
                    return gallery(GalleryIntent::Wheel {
                        id,
                        column,
                        y: content,
                        at_ms: 0,
                    });
                }
                if self.picker_at(layout, i32::from(x), i32::from(y)) {
                    return gallery(GalleryIntent::Point {
                        id,
                        tag: Action::Picker.tag(),
                        x,
                        y,
                    });
                }
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, .. }) => {
                if self.picker_drag == Some(id) {
                    return gallery(GalleryIntent::Point {
                        id,
                        tag: Action::Picker.tag(),
                        x,
                        y,
                    });
                }
            }
            InputEvent::Gesture(GestureEvent::Tap { id, .. })
            | InputEvent::Gesture(GestureEvent::Swipe { id, .. })
            | InputEvent::Gesture(GestureEvent::LongPress { id, .. })
                if self.picker_drag == Some(id) =>
            {
                return gallery(GalleryIntent::Tap {
                    tag: Action::Picker.tag(),
                    value: 0,
                });
            }
            _ => {}
        }
        if let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event
            && !self.scroll.dragging()
        {
            let area = self.scroll.area();
            let (x, y) = (i32::from(x), i32::from(y));
            if area.rect.contains(x, y) {
                if let Some(calendar) = layout.slot(calendar::PAINT_SLOT)
                    && let Some(day) =
                        calendar::day_at(calendar, self.values.year, self.values.month, x, y)
                {
                    return gallery(GalleryIntent::Tap {
                        tag: Action::Calendar.tag(),
                        value: u16::from(day),
                    });
                }
                if let Some(stars) = layout.slot(rating::PAINT_SLOT)
                    && let Some(star) = rating::star_at(stars, 5, x, y)
                {
                    return gallery(GalleryIntent::Tap {
                        tag: Action::Rating.tag(),
                        value: u16::from(star),
                    });
                }
                if layout
                    .slot(color_picker::PAINT_SLOT)
                    .is_some_and(|picker| color_picker::point_at(picker, x, y).is_some())
                {
                    return gallery(GalleryIntent::Tap {
                        tag: Action::Picker.tag(),
                        value: 0,
                    });
                }
            }
        }
        self.scroll.bind(op, PageId::Planner.code(), layout)
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.planner = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }

    fn descriptor() -> Descriptor {
        Descriptor::new(Self::view)
            .with_custom(custom)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
        self.inline.tick(step_ms);
        self.dialog.tick(step_ms);
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
        self.picker_drag = None;
        self.inline_grab = None;
        self.dialog.cancel();
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.planner;
    let theme = *Theme::of(snapshot.theme);
    let mut date = [0u8; 12];
    let mut time = [0u8; 10];
    page::body(ui, |ui| {
        page::title(ui, Msg::PlannerTitle.bytes(lang));
        page::scroller(ui, AREA, w.area, |ui| {
            page::caption(ui, Msg::CapCalendar.bytes(lang), &theme);
            ui.row(Style::new().gap(theme.gap), |ui| {
                ui.add(
                    Button::new(Msg::PrevMonth.bytes(lang))
                        .width((CONTENT_W - theme.gap) / 2)
                        .tag(Action::Prev.tag()),
                );
                ui.add(
                    Button::new(Msg::NextMonth.bytes(lang))
                        .width((CONTENT_W - theme.gap) / 2)
                        .tag(Action::Next.tag()),
                );
            });
            ui.add(
                calendar::Calendar::new(
                    Action::Calendar.tag(),
                    hash_of(&date_picker::MonthView {
                        year: w.year,
                        month: w.month,
                        day: w.day,
                    }),
                )
                .width(CONTENT_W),
            );
            page::caption(ui, Msg::CapTimePicker.bytes(lang), &theme);
            ui.add(wheel::HourWheel::new(Action::Wheel.tag(), w.inline.state()));
            page::caption(ui, Msg::CapDatetime.bytes(lang), &theme);
            ui.row(Style::new().gap(theme.gap), |ui| {
                ui.add(
                    Button::new(Msg::Date.bytes(lang))
                        .width((CONTENT_W - theme.gap) / 2)
                        .tag(Action::DateOpen.tag()),
                );
                ui.add(
                    Button::new(Msg::Time.bytes(lang))
                        .width((CONTENT_W - theme.gap) / 2)
                        .tag(Action::TimeOpen.tag()),
                );
            });
            page::reading(
                ui,
                Msg::Date.bytes(lang),
                fmt::date(w.year, w.month, w.day, &mut date),
            );
            page::reading(
                ui,
                Msg::Time.bytes(lang),
                fmt::time(w.hour, w.minute, w.second, &mut time),
            );
            page::caption(ui, Msg::CapRating.bytes(lang), &theme);
            ui.add(rating::Stars::new(
                Action::Rating.tag(),
                5,
                u32::from(w.rating),
            ));
            page::caption(ui, Msg::CapColorPicker.bytes(lang), &theme);
            ui.add(color_picker::Swatch::new(
                Action::Picker.tag(),
                (u32::from(w.hue) << 16) | (u32::from(w.sat) << 8) | u32::from(w.val),
            ));
        });
    });
    w.dialog.declare(ui, OVERLAY, snapshot.lang as u32);
}

fn custom(snapshot: &FrameSnapshot, screen: Screen, slot: u8, canvas: &mut Canvas<'_>, rect: Rect) {
    let theme = *Theme::of(screen.theme);
    let w = snapshot.pages.planner;
    let lang = snapshot.lang;
    match slot {
        calendar::PAINT_SLOT => calendar::draw(canvas, rect, w.year, w.month, Some(w.day), &theme),
        wheel::PAINT_SLOT => wheel::draw(canvas, rect, w.inline, time_picker::HOUR_LABELS, &theme),
        rating::PAINT_SLOT => rating::draw(canvas, rect, 5, w.rating, 0, &theme),
        color_picker::PAINT_SLOT => color_picker::draw(
            canvas,
            rect,
            Picker {
                hue: w.hue,
                sat: w.sat,
                val: w.val,
            },
            &theme,
        ),
        picker::SLOT => {
            let title = match w.dialog.open {
                PickerOpen::None => return,
                PickerOpen::Date | PickerOpen::Month => Msg::PickerDate.bytes(lang),
                PickerOpen::Time => Msg::PickerTime.bytes(lang),
            };
            picker::draw(
                canvas,
                rect,
                title,
                Msg::Cancel.bytes(lang),
                Msg::Ok.bytes(lang),
                &theme,
            );
        }
        picker::COLUMN.. => w
            .dialog
            .draw(canvas, OVERLAY, rect, slot - picker::COLUMN, &theme),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{LocalPage, Service};
    use crate::shared::i18n::Lang;
    use crate::shared::ui::widgets::WheelView;
    use alloc::vec::Vec;
    use iot_core::drivers::surface::{DamageRect, FrameDamage};
    use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
    use iot_core::ui::{BoxConstraints, FramePrint, Layout, PX, Source};

    fn layout(page: &PlannerPage) -> Layout {
        crate::services::layout_of(page, PageId::Planner)
    }

    fn tap(page: &mut PlannerPage, tag: u16) {
        tap_at(page, tag, 0);
    }

    fn tap_at(page: &mut PlannerPage, tag: u16, value: u16) {
        let mut state = DeviceState::default();
        let intent = BusinessIntent::Gallery {
            wire: PageId::Planner.code(),
            intent: GalleryIntent::Tap { tag, value },
        };
        page.apply(&intent, &mut state, &layout(page));
    }

    fn send(page: &mut PlannerPage, event: GestureEvent) {
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(event),
        };
        let mut state = DeviceState::default();
        let layout = layout(page);
        if let Some(bound) = page.bind(&op, &state, &layout) {
            page.apply(&bound, &mut state, &layout);
        }
    }

    /// A tap on the scrim cancels without committing what the wheels show.
    #[test]
    fn a_tap_on_the_dialog_scrim_cancels_without_a_commit() {
        let mut page = PlannerPage::default();
        tap(&mut page, Action::TimeOpen.tag());
        let before = (page.values.minute, page.values.second);
        press_and_tap(&mut page, 2, 2);
        assert_eq!(page.dialog.open(), PickerOpen::None);
        assert_eq!((page.values.minute, page.values.second), before);
    }

    fn press_and_tap(page: &mut PlannerPage, x: u16, y: u16) {
        send(page, GestureEvent::Press { id: 0, x, y });
        send(
            page,
            GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 40,
                at_ms: 40,
            },
        );
    }

    fn press_drag_swipe(page: &mut PlannerPage, x: u16, start: u16, end: u16) {
        send(page, GestureEvent::Press { id: 0, x, y: start });
        send(
            page,
            GestureEvent::Drag {
                id: 0,
                x,
                y: end,
                at_ms: 20,
            },
        );
        send(
            page,
            GestureEvent::Swipe {
                id: 0,
                direction: iot_core::drivers::input::SwipeDirection::Up,
                x,
                y: start,
                end_x: x,
                end_y: end,
                held_ms: 40,
                distance_px: start.abs_diff(end),
                at_ms: 40,
            },
        );
    }

    #[test]
    fn the_whole_gallery_fits_one_declaration() {
        for lang in Lang::ALL {
            let mut ui = headless();
            PlannerPage::view(
                &FrameSnapshot {
                    lang: *lang,
                    ..FrameSnapshot::default()
                },
                &mut ui,
            );
            assert!(
                ui.node_count() <= iot_core::ui::MAX_NODES,
                "{lang:?}: {} nodes",
                ui.node_count()
            );
            assert!(
                ui.text_bytes() <= 2048,
                "{lang:?}: {} bytes",
                ui.text_bytes()
            );
            finish(&mut ui);
            for rect in ui.rects() {
                assert!(
                    rect.x >= 0
                        && rect.y >= 0
                        && rect.x + rect.w <= PANEL_COLUMNS as i32 * PX
                        && rect.y + rect.h <= CONTENT_BOTTOM as i32 * PX,
                    "{lang:?}: {rect:?} leaves the panel"
                );
            }
        }
    }

    #[test]
    fn every_control_is_drawn_once() {
        let page = PlannerPage::default();
        let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
        let expected: Vec<u16> = [
            Action::Prev.tag(),
            Action::Next.tag(),
            Action::Calendar.tag(),
            Action::Wheel.tag(),
            Action::DateOpen.tag(),
            Action::TimeOpen.tag(),
            Action::Rating.tag(),
            Action::Picker.tag(),
        ]
        .to_vec();
        assert_eq!(drawn, expected);
    }

    #[test]
    fn a_month_button_turns_the_grid_and_clamps_the_day() {
        let mut page = PlannerPage::default();
        page.values.month = 1;
        page.values.day = 31;
        tap(&mut page, Action::Prev.tag());
        assert_eq!((page.values.year, page.values.month), (2025, 12));
        tap(&mut page, Action::Next.tag());
        assert_eq!((page.values.year, page.values.month), (2026, 1));
        tap(&mut page, Action::Next.tag());
        assert_eq!(page.values.month, 2);
        assert_eq!(page.values.day, 28, "a short month keeps a real day");
    }

    #[test]
    fn a_tap_on_the_grid_picks_the_day_it_covers() {
        let mut page = PlannerPage::default();
        let area = page.scroll.area();
        let calendar = layout(&page).slot(calendar::PAINT_SLOT).expect("a grid");
        let target = calendar.y + calendar.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let calendar = layout(&page).slot(calendar::PAINT_SLOT).expect("a grid");
        let index = u8::try_from(
            i32::from(calendar::first_weekday(page.values.year, page.values.month)) + 14,
        )
        .unwrap();
        let cell = calendar::cell_rect(calendar, index);
        let (x, y) = (
            u16::try_from(cell.x + 4).unwrap(),
            u16::try_from(cell.y + 4).unwrap(),
        );
        press_and_tap(&mut page, x, y);
        assert_eq!(page.values.day, 15);
    }

    #[test]
    fn a_tap_on_the_inline_wheel_picks_its_row() {
        let mut page = PlannerPage::default();
        let area = page.scroll.area();
        let wheel = layout(&page).slot(wheel::PAINT_SLOT).expect("a wheel");
        let target = wheel.y + wheel.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let wheel = layout(&page).slot(wheel::PAINT_SLOT).expect("a wheel");
        let m = wheel::metrics(wheel);
        let x = u16::try_from(wheel.x + wheel.w / 2).unwrap();
        let y = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
        press_and_tap(&mut page, x, y);
        assert_eq!(page.inline.index(), 10, "one row below nine");
    }

    #[test]
    fn a_swipe_on_the_inline_wheel_keeps_the_rows_it_crossed() {
        let mut page = PlannerPage::default();
        let area = page.scroll.area();
        let wheel = layout(&page).slot(wheel::PAINT_SLOT).expect("a wheel");
        let target = wheel.y + wheel.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let wheel = layout(&page).slot(wheel::PAINT_SLOT).expect("a wheel");
        let m = wheel::metrics(wheel);
        let x = u16::try_from(wheel.x + wheel.w / 2).unwrap();
        let start = u16::try_from(m.centre).unwrap();
        let end = u16::try_from(m.centre - i32::from(m.row_h)).unwrap();
        press_drag_swipe(&mut page, x, start, end);
        assert_eq!(page.inline.index(), 10, "the lift keeps the crossed row");
        assert_eq!(page.snapshot().hour, 10, "the reading follows the wheel");
    }

    /// The damage a fresh frame of `after` needs against `before`, from the framework's
    /// fingerprints: the page names no rectangle itself.
    fn damage_between(before: &FrameSnapshot, after: &FrameSnapshot) -> FrameDamage {
        let tight = BoxConstraints::tight(PANEL_COLUMNS as i32 * PX, CONTENT_BOTTOM as i32 * PX);
        let mut first = FramePrint::new();
        {
            let mut ui = headless();
            declare(before, &mut ui);
            let mut ignore = |_: u8, _: &mut Canvas<'_>, _: Rect| {};
            ui.paint_measured(
                tight,
                &mut first,
                Source::Full,
                FrameDamage::NONE,
                &mut ignore,
            );
        }
        let mut next = FramePrint::new();
        let mut ui = headless();
        declare(after, &mut ui);
        let mut ignore = |_: u8, _: &mut Canvas<'_>, _: Rect| {};
        let mut probe = next;
        ui.paint_measured(
            tight,
            &mut probe,
            Source::Full,
            FrameDamage::NONE,
            &mut ignore,
        );
        assert!(
            format!("{first:?}") != format!("{probe:?}"),
            "no fingerprint moved"
        );
        let mut ui = headless();
        declare(after, &mut ui);
        ui.paint_measured(
            tight,
            &mut next,
            Source::Diff {
                prev: Some(&first),
                moved: true,
            },
            FrameDamage::NONE,
            &mut ignore,
        )
    }

    #[test]
    fn a_wheel_frame_repaints_only_what_moved() {
        let mut page = PlannerPage::default();
        page.park(300);
        let base = page.snapshot();
        let frame = |dialog: PickerOpen, minute: u16, hour: u8| {
            let mut planner = base;
            planner.dialog.open = dialog;
            planner.dialog.time = time_picker::TimeView {
                wheels: [
                    WheelView {
                        position: 9 * 256,
                        count: 24,
                        wrap: true,
                        moving: false,
                    },
                    WheelView {
                        position: i32::from(minute) * 256,
                        count: 60,
                        wrap: true,
                        moving: false,
                    },
                    WheelView {
                        position: 30 * 256,
                        count: 60,
                        wrap: true,
                        moving: false,
                    },
                ],
                columns: 3,
            };
            planner.hour = hour;
            planner.inline = WheelView {
                position: i32::from(hour) * 256,
                count: 24,
                wrap: true,
                moving: false,
            };
            let mut pages = PageSnapshot::default();
            pages.planner = planner;
            FrameSnapshot {
                page: PageId::Planner,
                pages,
                ..FrameSnapshot::default()
            }
        };

        let body = picker::frame(OVERLAY).body;
        let column = time_picker::column_rect(body, 3, 1);
        let dialog = damage_between(
            &frame(PickerOpen::Time, 5, 9),
            &frame(PickerOpen::Time, 6, 9),
        );
        assert_eq!(
            dialog.rects(),
            &[DamageRect::new(
                column.x as u16,
                column.y as u16,
                column.w as u16,
                column.h as u16
            )],
            "only the minute column's pixels moved"
        );

        let inline = damage_between(
            &frame(PickerOpen::None, 5, 9),
            &frame(PickerOpen::None, 5, 10),
        );
        assert_eq!(inline.rects().len(), 2, "the wheel and the reading line");
        let area = base.area.rect;
        for rect in inline.rects() {
            assert!(
                area.contains(i32::from(rect.x), i32::from(rect.y)),
                "the wheel's marks stay inside the viewport: {rect:?}"
            );
        }
        let painted: u32 = inline
            .rects()
            .iter()
            .map(|rect| u32::from(rect.w) * u32::from(rect.h))
            .sum();
        assert!(
            painted < (PANEL_COLUMNS * CONTENT_BOTTOM) as u32 / 4,
            "the frame is a corner of the page, not the page"
        );

        assert!(
            damage_between(
                &frame(PickerOpen::None, 5, 9),
                &frame(PickerOpen::Time, 5, 9)
            )
            .is_full(),
            "opening the dialog changes the tree, so every pixel is painted"
        );
    }

    #[test]
    fn a_swipe_on_a_date_wheel_moves_that_column() {
        let mut page = PlannerPage::default();
        tap(&mut page, Action::DateOpen.tag());
        let body = picker::frame(OVERLAY).body;
        let month = date_picker::column_rect(body, 1);
        let m = wheel::metrics(month);
        let x = u16::try_from(month.x + month.w / 2).unwrap();
        let start = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
        let end = u16::try_from(m.centre).unwrap();
        press_drag_swipe(&mut page, x, start, end);
        assert_eq!(page.dialog.date().1, 12, "one row up from November");
        tap(&mut page, Action::DialogOk.tag());
        assert_eq!(page.values.month, 12, "OK commits the date");
    }

    #[test]
    fn a_swipe_on_a_dialog_wheel_moves_that_column() {
        let mut page = PlannerPage::default();
        tap(&mut page, Action::TimeOpen.tag());
        let body = picker::frame(OVERLAY).body;
        let minute = time_picker::column_rect(body, 3, 1);
        let m = wheel::metrics(minute);
        let x = u16::try_from(minute.x + minute.w / 2).unwrap();
        let start = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
        let end = u16::try_from(m.centre).unwrap();
        press_drag_swipe(&mut page, x, start, end);
        assert_eq!(page.dialog.time().1, 6, "one row up from five");
        assert_eq!(page.snapshot().dialog.time.wheels[1].index(), 6);
        tap(&mut page, Action::DialogOk.tag());
        assert_eq!(page.values.minute, 6, "OK commits the wheel");
    }

    #[test]
    fn the_stars_and_the_month_buttons_change_their_values() {
        let mut page = PlannerPage::default();
        tap_at(&mut page, Action::Rating.tag(), 2);
        assert_eq!(page.values.rating, 3);
        tap_at(&mut page, Action::Rating.tag(), 4);
        assert_eq!(page.values.rating, 5);
    }

    #[test]
    fn the_date_dialog_opens_on_wheels_at_panel_size_and_commits_on_ok() {
        let mut page = PlannerPage::default();
        tap(&mut page, Action::DateOpen.tag());
        assert_eq!(
            page.dialog.open(),
            PickerOpen::Date,
            "the panel body is too short for a grid"
        );
        let body = picker::frame(OVERLAY).body;
        let month = date_picker::column_rect(body, 1);
        let m = wheel::metrics(month);
        let x = u16::try_from(month.x + month.w / 2).unwrap();
        let y = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
        press_and_tap(&mut page, x, y);
        assert_eq!(page.dialog.date().1, 12, "the month wheel turned once");
        tap(&mut page, Action::DialogOk.tag());
        assert_eq!(page.dialog.open(), PickerOpen::None);
        assert_eq!(page.values.month, 12);
    }

    #[test]
    fn the_time_dialog_opens_on_three_columns_and_cancels_without_a_commit() {
        let mut page = PlannerPage::default();
        let before = (page.values.minute, page.values.second);
        tap(&mut page, Action::TimeOpen.tag());
        assert_eq!(page.dialog.open(), PickerOpen::Time);
        let body = picker::frame(OVERLAY).body;
        let minute = time_picker::column_rect(body, 3, 1);
        let m = wheel::metrics(minute);
        let x = u16::try_from(minute.x + minute.w / 2).unwrap();
        let y = u16::try_from(m.centre + i32::from(m.row_h)).unwrap();
        press_and_tap(&mut page, x, y);
        assert_eq!(page.dialog.time().1, 6);
        tap(&mut page, Action::DialogCancel.tag());
        assert_eq!(page.dialog.open(), PickerOpen::None);
        assert_eq!((page.values.minute, page.values.second), before);
    }

    #[test]
    fn a_picker_press_paints_and_its_drag_does_not_scroll() {
        let mut page = PlannerPage::default();
        let area = page.scroll.area();
        let picker = layout(&page)
            .slot(color_picker::PAINT_SLOT)
            .expect("a picker");
        let target = picker.y + picker.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let square = color_picker::square(
            layout(&page)
                .slot(color_picker::PAINT_SLOT)
                .expect("a picker"),
        );
        let (x, y) = (
            u16::try_from(square.right() - 1).unwrap(),
            u16::try_from(square.bottom() - 1).unwrap(),
        );
        send(&mut page, GestureEvent::Press { id: 0, x, y });
        assert_eq!((page.values.sat, page.values.val), (255, 0));
        let before = page.scroll.area().offset;
        send(
            &mut page,
            GestureEvent::Drag {
                id: 0,
                x,
                y: y - 20,
                at_ms: 20,
            },
        );
        assert_eq!(
            page.scroll.area().offset,
            before,
            "the picker owns the drag"
        );
        assert_ne!(page.values.val, 0);
    }

    #[test]
    fn a_scroll_frame_moves_only_the_gallery() {
        let mut page = PlannerPage::default();
        let before = FrameSnapshot {
            page: PageId::Planner,
            pages: PageSnapshot {
                planner: page.snapshot(),
                ..PageSnapshot::default()
            },
            ..FrameSnapshot::default()
        };
        page.scroll.apply(GalleryIntent::Scroll {
            area: 0,
            lines: 3,
            speed: 0,
        });
        let after = FrameSnapshot {
            page: PageId::Planner,
            pages: PageSnapshot {
                planner: page.snapshot(),
                ..PageSnapshot::default()
            },
            ..FrameSnapshot::default()
        };
        assert!(after.pages.planner.area.offset > 0);
        let shift = crate::services::gallery::shift(&before, &after).expect("a pure scroll");
        assert_eq!(shift.shifts()[0], after.pages.planner.area.offset);
    }
}
