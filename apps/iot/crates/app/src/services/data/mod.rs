//! The data-widget page: a table whose rows pick, a chart that drives the gauge, a sliding row,
//! and the overlay family.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::text::format_u16;
use iot_core::ui::{Layout, Rect, Style, Ui};

use crate::shared::gesture;
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W, OVERLAY};
use crate::shared::snapshot::{DataSnapshot, FrameSnapshot, PageSnapshot};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::{ButtonKind, Theme};
use crate::shared::ui::widgets::{
    Button, EmptyState, EmptyTone, PopupMenu, REVEAL_MAX, Reveal, Sheet, SheetEdge, SwipeAction,
    Table, chart, dialog, gauge, popup_menu, sheet, table,
};

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

const TABLE_H: i16 = table::HEADER_H + 4 * table::ROW_H;
const CHART_H: i16 = page::TOUCH * 2;
const GAUGE_H: i16 = page::TOUCH * 2;

/// The page's own controls; the marks and overlay rows name their own slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Swipe = 1,
    Empty,
    DialogOpen,
    MenuOpen,
    SheetOpen,
    Dismiss,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[
        Self::Swipe,
        Self::Empty,
        Self::DialogOpen,
        Self::MenuOpen,
        Self::SheetOpen,
        Self::Dismiss,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

/// The layer over the page, if one is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Overlay {
    Dialog,
    Menu,
    Sheet,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct DataState {
    table: Option<u8>,
    bar: Option<u8>,
    gauge: u8,
    empty_error: bool,
    dialog: bool,
    menu: u8,
    sheet: u8,
    menu_open: bool,
    sheet_open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPage {
    scroll: Scroller,
    /// The trigger's bottom edge in panel pixels, taken when the menu opens.
    anchor: i16,
    /// The trigger's box, measured by the framework: the anchor is read off it in `apply`.
    trigger: Option<Rect>,
    reveal: Reveal,
    values: DataState,
}

impl Default for DataPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            anchor: 0,
            trigger: None,
            reveal: Reveal::default(),
            values: DataState {
                gauge: BARS[0],
                ..DataState::default()
            },
        }
    }
}

impl DataPage {
    /// The trigger's bottom edge in panel pixels, so the menu hangs under it.
    fn menu_anchor(&self) -> i16 {
        self.anchor
    }

    fn snapshot(&self) -> DataSnapshot {
        let state = self.values;
        DataSnapshot {
            area: self.scroll.view(),
            moving: self.scroll.moving(),
            table: state.table,
            bar: state.bar,
            gauge: state.gauge,
            reveal: self.reveal.offset(),
            empty_error: state.empty_error,
            dialog: state.dialog,
            menu: state.menu,
            sheet: state.sheet,
            menu_open: state.menu_open,
            sheet_open: state.sheet_open,
            menu_anchor: self.menu_anchor(),
        }
    }

    fn overlay(&self) -> Option<Overlay> {
        if self.values.dialog {
            Some(Overlay::Dialog)
        } else if self.values.menu_open {
            Some(Overlay::Menu)
        } else if self.values.sheet_open {
            Some(Overlay::Sheet)
        } else {
            None
        }
    }

    fn tap(&mut self, tag: u16, value: u16) {
        match tag {
            table::TAG if usize::from(value) < ROWS.len() => {
                self.values.table = Some(u8::try_from(value).unwrap_or(0));
            }
            chart::TAG if usize::from(value) < BARS.len() => {
                let column = u8::try_from(value).unwrap_or(0);
                self.values.bar = Some(column);
                self.values.gauge = BARS[usize::from(column)];
            }
            gauge::TAG => {
                self.values.gauge = if self.values.gauge >= 100 {
                    0
                } else {
                    (self.values.gauge + 25).min(100)
                };
            }
            popup_menu::ITEM => {
                self.values.menu = u8::try_from(value).unwrap_or(0);
                self.values.menu_open = false;
            }
            sheet::ROW => {
                self.values.sheet = u8::try_from(value).unwrap_or(0);
                self.values.sheet_open = false;
            }
            dialog::OK | dialog::CANCEL => self.close_overlays(),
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
            Action::Empty => self.values.empty_error = !self.values.empty_error,
            Action::DialogOpen => self.values.dialog = true,
            Action::MenuOpen => self.values.menu_open = true,
            Action::SheetOpen => self.values.sheet_open = true,
            Action::Dismiss => self.close_overlays(),
        }
    }

    fn close_overlays(&mut self) {
        self.values.dialog = false;
        self.values.menu_open = false;
        self.values.sheet_open = false;
    }
}

impl super::Service for DataPage {}

impl DataPage {
    fn handle(&mut self, intent: GestureIntent) {
        match intent {
            GestureIntent::Tap { tag, value } => {
                if tag == Action::MenuOpen.tag() {
                    self.anchor = self
                        .trigger
                        .map_or(0, |rect| i16::try_from(rect.bottom()).unwrap_or(0));
                }
                self.tap(tag, value);
            }
            GestureIntent::Slide { dx, .. } => self.reveal.drag(None, -dx),
            GestureIntent::SlideEnd { dx, .. } => {
                let offset = if dx <= -REVEAL_MAX / 2 { REVEAL_MAX } else { 0 };
                self.reveal.drag(None, offset);
            }
            _ => {}
        }
        self.scroll.apply(intent);
    }
}

impl GestureSource for DataPage {
    fn modal(&self, op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
            return None;
        };
        let (x, y) = (i32::from(x), i32::from(y));
        let (tag, value) = match self.overlay()? {
            Overlay::Dialog => dialog::tap(OVERLAY, x, y),
            Overlay::Menu => popup_menu::tap(popup_menu::card(OVERLAY, self.menu_anchor()), x, y)
                .unwrap_or((Action::Dismiss.tag(), 0)),
            Overlay::Sheet => sheet::tap(sheet::card(OVERLAY, SheetEdge::Bottom), x, y)
                .unwrap_or((Action::Dismiss.tag(), 0)),
        };
        Some(GestureIntent::Tap { tag, value })
    }

    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
            return None;
        };
        let (x, y) = (i32::from(x), i32::from(y));
        let hit = target.hit()?;
        let (tag, value) = match hit.tag {
            table::TAG => (table::TAG, u16::from(table::row_at(hit.rect, x, y)?)),
            chart::TAG => (
                chart::TAG,
                u16::from(chart::column_at(hit.rect, BARS.len(), x, y)?),
            ),
            gauge::TAG => (gauge::TAG, 0),
            _ => return gesture::action_tap::<Action>(target),
        };
        Some(GestureIntent::Tap { tag, value })
    }
}

impl super::LocalPage for DataPage {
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
            &[self as &dyn GestureSource],
            op,
            &target,
            Some(&self.scroll),
        ) {
            self.handle(intent);
        }
        None
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        self.trigger = layout.rect(Action::MenuOpen.tag());
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.data = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }

    fn descriptor() -> Descriptor {
        Descriptor::new(Self::view)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
        self.close_overlays();
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.data;
    let theme = *Theme::of(snapshot.theme);
    page::body(ui, |ui| {
        page::title(ui, Msg::DataTitle.bytes(lang));
        page::scroller(ui, w.area, |ui| {
            page::caption(ui, Msg::CapTable.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(TABLE_H)
                    .tag(table::TAG),
                move |canvas, rect, screen| {
                    let theme = *Theme::of(screen.theme);
                    if let Some(row) = w.table {
                        let top = rect.y
                            + i32::from(table::HEADER_H)
                            + i32::from(row) * i32::from(table::ROW_H);
                        canvas.set_color(Some(theme.selection));
                        canvas.fill_rect(Rect::new(rect.x, top, rect.w, i32::from(table::ROW_H)));
                    }
                    Table {
                        headers: CELLS,
                        rows: ROWS,
                    }
                    .draw(canvas, rect, &theme);
                },
            );
            page::caption(ui, Msg::CapChart.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(CHART_H)
                    .tag(chart::TAG),
                move |canvas, rect, screen| {
                    let theme = *Theme::of(screen.theme);
                    chart::draw(canvas, rect, &BARS, &theme);
                    if let Some(column) = w.bar {
                        let count = i32::try_from(BARS.len()).unwrap_or(1).max(1);
                        let slot_w = rect.w / count;
                        let left = rect.x + i32::from(column) * slot_w;
                        canvas.set_color(Some(theme.foreground));
                        canvas.draw_line(
                            left as isize,
                            (rect.bottom() - 1) as isize,
                            (left + slot_w) as isize,
                            (rect.bottom() - 1) as isize,
                        );
                    }
                },
            );
            page::caption(ui, Msg::CapGauge.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(GAUGE_H)
                    .tag(gauge::TAG),
                move |canvas, rect, screen| {
                    let theme = *Theme::of(screen.theme);
                    gauge::draw(canvas, rect, w.gauge, &theme);
                    let mut buf = [0u8; 6];
                    let text = format_u16(u16::from(w.gauge), &mut buf);
                    let width = canvas.measure(text) as i32;
                    canvas.set_color(Some(theme.foreground));
                    canvas.draw_text(
                        text,
                        (rect.x + (rect.w - width) / 2).max(0) as usize,
                        rect.y.max(0) as usize,
                    );
                },
            );
            page::caption(ui, Msg::CapSwipe.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(page::TOUCH)
                    .tag(Action::Swipe.tag())
                    .slide(),
                move |canvas, rect, screen| {
                    SwipeAction {
                        title: Msg::Row.bytes(lang),
                        detail: Msg::Detail.bytes(lang),
                        mark: '#',
                        selected: w.reveal > 0,
                    }
                    .draw(
                        canvas,
                        rect,
                        w.reveal,
                        Msg::Delete.bytes(lang),
                        Theme::of(screen.theme),
                    );
                },
            );
            page::caption(ui, Msg::CapEmpty.bytes(lang), &theme);
            ui.add(
                EmptyState::new(Msg::Empty.bytes(lang), Msg::TapRetry.bytes(lang))
                    .tone(if w.empty_error {
                        EmptyTone::Error
                    } else {
                        EmptyTone::Empty
                    })
                    .width(CONTENT_W)
                    .tag(Action::Empty.tag()),
            );

            page::section(ui, Msg::SectionOverlay.bytes(lang), &theme);
            page::caption(ui, Msg::CapDialog.bytes(lang), &theme);
            ui.add(
                Button::new(Msg::Dialog.bytes(lang))
                    .width(CONTENT_W)
                    .tag(Action::DialogOpen.tag()),
            );
            page::caption(ui, Msg::CapMenu.bytes(lang), &theme);
            ui.add(
                Button::new(Msg::MenuTitle.bytes(lang))
                    .kind(ButtonKind::Outlined)
                    .width(CONTENT_W)
                    .tag(Action::MenuOpen.tag()),
            );
            page::reading(ui, Msg::MenuTitle.bytes(lang), menu_item(w.menu, lang));
            page::caption(ui, Msg::CapSheet.bytes(lang), &theme);
            ui.add(
                Button::new(Msg::SortBy.bytes(lang))
                    .kind(ButtonKind::Outlined)
                    .width(CONTENT_W)
                    .tag(Action::SheetOpen.tag()),
            );
            page::reading(ui, Msg::SortBy.bytes(lang), sheet_row(w.sheet, lang));
        });
    });
    let menu_style = if w.menu_open {
        Style::new().at(OVERLAY).modal()
    } else {
        Style::new().at(OVERLAY)
    };
    ui.custom(menu_style, move |canvas, rect, screen| {
        if w.menu_open {
            PopupMenu {
                items: MENU_ITEMS.map(|item| item.bytes(lang)),
                selected: w.menu,
            }
            .draw(canvas, rect, w.menu_anchor, Theme::of(screen.theme));
        }
    });
    let sheet_style = if w.sheet_open {
        Style::new().at(OVERLAY).modal()
    } else {
        Style::new().at(OVERLAY)
    };
    ui.custom(sheet_style, move |canvas, rect, screen| {
        if w.sheet_open {
            Sheet {
                title: Msg::SortBy.bytes(lang),
                rows: SHEET_ROWS.map(|row| row.bytes(lang)),
                selected: w.sheet,
            }
            .draw(canvas, rect, SheetEdge::Bottom, Theme::of(screen.theme));
        }
    });
    let dialog_style = if w.dialog {
        Style::new().at(OVERLAY).modal()
    } else {
        Style::new().at(OVERLAY)
    };
    ui.custom(dialog_style, move |canvas, rect, screen| {
        if w.dialog {
            dialog::Dialog {
                title: Msg::Confirm.bytes(lang),
                body: Msg::DialogBody.bytes(lang),
                ok: Msg::Ok.bytes(lang),
                cancel: Msg::Cancel.bytes(lang),
            }
            .draw(canvas, rect, Theme::of(screen.theme));
        }
    });
}
