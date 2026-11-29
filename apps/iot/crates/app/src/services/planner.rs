//! The planner-widget page: a month grid, a draggable hour wheel, a star row, an HSV picker,
//! and the date/time picker dialog.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Rect, Style, Ui};

use crate::shared::gesture::GestureLayers;
use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::page::{self, CONTENT_W, OVERLAY};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, PlannerSnapshot};
use crate::shared::ui::fmt;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::picker::{self, PickerOpen};
use crate::shared::ui::widgets::{
    Button, Picker, calendar, color_picker, date_picker, rating, time_picker, wheel,
};

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

/// The page's own buttons; every family below names its own slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Prev = 1,
    Next,
    DateOpen,
    TimeOpen,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Prev, Self::Next, Self::DateOpen, Self::TimeOpen];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannerPage {
    scroll: Scroller,
    /// The finger painting the picker, so its drags do not scroll the page.
    picker: Option<color_picker::Grab>,
    inline: wheel::Wheel,
    dialog: picker::Dialog,
    /// The two wheels' boxes, measured by the framework: a drag moves a row height of them.
    wheel_box: Option<Rect>,
    picker_box: Option<Rect>,
    values: PlannerSnapshot,
}

impl Default for PlannerPage {
    fn default() -> Self {
        let values = PlannerSnapshot::default();
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            picker: None,
            wheel_box: None,
            picker_box: None,
            inline: wheel::Wheel::new(u16::from(values.hour), 24, true),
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

    fn sample_picker(&mut self, picker: Rect, x: u16, y: u16) {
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
        if tag == calendar::TAG {
            let days = calendar::days_in_month(self.values.year, self.values.month);
            if value > 0 && value <= u16::from(days) {
                self.values.day = value as u8;
            }
            return;
        }
        if tag == rating::TAG {
            self.values.rating = value as u8 + 1;
            return;
        }
        match Action::from_tag(tag) {
            Some(Action::Prev) => self.shift_month(-1),
            Some(Action::Next) => self.shift_month(1),
            Some(Action::DateOpen) => {
                self.inline.cancel();
                self.dialog
                    .open_date(self.values.year, self.values.month, self.values.day);
            }
            Some(Action::TimeOpen) => {
                self.inline.cancel();
                self.dialog.open_time(
                    self.inline.index() as u8,
                    self.values.minute,
                    self.values.second,
                );
            }
            None => {}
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

    /// The dialog's buttons, by their tags; answers whether the tag was one of them.
    fn tap_dialog(&mut self, tag: u16, value: u16) -> bool {
        match tag {
            picker::OK => self.commit(),
            picker::CANCEL => self.dialog.cancel(),
            picker::PREV => self.dialog.turn(-1),
            picker::NEXT => self.dialog.turn(1),
            picker::DAY => self.dialog.pick_day(value as u8),
            _ => return false,
        }
        true
    }

    /// The open dialog owns the panel: its wheels, then its buttons.
    fn dialog_gesture(&self, op: &InputIntent) -> Option<GestureIntent> {
        let at = |y: u16| i16::try_from(y).unwrap_or(i16::MAX);
        match op.event {
            InputEvent::Gesture(GestureEvent::Press { id, x, y, .. }) => {
                let column = self.dialog.column_at(i32::from(x), i32::from(y))?;
                Some(GestureIntent::Wheel {
                    id,
                    column,
                    y: at(y),
                    at_ms: 0,
                })
            }
            InputEvent::Gesture(GestureEvent::Drag { id, y, at_ms, .. }) => {
                Some(GestureIntent::Wheel {
                    id,
                    column: self.dialog.held(id)?,
                    y: at(y),
                    at_ms,
                })
            }
            InputEvent::Gesture(GestureEvent::Tap {
                id, x, y, at_ms, ..
            }) => match self.dialog.held(id) {
                Some(_) => Some(GestureIntent::WheelEnd {
                    id,
                    y: at(y),
                    at_ms,
                }),
                None => {
                    let (tag, value) = self.dialog.tap(i32::from(x), i32::from(y))?;
                    Some(GestureIntent::Tap { tag, value })
                }
            },
            InputEvent::Gesture(GestureEvent::Swipe {
                id, end_y, at_ms, ..
            }) => self.dialog.held(id).map(|_| GestureIntent::WheelEnd {
                id,
                y: at(end_y),
                at_ms,
            }),
            _ => None,
        }
    }

    /// A fresh finger on the inline wheel: the press picks its column.
    fn wheel_press(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Press { id, x, y, .. }) = op.event else {
            return None;
        };
        let rect = target.control(wheel::TAG)?.rect;
        let column = wheel::column_at(rect, 1, i32::from(x), i32::from(y))?;
        Some(GestureIntent::Wheel {
            id,
            column,
            y: i16::try_from(y).unwrap_or(i16::MAX),
            at_ms: 0,
        })
    }

    /// The wheel's own finger: it moves the column, and its lift settles it.
    fn wheel_hold(&self, op: &InputIntent) -> Option<GestureIntent> {
        let at = |y: u16| i16::try_from(y).unwrap_or(i16::MAX);
        match op.event {
            InputEvent::Gesture(GestureEvent::Drag { id, y, at_ms, .. }) => {
                Some(GestureIntent::Wheel {
                    id,
                    column: self.inline.held(id)?,
                    y: at(y),
                    at_ms,
                })
            }
            InputEvent::Gesture(GestureEvent::Tap { id, y, at_ms, .. }) => {
                self.inline.held(id)?;
                Some(GestureIntent::WheelEnd {
                    id,
                    y: at(y),
                    at_ms,
                })
            }
            InputEvent::Gesture(GestureEvent::Swipe {
                id, end_y, at_ms, ..
            }) => {
                self.inline.held(id)?;
                Some(GestureIntent::WheelEnd {
                    id,
                    y: at(end_y),
                    at_ms,
                })
            }
            _ => None,
        }
    }

    /// The picker owns this finger until it lifts, so its drags never scroll the page.
    fn picker_gesture(&self, op: &InputIntent) -> Option<GestureIntent> {
        let grab = self.picker?;
        match op.event {
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, .. }) if grab.held(id) => {
                Some(GestureIntent::Point {
                    id,
                    tag: color_picker::TAG,
                    x,
                    y,
                })
            }
            InputEvent::Gesture(
                GestureEvent::Tap { id, .. }
                | GestureEvent::Swipe { id, .. }
                | GestureEvent::LongPress { id, .. },
            ) if grab.held(id) => Some(GestureIntent::Tap {
                tag: color_picker::TAG,
                value: 0,
            }),
            _ => None,
        }
    }

    /// The page's own controls under a fresh finger.
    fn control_gesture(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Press { id, x, y, .. }) => {
                target.control(color_picker::TAG)?;
                Some(GestureIntent::Point {
                    id,
                    tag: color_picker::TAG,
                    x,
                    y,
                })
            }
            InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) if !self.scroll.dragging() => {
                let (x, y) = (i32::from(x), i32::from(y));
                let hit = target.hit()?;
                let value = match hit.tag {
                    calendar::TAG => u16::from(calendar::day_at(
                        hit.rect,
                        self.values.year,
                        self.values.month,
                        x,
                        y,
                    )?),
                    rating::TAG => u16::from(rating::star_at(hit.rect, 5, x, y)?),
                    color_picker::TAG => {
                        color_picker::point_at(hit.rect, x, y)?;
                        0
                    }
                    _ => return None,
                };
                Some(GestureIntent::Tap {
                    tag: hit.tag,
                    value,
                })
            }
            _ => None,
        }
    }
}

impl super::Service for PlannerPage {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Gesture { intent, .. } = intent else {
            return (None, Effects::default());
        };
        match *intent {
            GestureIntent::Tap { tag, value } => {
                self.picker = None;
                if !self.tap_dialog(tag, value) {
                    self.tap_tag(tag, value);
                }
            }
            GestureIntent::Point { id, tag, x, y } if tag == color_picker::TAG => {
                if let Some(rect) = self.picker_box {
                    self.picker = Some(color_picker::Grab::press(rect, id));
                    self.sample_picker(rect, x, y);
                }
            }
            GestureIntent::Wheel {
                id,
                column,
                y,
                at_ms,
            } => match self.dialog.open() {
                PickerOpen::None => {
                    let rect = self.wheel_box.unwrap_or_default();
                    self.inline.step(id, column, rect, y, at_ms);
                }
                _ => self.dialog.step(id, column, y, at_ms),
            },
            GestureIntent::WheelEnd { id, y, at_ms } => {
                if !self.dialog.end(id, y, at_ms) {
                    let rect = self.wheel_box.unwrap_or_default();
                    self.inline.end(id, rect, y, at_ms);
                }
            }
            _ => self.picker = None,
        }
        self.scroll.apply(*intent);
        (None, Effects::default())
    }
}

impl GestureLayers for PlannerPage {
    fn overlay(&self) -> bool {
        self.dialog.open() != PickerOpen::None
    }

    fn captured(&self, id: u8) -> bool {
        self.inline.held(id).is_some() || self.picker.is_some_and(|grab| grab.held(id))
    }

    fn modal_bind(&self, op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        self.dialog_gesture(op)
    }

    fn held_bind(&self, op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        self.wheel_hold(op).or_else(|| self.picker_gesture(op))
    }

    fn fresh_bind(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        self.wheel_press(op, target)
            .or_else(|| self.control_gesture(op, target))
    }
}

impl super::LocalPage for PlannerPage {
    fn bind(
        &self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        GestureLayers::route(
            self,
            op,
            &Target::new(layout, &op.event),
            state.page().code(),
            Some(&self.scroll),
        )
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        self.wheel_box = layout.rect(wheel::TAG);
        self.picker_box = layout.rect(color_picker::TAG);
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.planner = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        let lang = snapshot.lang;
        let w = snapshot.pages.planner;
        let theme = *Theme::of(snapshot.theme);
        let mut date = [0u8; 12];
        let mut time = [0u8; 10];
        page::body(ui, |ui| {
            page::title(ui, Msg::PlannerTitle.bytes(lang));
            page::scroller(ui, w.area, |ui| {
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
                    calendar::Calendar::new(calendar::TAG, w.year, w.month, w.day).width(CONTENT_W),
                );
                page::caption(ui, Msg::CapTimePicker.bytes(lang), &theme);
                ui.add(wheel::HourWheel::new(
                    wheel::TAG,
                    w.inline,
                    time_picker::HOUR_LABELS,
                ));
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
                ui.add(rating::Stars::new(rating::TAG, 5, w.rating));
                page::caption(ui, Msg::CapColorPicker.bytes(lang), &theme);
                ui.add(color_picker::Swatch::new(
                    color_picker::TAG,
                    Picker {
                        hue: w.hue,
                        sat: w.sat,
                        val: w.val,
                    },
                ));
            });
        });
        w.dialog.declare(ui, OVERLAY, snapshot.lang);
    }

    fn descriptor() -> Descriptor {
        Descriptor::new(Self::view)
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
        self.picker = None;
        self.inline.cancel();
        self.dialog.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{LocalPage, Service};
    use crate::shared::i18n::Lang;
    use crate::shared::route::PageId;
    use crate::shared::surface::{finish, headless};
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
        let intent = BusinessIntent::Gesture {
            wire: PageId::Planner.code(),
            intent: GestureIntent::Tap { tag, value },
        };
        page.remeasure(&layout(page));
        page.apply(&intent, &mut state);
    }

    fn send(page: &mut PlannerPage, event: GestureEvent) {
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(event),
        };
        let mut state = DeviceState::default();
        let layout = layout(page);
        if let Some(bound) = page.bind(&op, &state, &layout) {
            page.remeasure(&layout);
            page.apply(&bound, &mut state);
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
    fn the_whole_page_fits_one_declaration() {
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
            calendar::TAG,
            wheel::TAG,
            Action::DateOpen.tag(),
            Action::TimeOpen.tag(),
            rating::TAG,
            color_picker::TAG,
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
        let calendar = layout(&page).rect(calendar::TAG).expect("a grid");
        let target = calendar.y + calendar.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let calendar = layout(&page).rect(calendar::TAG).expect("a grid");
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
        let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
        let target = wheel.y + wheel.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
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
        let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
        let target = wheel.y + wheel.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let wheel = layout(&page).rect(wheel::TAG).expect("a wheel");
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
            PlannerPage::view(before, &mut ui);
            ui.paint_measured(tight, &mut first, Source::Full, FrameDamage::NONE);
        }
        let mut next = FramePrint::new();
        let mut ui = headless();
        PlannerPage::view(after, &mut ui);
        let mut probe = next;
        ui.paint_measured(tight, &mut probe, Source::Full, FrameDamage::NONE);
        assert!(
            format!("{first:?}") != format!("{probe:?}"),
            "no fingerprint moved"
        );
        let mut ui = headless();
        PlannerPage::view(after, &mut ui);
        ui.paint_measured(
            tight,
            &mut next,
            Source::Diff {
                prev: Some(&first),
                moved: true,
            },
            FrameDamage::NONE,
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
        tap(&mut page, picker::OK);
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
        tap(&mut page, picker::OK);
        assert_eq!(page.values.minute, 6, "OK commits the wheel");
    }

    #[test]
    fn the_stars_and_the_month_buttons_change_their_values() {
        let mut page = PlannerPage::default();
        tap_at(&mut page, rating::TAG, 2);
        assert_eq!(page.values.rating, 3);
        tap_at(&mut page, rating::TAG, 4);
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
        tap(&mut page, picker::OK);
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
        tap(&mut page, picker::CANCEL);
        assert_eq!(page.dialog.open(), PickerOpen::None);
        assert_eq!((page.values.minute, page.values.second), before);
    }

    #[test]
    fn a_picker_press_paints_and_its_drag_does_not_scroll() {
        let mut page = PlannerPage::default();
        let area = page.scroll.area();
        let picker = layout(&page).rect(color_picker::TAG).expect("a picker");
        let target = picker.y + picker.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let square = color_picker::square(layout(&page).rect(color_picker::TAG).expect("a picker"));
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
    fn a_scroll_frame_moves_only_the_page() {
        let mut page = PlannerPage::default();
        let before = FrameSnapshot {
            page: PageId::Planner,
            pages: PageSnapshot {
                planner: page.snapshot(),
                ..PageSnapshot::default()
            },
            ..FrameSnapshot::default()
        };
        page.scroll.apply(GestureIntent::Scroll {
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
        let shift = crate::shared::scroll::shift(&before, &after).expect("a pure scroll");
        assert_eq!(shift.shifts()[0], after.pages.planner.area.offset);
    }
}
