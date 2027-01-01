//! The device clock page: local time and fixed UTC offset, RTC availability, the last
//! write result, and the SNTP server and manual sync controls.
//!
//! Times are stored as UTC; the offset only projects local wall time for display and pickers.

use alloc::format;
use alloc::string::{String, ToString};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, SystemIntent};
use crate::shared::model::{
    CivilTime, ClockWrite, DeviceState, SNTP_SERVER_BYTES, SensorSnapshot, SntpServer, SntpSync,
    UtcOffset,
};
use crate::shared::page::{self, Body, Caption, Fit, OVERLAY, RUN, Scroller, Title};
use crate::shared::pages::layer::REPAINT_FLOOR_MS;
use crate::shared::snapshot::{ClockSnapshot, FrameSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::ButtonKind;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::widgets::keyboard::{self, Field};
use crate::shared::ui::widgets::{Button, Combobox, TextField, picker};
use crate::ui::{Children, Each, Either, Row, Style, Text, Widget};

use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage, Service};

const FALLBACK_LOCAL: CivilTime = CivilTime {
    year: 2026,
    month: 1,
    date: 1,
    hour: 0,
    minute: 0,
    second: 0,
};

const SERVER_CUSTOM_ROW: u8 = SntpServer::PRESETS.len() as u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockBody {
    pub draft: Option<CivilTime>,
    pub dialog: picker::Dialog,
    pub field: Field<SNTP_SERVER_BYTES>,
    pub seeded: bool,
    pub invalid: bool,
    /// The dropdown row being edited (`0..=3` preset, `4` custom); `None` follows the saved server.
    pub choice: Option<u8>,
    pub open: bool,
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
            field: Field::new(Action::SntpCustom.tag()),
            seeded: false,
            invalid: false,
            choice: None,
            open: false,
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

    fn selected(&self, state: &DeviceState) -> u8 {
        self.choice
            .or_else(|| state.sntp_server.preset_index())
            .unwrap_or(SERVER_CUSTOM_ROW)
    }

    fn seed_custom(&mut self, state: &DeviceState) {
        if state.sntp_server.preset_index().is_none() {
            self.field.set(state.sntp_server.as_bytes());
        } else {
            self.field.set(b"");
        }
        self.seeded = true;
    }

    fn clear_custom(&mut self) {
        self.field.blur();
        self.field.set(b"");
        self.seeded = false;
        self.invalid = false;
    }

    fn select_preset(&mut self, row: u8) {
        self.choice = Some(row);
        self.open = false;
        self.clear_custom();
    }

    fn select_custom(&mut self, state: &DeviceState) {
        self.choice = Some(SERVER_CUSTOM_ROW);
        self.open = false;
        self.invalid = false;
        self.seed_custom(state);
    }

    fn save_server(&mut self, state: &DeviceState) -> Option<BusinessIntent> {
        let selected = self.selected(state);
        if selected != SERVER_CUSTOM_ROW {
            let server = SntpServer::PRESETS[usize::from(selected)];
            self.open = false;
            self.choice = None;
            self.clear_custom();
            return Some(BusinessIntent::System(SystemIntent::SetSntpServer(server)));
        }
        if !self.seeded {
            self.seed_custom(state);
        }
        self.invalid = false;
        let text = self.field.text();
        let Ok(text) = core::str::from_utf8(text.as_bytes()) else {
            self.invalid = true;
            return None;
        };
        let Some(server) = SntpServer::from_text(text) else {
            self.invalid = true;
            return None;
        };
        self.field.set(server.as_str().as_bytes());
        self.seeded = true;
        self.choice = Some(SERVER_CUSTOM_ROW);
        Some(BusinessIntent::System(SystemIntent::SetSntpServer(server)))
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
    SntpMenu,
    SntpPreset0,
    SntpPreset1,
    SntpPreset2,
    SntpPreset3,
    SntpPickCustom,
    SntpCustom,
    SntpSave,
    SyncSntp,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::TzPrev,
        Self::TzNext,
        Self::DateOpen,
        Self::TimeOpen,
        Self::Write,
        Self::SntpMenu,
        Self::SntpPreset0,
        Self::SntpPreset1,
        Self::SntpPreset2,
        Self::SntpPreset3,
        Self::SntpPickCustom,
        Self::SntpCustom,
        Self::SntpSave,
        Self::SyncSntp,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

const SERVER_TAGS: [u16; 5] = [
    Action::SntpPreset0 as u16,
    Action::SntpPreset1 as u16,
    Action::SntpPreset2 as u16,
    Action::SntpPreset3 as u16,
    Action::SntpPickCustom as u16,
];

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

fn sync_status(sync: SntpSync, lang: Lang) -> String {
    match sync {
        SntpSync::Idle => Msg::ClockIdle.text(lang).to_string(),
        SntpSync::Syncing => Msg::ClockSyncing.text(lang).to_string(),
        SntpSync::Succeeded => Msg::ClockSynced.text(lang).to_string(),
        SntpSync::Failed => format!("! {}", Msg::ClockSyncFailed.text(lang)),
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

fn server_picker(snapshot: &FrameSnapshot, w: &ClockSnapshot, lang: Lang) -> impl Children {
    let t = move |msg: Msg| msg.bytes(lang);
    let saved_row = snapshot
        .sntp_server
        .preset_index()
        .unwrap_or(SERVER_CUSTOM_ROW);
    let selected = w
        .choice
        .filter(|row| *row <= SERVER_CUSTOM_ROW)
        .unwrap_or(saved_row);
    let query: &[u8] = match w.choice {
        Some(row) if row < SERVER_CUSTOM_ROW => SntpServer::PRESETS[usize::from(row)].as_bytes(),
        Some(_) => t(Msg::ClockCustomServer),
        None => snapshot.sntp_server.as_bytes(),
    };
    let options: [&[u8]; 5] = [
        SntpServer::PRESETS[0].as_bytes(),
        SntpServer::PRESETS[1].as_bytes(),
        SntpServer::PRESETS[2].as_bytes(),
        SntpServer::PRESETS[3].as_bytes(),
        t(Msg::ClockCustomServer),
    ];
    Combobox::new(query, options)
        .selected(Some(selected))
        .open(w.open)
        .field_tag(Action::SntpMenu.tag())
        .tags(SERVER_TAGS)
        .fill()
}

impl LocalPage for ClockBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (&mut self.dialog, &mut self.field)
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
                Action::SntpMenu => self.open = !self.open,
                Action::SntpPreset0 => self.select_preset(0),
                Action::SntpPreset1 => self.select_preset(1),
                Action::SntpPreset2 => self.select_preset(2),
                Action::SntpPreset3 => self.select_preset(3),
                Action::SntpPickCustom => self.select_custom(state),
                Action::SntpCustom => {
                    if self.selected(state) != SERVER_CUSTOM_ROW {
                        return None;
                    }
                    if !self.field.focused() {
                        if !self.seeded {
                            self.seed_custom(state);
                        }
                        self.invalid = false;
                        self.field.toggle();
                    }
                }
                Action::SntpSave => return self.save_server(state),
                Action::SyncSntp => {
                    return Some(BusinessIntent::System(SystemIntent::SyncSntp));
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
        self.choice = None;
        self.open = false;
        self.clear_custom();
    }

    fn focus(snapshot: &FrameSnapshot) -> u16 {
        if snapshot.pages.clock.focused {
            Action::SntpCustom.tag()
        } else {
            0
        }
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.clock = ClockSnapshot {
            draft: self.draft,
            dialog: self.dialog.view(),
            focused: self.field.focused(),
            text: self.field.text(),
            seeded: self.seeded,
            invalid: self.invalid,
            choice: self.choice,
            open: self.open,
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
        let sync = sync_status(snapshot.sntp_sync, lang);
        let saved_row = snapshot
            .sntp_server
            .preset_index()
            .unwrap_or(SERVER_CUSTOM_ROW);
        let selected = snapshot
            .pages
            .clock
            .choice
            .filter(|row| *row <= SERVER_CUSTOM_ROW)
            .unwrap_or(saved_row);
        let custom_selected = selected == SERVER_CUSTOM_ROW;
        let custom_text: &[u8] = if snapshot.pages.clock.seeded {
            snapshot.pages.clock.text.as_bytes()
        } else {
            snapshot.sntp_server.as_bytes()
        };
        let focused = snapshot.pages.clock.focused;
        let button = |label: &'static [u8], action: Action, kind: ButtonKind| {
            Button::new(label).kind(kind).tag(action.tag())
        };
        (
            Either::new(
                !focused,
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
                            Text::new(t(Msg::ClockSntp), RUN),
                            server_picker(snapshot, &snapshot.pages.clock, lang),
                            custom_selected.then(|| {
                                Fit(TextField::new(custom_text).tag(Action::SntpCustom.tag()))
                            }),
                            Button::new(t(Msg::ClockSaveServer))
                                .kind(ButtonKind::Outlined)
                                .tag(Action::SntpSave.tag()),
                            snapshot
                                .pages
                                .clock
                                .invalid
                                .then(|| Caption::new(t(Msg::ClockServerInvalid))),
                            Button::new(t(Msg::ClockSyncNow))
                                .kind(ButtonKind::Outlined)
                                .tag(Action::SyncSntp.tag()),
                            line(t(Msg::ClockSyncLabel), sync),
                        ),
                    ),
                )),
                editor(&snapshot.pages.clock, lang),
            ),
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

fn editor(w: &ClockSnapshot, lang: Lang) -> impl Children {
    let hint = if w.invalid {
        Msg::ClockServerInvalid.bytes(lang)
    } else {
        Msg::ClockCustomServer.bytes(lang)
    };
    keyboard::Editor::new(
        Fit(TextField::new(w.text.as_bytes())
            .tag(Action::SntpCustom.tag())
            .caret(w.text.cursor())
            .hint(hint)
            .invalid(w.invalid)),
        w.text,
    )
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

/// The page redraws when the RTC inventory, offset, write result, SNTP state or draft changes.
pub fn clock_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.sensors != next.sensors
        || prev.timezone != next.timezone
        || prev.clock_write != next.clock_write
        || prev.sntp_server != next.sntp_server
        || prev.sntp_sync != next.sntp_sync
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
    fn the_custom_server_editor_docks_the_field_above_the_keyboard() {
        use crate::shared::route::PageId;
        use crate::shared::surface::{finish, headless};
        use crate::ui::panel::CONTENT_BOTTOM;

        for invalid in [false, true] {
            let snapshot = FrameSnapshot {
                page: PageId::Clock,
                pages: PageSnapshot {
                    clock: ClockSnapshot {
                        focused: true,
                        invalid,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut ui = headless();
            ClockPage::view(&snapshot, &mut ui);
            finish(&mut ui);
            let layout = ui.geometry();
            let field = layout
                .rect(Action::SntpCustom.tag())
                .expect("the server field");
            let keys = layout.rect(keyboard::TAG).expect("the keyboard");
            assert_eq!(field.y, 8);
            assert_eq!(field.h, 44);
            assert_eq!(field.bottom(), keys.y);
            assert_eq!(keys.h, i32::from(keyboard::H));
            assert_eq!(keys.bottom(), CONTENT_BOTTOM as i32);
        }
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

    #[test]
    fn sntp_dropdown_edits_until_save_and_keeps_custom_editor_after_save() {
        let state = DeviceState::default();
        let mut body = ClockBody::default();
        assert_eq!(body.selected(&state), 0);

        assert_eq!(body.on_action(Action::SntpMenu.tag(), 0, &state), None);
        assert!(body.open);
        assert_eq!(body.on_action(Action::SntpMenu.tag(), 0, &state), None);
        assert!(!body.open);

        assert_eq!(body.on_action(Action::SntpPreset1.tag(), 0, &state), None);
        assert_eq!(body.selected(&state), 1);
        assert!(!body.open);
        assert!(!body.seeded);
        assert_eq!(
            body.on_action(Action::SntpSave.tag(), 0, &state),
            Some(BusinessIntent::System(SystemIntent::SetSntpServer(
                SntpServer::PRESETS[1]
            )))
        );
        assert_eq!(body.choice, None);

        assert_eq!(
            body.on_action(Action::SntpPickCustom.tag(), 0, &state),
            None
        );
        assert_eq!(body.choice, Some(SERVER_CUSTOM_ROW));
        assert!(body.seeded);
        assert_eq!(body.field.text().as_bytes(), b"");

        body.on_action(Action::SntpCustom.tag(), 0, &state);
        assert!(body.field.focused());
        body.field.set(b"bad..host");
        assert_eq!(body.on_action(Action::SntpSave.tag(), 0, &state), None);
        assert!(body.invalid);
        assert_eq!(body.choice, Some(SERVER_CUSTOM_ROW));

        body.field.set(b" Time.Example.Test ");
        assert_eq!(
            body.on_action(Action::SntpSave.tag(), 0, &state),
            Some(BusinessIntent::System(SystemIntent::SetSntpServer(
                SntpServer::from_text("time.example.test").expect("valid")
            )))
        );
        assert!(!body.invalid);
        assert_eq!(body.field.text().as_bytes(), b"time.example.test");
        assert_eq!(body.choice, Some(SERVER_CUSTOM_ROW));
        assert!(body.field.focused());
        assert_eq!(
            body.on_action(Action::SyncSntp.tag(), 0, &state),
            Some(BusinessIntent::System(SystemIntent::SyncSntp))
        );
    }

    #[test]
    fn saved_custom_server_stays_selected_and_prefilled() {
        let mut state = DeviceState::default();
        state.sntp_server = SntpServer::from_text("time.example.test").expect("valid");
        let body = ClockBody::default();
        assert_eq!(body.selected(&state), SERVER_CUSTOM_ROW);
        assert!(!body.seeded);
    }

    #[test]
    fn leaving_clears_the_custom_server_editor() {
        let state = DeviceState::default();
        let mut body = ClockBody::default();
        body.on_action(Action::SntpMenu.tag(), 0, &state);
        body.on_action(Action::SntpPickCustom.tag(), 0, &state);
        body.on_action(Action::SntpCustom.tag(), 0, &state);
        body.field.set(b"bad..host");
        body.on_action(Action::SntpSave.tag(), 0, &state);
        assert!(body.field.focused());
        assert!(body.invalid);
        body.on_leave();
        assert!(!body.open);
        assert_eq!(body.choice, None);
        assert!(!body.field.focused());
        assert!(!body.seeded);
        assert!(!body.invalid);
        assert!(body.field.text().as_bytes().is_empty());
    }

    #[test]
    fn sntp_state_changes_mark_the_clock_page_dirty() {
        let base = FrameSnapshot::default();
        assert!(!clock_moved(&base, &base));
        let mut next = base;
        next.sntp_server = SntpServer::PRESETS[2];
        assert!(clock_moved(&base, &next));
        let mut next = base;
        next.sntp_sync = SntpSync::Failed;
        assert!(clock_moved(&base, &next));
    }
}
