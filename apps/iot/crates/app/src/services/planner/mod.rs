//! The planner-widget page: a month grid, a draggable hour wheel, a star row, an HSV picker,
//! and the date/time picker dialog.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Style, Ui};

use crate::shared::gesture;
use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::{DeviceState, MonthDay, TimeOfDay};
use crate::shared::page::{self, CONTENT_W, OVERLAY};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, PlannerSnapshot};
use crate::shared::ui::fmt;
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::picker::{self, PickerOpen};
use crate::shared::ui::widgets::{
    Button, Picker, calendar, color_picker, rating, time_picker, wheel,
};

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannerPage {
    scroll: Scroller,
    /// The inline hour wheel and the finger turning it.
    inline: wheel::Wheel,
    /// The date/time dialog: its card, its wheels and its month grid.
    dialog: picker::Dialog,
    /// The HSV picker and the finger painting it.
    picker: color_picker::Touch,
    /// The day the grid marks and the dialog commits.
    date: MonthDay,
    rating: u8,
    /// The committed time, while the wheel may show another hour.
    time: TimeOfDay,
}

impl super::Service for PlannerPage {}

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

impl Default for PlannerPage {
    fn default() -> Self {
        let boot = PlannerSnapshot::default();
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            inline: wheel::Wheel::new(u16::from(boot.time.hour), 24, true),
            dialog: picker::Dialog::new(
                OVERLAY,
                boot.date.year,
                boot.date.month,
                boot.date.day,
                boot.time.hour,
                boot.time.minute,
                boot.time.second,
            ),
            picker: color_picker::Touch::new(Picker {
                hue: boot.hue,
                sat: boot.sat,
                val: boot.val,
            }),
            date: boot.date,
            rating: boot.rating,
            time: boot.time,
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
        let picker = self.picker.picker();
        PlannerSnapshot {
            area: self.scroll.view(),
            moving: self.scroll.moving(),
            date: self.date,
            time: TimeOfDay {
                hour: self.inline.index() as u8,
                ..self.time
            },
            rating: self.rating,
            hue: picker.hue,
            sat: picker.sat,
            val: picker.val,
            inline: self.inline.view(),
            dialog: self.dialog.view(),
        }
    }

    /// The page's input stage: the controls advance here, and whatever the record owes is
    /// written straight back into the page.
    fn deliver(&mut self, intent: GestureIntent) {
        self.scroll.apply(intent);
        match intent {
            GestureIntent::Tap { tag, value } => self.tap(tag, value),
            GestureIntent::Point { id, x, y, rect, .. } => {
                self.picker.press(rect, id, x, y);
            }
            GestureIntent::Wheel {
                id,
                column,
                y,
                at_ms,
                rect,
            } => match self.dialog.open() {
                PickerOpen::None => self.inline.step(id, column, rect, y, at_ms),
                _ => self.dialog.step(id, column, y, at_ms),
            },
            GestureIntent::WheelEnd { id, y, at_ms, rect } => {
                if !self.dialog.end(id, y, at_ms) {
                    self.inline.end(id, rect, y, at_ms);
                }
            }
            _ => self.picker.cancel(),
        }
    }

    /// One tap, resolved against the page's own controls and written into its record.
    fn tap(&mut self, tag: u16, value: u16) {
        self.picker.cancel();
        if let Some(answer) = self.dialog.apply(tag, value) {
            match answer {
                picker::Answer::Handled => {}
                picker::Answer::Commit(picker::Commit::Date(date)) => self.date = date,
                picker::Answer::Commit(picker::Commit::Time(time)) => {
                    self.inline.set_index(u16::from(time.hour));
                    self.time = time;
                }
            }
            return;
        }
        if let Some(action) = Action::from_tag(tag) {
            match action {
                Action::Prev => self.date.shift(-1),
                Action::Next => self.date.shift(1),
                Action::DateOpen => {
                    self.inline.cancel();
                    self.dialog
                        .open_date(self.date.year, self.date.month, self.date.day);
                }
                Action::TimeOpen => {
                    self.inline.cancel();
                    self.dialog.open_time(
                        self.inline.index() as u8,
                        self.time.minute,
                        self.time.second,
                    );
                }
            }
            return;
        }
        match tag {
            calendar::TAG => self.date.set_day(value as u8),
            rating::TAG => {
                self.rating = (value as u8).saturating_add(1).min(rating::STARS);
            }
            _ => {}
        }
    }
}

/// The page's own cells: the month grid and the star row, whose geometry the family owns.
impl GestureSource for PlannerPage {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
            return None;
        };
        let (x, y) = (i32::from(x), i32::from(y));
        let hit = target.hit()?;
        let value = match hit.tag {
            calendar::TAG => u16::from(calendar::day_at(
                hit.rect,
                self.date.year,
                self.date.month,
                x,
                y,
            )?),
            rating::TAG => u16::from(rating::star_at(hit.rect, rating::STARS, x, y)?),
            _ => return gesture::action_tap::<Action>(target),
        };
        Some(GestureIntent::Tap {
            tag: hit.tag,
            value,
        })
    }
}

impl super::LocalPage for PlannerPage {
    fn scrolling(&self) -> bool {
        self.scroll.moving()
    }

    fn stop_scrolling(&mut self, id: u8) {
        self.scroll.stop(id);
    }
    fn bind(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let target = Target::new(layout, &op.event);
        if let Some(intent) = gesture::sample(
            &[
                &self.dialog as &dyn GestureSource,
                &self.inline,
                &self.picker,
                self as &dyn GestureSource,
            ],
            op,
            &target,
            Some(&self.scroll),
        ) {
            self.deliver(intent);
        }
        None
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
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
                pair(
                    ui,
                    theme.gap,
                    [
                        (Action::Prev.tag(), Msg::PrevMonth.bytes(lang)),
                        (Action::Next.tag(), Msg::NextMonth.bytes(lang)),
                    ],
                );
                ui.add(
                    calendar::Calendar::new(calendar::TAG, w.date.year, w.date.month, w.date.day)
                        .width(CONTENT_W),
                );
                page::caption(ui, Msg::CapTimePicker.bytes(lang), &theme);
                ui.add(wheel::HourWheel::new(
                    wheel::TAG,
                    w.inline,
                    time_picker::HOUR_LABELS,
                ));
                page::caption(ui, Msg::CapDatetime.bytes(lang), &theme);
                pair(
                    ui,
                    theme.gap,
                    [
                        (Action::DateOpen.tag(), Msg::Date.bytes(lang)),
                        (Action::TimeOpen.tag(), Msg::Time.bytes(lang)),
                    ],
                );
                page::reading(
                    ui,
                    Msg::Date.bytes(lang),
                    fmt::date(w.date.year, w.date.month, w.date.day, &mut date),
                );
                page::reading(
                    ui,
                    Msg::Time.bytes(lang),
                    fmt::time(w.time.hour, w.time.minute, w.time.second, &mut time),
                );
                page::caption(ui, Msg::CapRating.bytes(lang), &theme);
                ui.add(rating::Stars::new(rating::TAG, rating::STARS, w.rating));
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
        self.picker.cancel();
        self.inline.cancel();
        self.dialog.cancel();
    }
}

/// The two half-width buttons one row holds.
fn pair(ui: &mut Ui<'_, '_>, gap: i16, buttons: [(u16, &[u8]); 2]) {
    ui.row(Style::new().gap(gap), |ui| {
        for (tag, label) in buttons {
            ui.add(Button::new(label).width((CONTENT_W - gap) / 2).tag(tag));
        }
    });
}
