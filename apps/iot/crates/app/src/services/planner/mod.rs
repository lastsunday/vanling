//! The planner-widget page: a month grid, a draggable hour wheel, a star row, an HSV picker,
//! and the date/time picker dialog.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Each, Row, Style, Text, Ui, Widget};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::BusinessIntent;
use crate::shared::model::{DeviceState, MonthDay, TimeOfDay};
use crate::shared::page::{self, Caption, OVERLAY, Scaffold};
use crate::shared::snapshot::{PageContext, PageSnapshot, PlannerSnapshot};
use crate::shared::ui::foundation::fmt;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::picker;
use crate::shared::ui::widgets::{
    Button, Picker, calendar, color_picker, rating, time_picker, wheel,
};

use super::{LocalPage, ScrollPage, Service};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannerBody {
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

pub type PlannerPage = ScrollPage<PlannerBody, 1>;

impl Default for PlannerBody {
    fn default() -> Self {
        let boot = PlannerSnapshot::default();
        Self {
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

impl PlannerBody {
    pub(crate) fn snapshot(&self) -> PlannerSnapshot {
        let picker = self.picker.picker();
        PlannerSnapshot {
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

    /// Writes what the dialog settled into the page's own record.
    fn commit(&mut self, commit: picker::Commit) {
        match commit {
            picker::Commit::Date(date) => self.date = date,
            picker::Commit::Time(time) => {
                self.inline.set_index(u16::from(time.hour));
                self.time = time;
            }
        }
    }
}

impl Service for PlannerBody {}

impl LocalPage for PlannerBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (&mut self.inline, &mut self.dialog, &mut self.picker)
    }

    fn on_action(&mut self, tag: u16, value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        self.picker.cancel();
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
            return None;
        }
        match tag {
            picker::OK => {
                if let Some(commit) = self.dialog.commit() {
                    self.commit(commit);
                }
            }
            picker::CANCEL => self.dialog.cancel(),
            calendar::TAG => self.date.set_day(value as u8),
            rating::TAG => {
                self.rating = (value as u8).saturating_add(1).min(rating::STARS);
            }
            _ => {}
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.planner = self.snapshot();
    }

    fn remeasure(&mut self, layout: &iot_core::ui::Layout) {
        self.dialog.set_overlay(page::overlay(layout.viewport()));
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.planner;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let theme = page::theme(snapshot);
        (
            Scaffold::new(
                t(Msg::PlannerTitle),
                snapshot.pages.scroll.first(),
                (
                    Caption::new(t(Msg::CapCalendar)),
                    pair(
                        theme.gap,
                        [
                            (Action::Prev.tag(), t(Msg::PrevMonth)),
                            (Action::Next.tag(), t(Msg::NextMonth)),
                        ],
                    ),
                    calendar::Calendar::new(calendar::TAG, w.date.year, w.date.month, w.date.day)
                        .fill(),
                    Caption::new(t(Msg::CapTimePicker)),
                    wheel::HourWheel::new(wheel::TAG, w.inline, time_picker::HOUR_LABELS),
                    Caption::new(t(Msg::CapDatetime)),
                    pair(
                        theme.gap,
                        [
                            (Action::DateOpen.tag(), t(Msg::Date)),
                            (Action::TimeOpen.tag(), t(Msg::Time)),
                        ],
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(t(Msg::Date), page::RUN),
                            Text::new(fmt::date(w.date.year, w.date.month, w.date.day), page::RUN),
                        ),
                    ),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(t(Msg::Time), page::RUN),
                            Text::new(
                                fmt::time(w.time.hour, w.time.minute, w.time.second),
                                page::RUN,
                            ),
                        ),
                    ),
                    Caption::new(t(Msg::CapRating)),
                    rating::Stars::new(rating::TAG, rating::STARS, w.rating),
                    Caption::new(t(Msg::CapColorPicker)),
                    color_picker::Swatch::new(
                        color_picker::TAG,
                        Picker {
                            hue: w.hue,
                            sat: w.sat,
                            val: w.val,
                        },
                    ),
                ),
            ),
            DialogView {
                dialog: w.dialog,
                lang,
            },
        )
    }
}

/// The picker dialog paints its own leaves; `Children` lets it ride in the page's value tree.
struct DialogView {
    dialog: picker::PickerViewData,
    lang: Lang,
}

impl Children for DialogView {
    fn build(self, ui: &mut Ui<'_, '_>) {
        self.dialog
            .declare(ui, page::overlay(ui.viewport()), self.lang);
    }
}

/// The two half-width buttons one row holds.
fn pair(gap: i16, buttons: [(u16, &'static [u8]); 2]) -> impl Widget {
    Row::new(
        Style::new().gap(gap),
        Each::new(buttons, move |(tag, label)| {
            page::sized(Button::new(label).tag(tag), move |width| (width - gap) / 2)
        }),
    )
}
