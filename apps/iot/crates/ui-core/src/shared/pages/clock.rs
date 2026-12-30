//! The device clock page: local time and fixed UTC offset, RTC availability, and the last
//! write result reported by the worker that owns the I²C bus.

use alloc::format;
use alloc::string::{String, ToString};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, SystemIntent};
use crate::shared::model::{CivilTime, ClockWrite, DeviceState, SensorSnapshot, UtcOffset};
use crate::shared::page::{self, Body, OVERLAY, RUN, Scroller, Title};
use crate::shared::pages::layer::REPAINT_FLOOR_MS;
use crate::shared::snapshot::{ClockSnapshot, FrameSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::ButtonKind;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::{Button, picker};
use crate::ui::{Children, Each, Row, Style, Text, Widget};

use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage, Service};

const FALLBACK_LOCAL: CivilTime = CivilTime {
    year: 2026,
    month: 1,
    date: 1,
    hour: 0,
    minute: 0,
    second: 0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockBody {
    pub draft: Option<CivilTime>,
    pub dialog: picker::Dialog,
}

impl Default for ClockBody {
    fn default() -> Self {
        let local = FALLBACK_LOCAL;
        Self {
            draft: None,
            dialog: picker::Dialog::new(
                OVERLAY,
                local.year,
                local.month,
                local.date,
                local.hour,
                local.minute,
                local.second,
            ),
        }
    }
}

impl ClockBody {
    fn local(&self, state: &DeviceState) -> CivilTime {
        self.draft
            .or_else(|| local_clock(state))
            .unwrap_or(FALLBACK_LOCAL)
    }

    fn commit(&mut self, commit: picker::Commit, state: &DeviceState) {
        let mut local = self.local(state);
        match commit {
            picker::Commit::Date(date) => {
                local.year = date.year;
                local.month = date.month;
                local.date = date.day;
            }
            picker::Commit::Time(time) => {
                local.hour = time.hour;
                local.minute = time.minute;
                local.second = time.second;
            }
        }
        if local.valid() {
            self.draft = Some(local);
        }
    }
}

impl Service for ClockBody {}

pub type ClockPage = ScrollPage<ClockBody, 1>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
    TzPrev = 1,
    TzNext,
    DateOpen,
    TimeOpen,
    Write,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::TzPrev,
        Self::TzNext,
        Self::DateOpen,
        Self::TimeOpen,
        Self::Write,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

fn format_time(time: CivilTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        time.year, time.month, time.date, time.hour, time.minute, time.second
    )
}

fn offset_label(offset: UtcOffset) -> String {
    let minutes = offset.minutes();
    let sign = if minutes < 0 { '-' } else { '+' };
    let magnitude = minutes.unsigned_abs();
    format!("UTC{sign}{:02}:{:02}", magnitude / 60, magnitude % 60)
}

fn rtc_status(sensors: &SensorSnapshot, lang: Lang) -> String {
    if sensors.clock().is_some() {
        Msg::ClockReady.text(lang).to_string()
    } else if !sensors.supported {
        Msg::ClockUnsupported.text(lang).to_string()
    } else if sensors.clock_present() || sensors.clock_invalid() {
        format!("! {}", Msg::EnvInvalid.text(lang))
    } else {
        Msg::EnvNoHardware.text(lang).to_string()
    }
}

fn write_status(write: ClockWrite, lang: Lang) -> String {
    match write {
        ClockWrite::Idle => Msg::ClockIdle.text(lang).to_string(),
        ClockWrite::Saving => Msg::ClockSaving.text(lang).to_string(),
        ClockWrite::Confirmed => Msg::ClockConfirmed.text(lang).to_string(),
        ClockWrite::Failed => format!("! {}", Msg::ClockFailed.text(lang)),
    }
}

fn local_clock(state: &DeviceState) -> Option<CivilTime> {
    state.local_clock()
}

fn line(label: &[u8], value: String) -> impl Children {
    Row::new(
        Style::new().width_len(page::FILL).between().middle(),
        (Text::new(label, RUN), Text::new(value, RUN)),
    )
}

impl LocalPage for ClockBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        &mut self.dialog
    }

    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = Action::from_tag(tag) {
            match action {
                Action::TzPrev => {
                    return Some(BusinessIntent::System(SystemIntent::SetTimezone(
                        state.timezone.prev(),
                    )));
                }
                Action::TzNext => {
                    return Some(BusinessIntent::System(SystemIntent::SetTimezone(
                        state.timezone.next(),
                    )));
                }
                Action::DateOpen => {
                    let local = self.local(state);
                    self.dialog.open_date(local.year, local.month, local.date);
                }
                Action::TimeOpen => {
                    let local = self.local(state);
                    self.dialog
                        .open_time(local.hour, local.minute, local.second);
                }
                Action::Write => {
                    if !state.sensors.clock_present() {
                        return None;
                    }
                    let local = self.draft.or_else(|| local_clock(state))?;
                    let utc = local.to_utc(state.timezone)?;
                    return Some(BusinessIntent::System(SystemIntent::SetClock(utc)));
                }
            }
            return None;
        }
        match tag {
            picker::OK => {
                if let Some(commit) = self.dialog.commit() {
                    self.commit(commit, state);
                }
            }
            picker::CANCEL => self.dialog.cancel(),
            _ => {}
        }
        None
    }

    fn on_leave(&mut self) {
        self.dialog.cancel();
        self.draft = None;
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.clock = ClockSnapshot {
            draft: self.draft,
            dialog: self.dialog.view(),
        };
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let theme = page::theme(snapshot);
        let t = move |msg: Msg| msg.bytes(lang);
        let rtc_present = snapshot.sensors.clock_present();
        let local = snapshot.pages.clock.draft.or_else(|| {
            snapshot
                .sensors
                .clock()
                .and_then(|utc| CivilTime::from_utc(utc, snapshot.timezone))
        });
        let local_text = local.map(format_time).unwrap_or_else(|| "--".to_string());
        let zone = offset_label(snapshot.timezone);
        let rtc = rtc_status(&snapshot.sensors, lang);
        let write = write_status(snapshot.clock_write, lang);
        let button = |label: &'static [u8], action: Action, kind: ButtonKind| {
            Button::new(label).kind(kind).tag(action.tag())
        };
        (
            Body((
                Title(t(Msg::ClockTitle)),
                Scroller::new(
                    snapshot.pages.scroll.first(),
                    (
                        line(t(Msg::ClockLocal), local_text),
                        Row::new(
                            Style::new().width_len(page::FILL).between().middle(),
                            (
                                Text::new(t(Msg::ClockZone), RUN),
                                Row::new(
                                    Style::new().gap(4).middle(),
                                    (
                                        button(b"<", Action::TzPrev, ButtonKind::Outlined),
                                        Text::new(zone, RUN),
                                        button(b">", Action::TzNext, ButtonKind::Outlined),
                                    ),
                                ),
                            ),
                        ),
                        line(t(Msg::ClockRtc), rtc),
                        line(t(Msg::ClockWriteLabel), write),
                        pair(
                            theme.gap,
                            [
                                (Action::DateOpen.tag(), t(Msg::Date)),
                                (Action::TimeOpen.tag(), t(Msg::Time)),
                            ],
                        ),
                        Button::new(t(Msg::ClockSet))
                            .kind(ButtonKind::Filled)
                            .state(State::NONE.then(State::DISABLED, !rtc_present))
                            .tag(Action::Write.tag()),
                        (!rtc_present).then(|| Text::new(t(Msg::ClockNoRtc), RUN)),
                    ),
                ),
            )),
            DialogView {
                dialog: snapshot.pages.clock.dialog,
                lang,
            },
        )
    }

    fn scroll_descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view)
            .with_repaint_ms(REPAINT_FLOOR_MS)
            .with_repaints(Repaint::When(clock_moved))
    }
}

/// The picker dialog paints its own leaves; `Children` lets it ride in the page's value tree.
pub struct DialogView {
    pub dialog: picker::PickerViewData,
    pub lang: Lang,
}

impl Children for DialogView {
    fn build(self, ui: &mut crate::ui::Ui<'_, '_>) {
        self.dialog
            .declare(ui, page::overlay(ui.viewport()), self.lang);
    }
}

/// The two half-width buttons the date and time pickers open from.
fn pair(gap: i16, buttons: [(u16, &'static [u8]); 2]) -> impl Widget {
    Row::new(
        Style::new().gap(gap),
        Each::new(buttons, move |(tag, label)| {
            page::sized(Button::new(label).tag(tag), move |width| (width - gap) / 2)
        }),
    )
}

/// The page redraws when the RTC inventory, offset, write result or local draft changes.
pub fn clock_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.sensors != next.sensors
        || prev.timezone != next.timezone
        || prev.clock_write != next.clock_write
        || prev.pages.clock != next.pages.clock
        || prev.pages.scroll.first() != next.pages.scroll.first()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::model::{SENSOR_READY, SensorEntry};
    use crate::shared::ui::widgets::picker::PickerOpen;

    fn rtc_state(utc: CivilTime) -> DeviceState {
        let mut state = DeviceState::default();
        state.sensors.supported = true;
        state
            .sensors
            .set(&[SensorEntry::ds3231(0x68, SENSOR_READY, utc)]);
        state
    }

    #[test]
    fn timezone_controls_and_picker_open_without_an_rtc() {
        let mut body = ClockBody::default();
        let state = DeviceState::default();
        assert_eq!(
            body.on_action(Action::TzNext.tag(), 0, &state),
            Some(BusinessIntent::System(SystemIntent::SetTimezone(
                UtcOffset::default().next()
            )))
        );
        assert_eq!(
            body.on_action(Action::TzPrev.tag(), 0, &state),
            Some(BusinessIntent::System(SystemIntent::SetTimezone(
                UtcOffset::default().prev()
            )))
        );

        assert_eq!(body.on_action(Action::DateOpen.tag(), 0, &state), None);
        assert!(matches!(
            body.dialog.open(),
            PickerOpen::Date | PickerOpen::Month
        ));
        assert_eq!(body.dialog.date(), (2026, 1, 1));
        assert_eq!(body.on_action(Action::TimeOpen.tag(), 0, &state), None);
        assert_eq!(body.dialog.open(), PickerOpen::Time);
        assert_eq!(body.dialog.time(), (0, 0, 0));
        assert_eq!(body.on_action(picker::CANCEL, 0, &state), None);
        assert_eq!(body.dialog.open(), PickerOpen::None);
    }

    #[test]
    fn picker_commits_date_and_time_to_local_draft_and_cancel_discards() {
        let state = rtc_state(CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 16,
            minute: 0,
            second: 0,
        });
        let mut body = ClockBody::default();
        assert_eq!(body.on_action(Action::DateOpen.tag(), 0, &state), None);
        assert_eq!(body.dialog.date(), (2027, 1, 1));
        body.dialog.open_date(2026, 12, 31);
        assert_eq!(body.on_action(picker::OK, 0, &state), None);
        assert_eq!(
            body.draft,
            Some(CivilTime {
                year: 2026,
                month: 12,
                date: 31,
                hour: 0,
                minute: 0,
                second: 0,
            })
        );

        assert_eq!(body.on_action(Action::TimeOpen.tag(), 0, &state), None);
        assert_eq!(body.dialog.date(), (2026, 12, 31));
        body.dialog.open_time(23, 59, 58);
        assert_eq!(body.on_action(picker::OK, 0, &state), None);
        let committed = CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 23,
            minute: 59,
            second: 58,
        };
        assert_eq!(body.draft, Some(committed));

        assert_eq!(body.on_action(Action::TimeOpen.tag(), 0, &state), None);
        body.dialog.open_time(1, 2, 3);
        assert_eq!(body.on_action(picker::CANCEL, 0, &state), None);
        assert_eq!(body.dialog.open(), PickerOpen::None);
        assert_eq!(body.draft, Some(committed));
    }

    #[test]
    fn leaving_closes_picker_and_clears_draft() {
        let mut body = ClockBody::default();
        body.draft = Some(CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 23,
            minute: 59,
            second: 58,
        });
        body.dialog.open_time(1, 2, 3);
        body.on_leave();
        assert_eq!(body.draft, None);
        assert_eq!(body.dialog.open(), PickerOpen::None);
    }

    #[test]
    fn publish_includes_the_open_picker() {
        let mut body = ClockBody::default();
        body.dialog.open_time(4, 5, 6);
        let mut pages = PageSnapshot::default();
        body.publish(&mut pages);
        assert_eq!(pages.clock.dialog.open, PickerOpen::Time);
        assert_eq!(pages.clock.dialog.time.wheels[0].index(), 4);
    }

    #[test]
    fn write_is_disabled_without_rtc_and_converts_local_time_to_utc() {
        let mut body = ClockBody::default();
        let state = DeviceState::default();
        body.draft = Some(CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 19,
            minute: 0,
            second: 0,
        });
        assert_eq!(body.on_action(Action::Write.tag(), 0, &state), None);

        let mut state = rtc_state(CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 20,
            minute: 0,
            second: 0,
        });
        state.timezone = UtcOffset::from_minutes(-300).expect("valid offset");
        assert_eq!(
            body.on_action(Action::Write.tag(), 0, &state),
            Some(BusinessIntent::System(SystemIntent::SetClock(CivilTime {
                year: 2027,
                month: 1,
                date: 1,
                hour: 0,
                minute: 0,
                second: 0,
            })))
        );
    }
}
