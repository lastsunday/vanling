//! The data-widget page: a table whose rows pick, a chart that drives the gauge, a sliding row,
//! and the overlay family.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Row, Text};

use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::BusinessIntent;
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W, Caption, Scaffold, Section};
use crate::shared::snapshot::{DataSnapshot, PageContext, PageSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::ButtonKind;
use crate::shared::ui::interaction::controller::Controller;
use crate::shared::ui::interaction::overlay;
use crate::shared::ui::widgets::{
    Button, Card, Chart, Descriptions, Dialog, EmptyState, EmptyTone, Gauge, PopupMenu, Reveal,
    Sheet, Sparkline, SwipeRow, Table, chart, dialog, gauge, popup_menu, sheet, table,
};

use super::{LocalPage, Service};

/// The page's own controls; the marks and overlay rows name their own slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Swipe = 1,
    Empty,
    Retry,
    DialogOpen,
    MenuOpen,
    SheetOpen,
    Dismiss,
    /// One whole-panel overlay, tagged so a point on it lands here rather than on the page
    /// under it. The family turns the point into an item.
    MenuCard,
    SheetCard,
    DialogCard,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Swipe,
        Self::Empty,
        Self::Retry,
        Self::DialogOpen,
        Self::MenuOpen,
        Self::SheetOpen,
        Self::Dismiss,
        Self::MenuCard,
        Self::SheetCard,
        Self::DialogCard,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

const MENU_ITEMS: [Msg; 3] = [Msg::Name, Msg::Mail, Msg::Save];
const SHEET_ROWS: [Msg; 2] = [Msg::Name, Msg::Mail];

fn menu_item(index: u8, lang: Lang) -> &'static [u8] {
    MENU_ITEMS[usize::from(index).min(MENU_ITEMS.len() - 1)].bytes(lang)
}

fn sheet_row(index: u8, lang: Lang) -> &'static [u8] {
    SHEET_ROWS[usize::from(index).min(SHEET_ROWS.len() - 1)].bytes(lang)
}

/// The samples the three data marks draw.
const BARS: [u8; 6] = [30, 55, 20, 80, 45, 65];
const CELLS: [&[u8]; 3] = [b"CPU", b"MEM", b"NET"];
const ROWS: [[&[u8]; 3]; 4] = [
    [b"12", b"40%", b"up"],
    [b"13", b"42%", b"up"],
    [b"14", b"38%", b"idle"],
    [b"15", b"51%", b"dn"],
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataBody {
    reveal: Reveal,
    menu: overlay::State,
    sheet: overlay::State,
    dialog: overlay::State,
    view: DataSnapshot,
}

pub type DataPage = crate::services::ScrollPage<DataBody, 1>;

impl Default for DataBody {
    fn default() -> Self {
        Self {
            reveal: Reveal::new(Action::Swipe.tag()),
            menu: overlay::State::new(Action::MenuOpen.tag(), Action::Dismiss.tag()),
            sheet: overlay::State::new(Action::SheetOpen.tag(), Action::Dismiss.tag()),
            dialog: overlay::State::new(Action::DialogOpen.tag(), dialog::CANCEL),
            view: DataSnapshot {
                gauge: BARS[0],
                ..DataSnapshot::default()
            },
        }
    }
}

impl DataBody {
    fn snapshot(&self) -> DataSnapshot {
        DataSnapshot {
            reveal: self.reveal.offset(),
            dialog: self.dialog.open(),
            menu_open: self.menu.open(),
            sheet_open: self.sheet.open(),
            menu_anchor: self.menu.anchor(),
            ..self.view
        }
    }

    fn tap(&mut self, tag: u16, value: u16) {
        match tag {
            table::TAG if usize::from(value) < ROWS.len() => {
                self.view.table = Some(u8::try_from(value).unwrap_or(0));
            }
            chart::TAG if usize::from(value) < BARS.len() => {
                let column = u8::try_from(value).unwrap_or(0);
                self.view.bar = Some(column);
                self.view.gauge = BARS[usize::from(column)];
            }
            gauge::TAG => {
                self.view.gauge = if self.view.gauge >= 100 {
                    0
                } else {
                    (self.view.gauge + 25).min(100)
                };
            }
            popup_menu::ITEM => {
                self.view.menu = u8::try_from(value).unwrap_or(0);
                self.menu.close();
            }
            sheet::ROW => {
                self.view.sheet = u8::try_from(value).unwrap_or(0);
                self.sheet.close();
            }
            dialog::OK | dialog::CANCEL => self.dialog.close(),
            _ => {
                if let Some(action) = Action::from_tag(tag) {
                    self.tap_action(action);
                }
            }
        }
    }

    fn tap_action(&mut self, action: Action) {
        match action {
            Action::Swipe => self.reveal.toggle(),
            Action::Empty => {
                self.view.empty = match self.view.empty {
                    EmptyTone::Empty => EmptyTone::Error,
                    EmptyTone::Error => EmptyTone::Success,
                    EmptyTone::Success => EmptyTone::Warning,
                    EmptyTone::Warning => EmptyTone::Empty,
                };
            }
            Action::Retry => self.view.empty = EmptyTone::Empty,
            // The trigger and dismiss tags belong to the overlay states.
            Action::DialogOpen | Action::MenuOpen | Action::SheetOpen | Action::Dismiss => {}
            // The card tags are hit targets only: `fresh` turns the point into an item.
            Action::MenuCard | Action::SheetCard | Action::DialogCard => {}
        }
    }
}

impl Service for DataBody {}

impl LocalPage for DataBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        (
            &mut self.reveal,
            &mut self.menu,
            &mut self.sheet,
            &mut self.dialog,
        )
    }

    fn on_action(&mut self, tag: u16, value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        self.tap(tag, value);
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.data = self.snapshot();
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.data;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        (
            Scaffold::new(
                t(Msg::DataTitle),
                snapshot.pages.scroll.first(),
                (
                    Caption::new(t(Msg::CapTable)),
                    Table::new(CELLS, ROWS).selected(w.table).width(CONTENT_W),
                    Caption::new(t(Msg::CapChart)),
                    Chart::new(&BARS).selected(w.bar).width(CONTENT_W),
                    Caption::new(t(Msg::CapGauge)),
                    Gauge::new(w.gauge).width(CONTENT_W),
                    Caption::new(t(Msg::CapSparkline)),
                    Sparkline::new(&BARS).width(CONTENT_W),
                    Caption::new(t(Msg::CapSwipe)),
                    SwipeRow::new(t(Msg::Row), t(Msg::Detail), '#')
                        .reveal(w.reveal)
                        .action(t(Msg::Delete))
                        .width(CONTENT_W)
                        .tag(Action::Swipe.tag()),
                    Caption::new(t(Msg::CapEmpty)),
                    EmptyState::new(t(Msg::Empty), t(Msg::TapRetry))
                        .tone(w.empty)
                        .action(t(Msg::Ok), Action::Retry.tag())
                        .width(CONTENT_W)
                        .tag(Action::Empty.tag()),
                    Caption::new(t(Msg::CapCard)),
                    Card::new(
                        t(Msg::Details),
                        Descriptions::new([
                            (t(Msg::Name), b"VANLING"),
                            (t(Msg::Mail), b"PANEL"),
                            (t(Msg::Date), b"12-06"),
                        ]),
                    )
                    .width(CONTENT_W),
                    Section::new(t(Msg::SectionOverlay)),
                    Caption::new(t(Msg::CapDialog)),
                    Button::new(t(Msg::Dialog))
                        .width(CONTENT_W)
                        .tag(Action::DialogOpen.tag()),
                    Caption::new(t(Msg::CapMenu)),
                    Button::new(t(Msg::MenuTitle))
                        .kind(ButtonKind::Outlined)
                        .width(CONTENT_W)
                        .tag(Action::MenuOpen.tag()),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(t(Msg::MenuTitle), page::RUN),
                            Text::new(menu_item(w.menu, lang), page::RUN),
                        ),
                    ),
                    Caption::new(t(Msg::CapSheet)),
                    Button::new(t(Msg::SortBy))
                        .kind(ButtonKind::Outlined)
                        .width(CONTENT_W)
                        .tag(Action::SheetOpen.tag()),
                    Row::new(
                        page::FIELD,
                        (
                            Text::new(t(Msg::SortBy), page::RUN),
                            Text::new(sheet_row(w.sheet, lang), page::RUN),
                        ),
                    ),
                ),
            ),
            PopupMenu::new(MENU_ITEMS.map(t), w.menu)
                .open(w.menu_open)
                .anchor(w.menu_anchor)
                .tag(Action::MenuCard.tag())
                .dismiss(Action::Dismiss.tag()),
            Sheet::new(t(Msg::SortBy), SHEET_ROWS.map(t), w.sheet)
                .open(w.sheet_open)
                .tag(Action::SheetCard.tag())
                .dismiss(Action::Dismiss.tag()),
            Dialog::new(
                t(Msg::Confirm),
                t(Msg::DialogBody),
                t(Msg::Ok),
                t(Msg::Cancel),
            )
            .open(w.dialog)
            .tag(Action::DialogCard.tag()),
        )
    }
}
