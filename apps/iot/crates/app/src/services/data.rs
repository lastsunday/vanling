//! The data-widget page: a table whose rows pick, a chart that drives the gauge, a sliding row,
//! and the overlay family.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::text::format_u16;
use iot_core::ui::{Layout, Rect, Style, Ui};

use crate::shared::gesture::{self, GestureLayers};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::page::{self, CONTENT_W, OVERLAY};
use crate::shared::snapshot::{DataSnapshot, FrameSnapshot, PageSnapshot};
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::{ButtonKind, Theme};
use crate::shared::ui::widgets::{
    Button, EmptyState, EmptyTone, PopupMenu, REVEAL_MAX, Sheet, SheetEdge, SwipeAction, Table,
    chart, dialog, gauge, popup_menu, sheet, table,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPage {
    scroll: Scroller,
    /// The trigger's bottom edge in panel pixels, taken when the menu opens.
    anchor: i16,
    /// The trigger's box, measured by the framework: the anchor is read off it in `apply`.
    trigger: Option<Rect>,
    values: DataSnapshot,
}

impl Default for DataPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            anchor: 0,
            trigger: None,
            values: DataSnapshot {
                gauge: BARS[0],
                ..DataSnapshot::default()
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
        let mut view = self.values;
        view.area = self.scroll.view();
        view.moving = self.scroll.moving();
        view.menu_anchor = self.menu_anchor();
        view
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
            Action::Swipe => {
                self.values.reveal = if self.values.reveal == 0 {
                    REVEAL_MAX
                } else {
                    0
                };
            }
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

impl super::Service for DataPage {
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
                if tag == Action::MenuOpen.tag() {
                    self.anchor = self
                        .trigger
                        .map_or(0, |rect| i16::try_from(rect.bottom()).unwrap_or(0));
                }
                self.tap(tag, value);
            }
            GestureIntent::Slide { dx, .. } => self.values.reveal = (-dx).clamp(0, REVEAL_MAX),
            GestureIntent::SlideEnd { dx, .. } => {
                self.values.reveal = if dx <= -REVEAL_MAX / 2 { REVEAL_MAX } else { 0 };
            }
            _ => {}
        }
        self.scroll.apply(*intent);
        (None, Effects::default())
    }
}

impl GestureLayers for DataPage {
    fn overlay(&self) -> bool {
        self.overlay().is_some()
    }

    fn modal_bind(&self, op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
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

    fn fresh_bind(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
            return None;
        };
        if self.scroll.dragging() {
            return None;
        }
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
    ui.custom(Style::new().at(OVERLAY), move |canvas, rect, screen| {
        if w.menu_open {
            PopupMenu {
                items: MENU_ITEMS.map(|item| item.bytes(lang)),
                selected: w.menu,
            }
            .draw(canvas, rect, w.menu_anchor, Theme::of(screen.theme));
        }
    });
    ui.custom(Style::new().at(OVERLAY), move |canvas, rect, screen| {
        if w.sheet_open {
            Sheet {
                title: Msg::SortBy.bytes(lang),
                rows: SHEET_ROWS.map(|row| row.bytes(lang)),
                selected: w.sheet,
            }
            .draw(canvas, rect, SheetEdge::Bottom, Theme::of(screen.theme));
        }
    });
    ui.custom(Style::new().at(OVERLAY), move |canvas, rect, screen| {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{LocalPage, Service};
    use crate::shared::i18n::Lang;
    use crate::shared::route::PageId;
    use crate::shared::surface::{finish, headless};
    use crate::shared::ui::scroll::LINE_PX as SCROLL_LINE;
    use alloc::vec::Vec;
    use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
    use iot_core::ui::{Layout, PX};

    fn layout(page: &DataPage) -> Layout {
        crate::services::layout_of(page, PageId::Data)
    }

    fn tap(page: &mut DataPage, tag: u16) {
        tap_value(page, tag, 0);
    }

    fn tap_value(page: &mut DataPage, tag: u16, value: u16) {
        let mut state = DeviceState::default();
        let intent = BusinessIntent::Gesture {
            wire: PageId::Data.code(),
            intent: GestureIntent::Tap { tag, value },
        };
        page.remeasure(&layout(page));
        page.apply(&intent, &mut state);
    }

    #[test]
    fn the_whole_page_fits_one_declaration() {
        for lang in Lang::ALL {
            let mut ui = headless();
            DataPage::view(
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
    fn every_declared_control_is_drawn_once() {
        let page = DataPage::default();
        let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
        let expected: Vec<u16> = [
            table::TAG,
            chart::TAG,
            gauge::TAG,
            Action::Swipe.tag(),
            Action::Empty.tag(),
            Action::DialogOpen.tag(),
            Action::MenuOpen.tag(),
            Action::SheetOpen.tag(),
        ]
        .to_vec();
        assert_eq!(drawn, expected);
    }

    #[test]
    fn every_canvas_mark_carries_its_own_tag() {
        let mut page = DataPage::default();
        for tag in [table::TAG, chart::TAG, gauge::TAG] {
            scroll_to(&mut page, tag);
            let layout = layout(&page);
            let rect = layout.rect(tag).expect("a mark");
            let visible = rect.intersect(page.scroll.area().rect);
            assert_eq!(
                layout.at(visible.x + 2, visible.y + 2),
                Some(tag),
                "the arena claims the scroll unless the mark is tagged"
            );
        }
    }

    /// Brings a mark to the middle of the box, the way a drag would.
    fn scroll_to(page: &mut DataPage, tag: u16) {
        let rect = layout(page).rect(tag).expect("a mark");
        let area = page.scroll.area();
        let rows = rect.y + rect.h / 2 - (area.rect.y + area.rect.h / 2);
        let lines = i8::try_from((rows / i32::from(SCROLL_LINE)).clamp(-127, 127)).unwrap_or(0);
        page.scroll.apply(GestureIntent::Scroll {
            area: 0,
            lines,
            speed: 0,
        });
    }

    fn tap_at(page: &mut DataPage, x: i32, y: i32) {
        let (x, y) = (u16::try_from(x).unwrap_or(0), u16::try_from(y).unwrap_or(0));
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

    /// The panel sends `Press` on touch-down and `Tap` on the lift; a mark only answers the
    /// second if its press was remembered rather than claimed by the scroll.
    #[test]
    fn a_press_then_a_tap_reaches_the_table_the_chart_and_the_dial() {
        let mut page = DataPage::default();
        let table = layout(&page).rect(table::TAG).expect("a table");
        let x = table.x + 4;
        let row = table.y + i32::from(table::HEADER_H) + i32::from(table::ROW_H) + 4;
        tap_at(&mut page, x, row);
        assert_eq!(page.values.table, Some(1));

        for tag in [chart::TAG, gauge::TAG] {
            let area = page.scroll.area();
            let mark = layout(&page).rect(tag).expect("a mark");
            let content = mark.y + mark.h / 2 + i32::from(area.offset);
            let target = content - (area.rect.y + area.rect.h / 2);
            page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
            let mark = layout(&page).rect(tag).expect("a mark");
            tap_at(&mut page, mark.x + mark.w / 2, mark.y + mark.h / 2);
        }
        assert_eq!(page.values.bar, Some(3), "the chart picked its middle bar");
        assert_eq!(
            page.values.gauge,
            (BARS[3] + 25).min(100),
            "the dial took the lift"
        );
    }

    #[test]
    fn the_menu_hangs_under_its_trigger_and_picks_an_item() {
        let mut page = DataPage::default();
        tap(&mut page, Action::MenuOpen.tag());
        assert!(page.values.menu_open);
        let trigger = layout(&page)
            .rect(Action::MenuOpen.tag())
            .expect("a trigger");
        page.scroll
            .park(i16::try_from(trigger.bottom() - 60).unwrap_or(0));
        let anchor = page.snapshot().menu_anchor;
        let card = popup_menu::card(OVERLAY, anchor);
        assert!(
            card.y <= i32::from(anchor),
            "the menu hangs at or above its trigger when the panel runs out"
        );
        assert!(card.bottom() <= CONTENT_BOTTOM as i32);
        let (x, y) = (card.x + 8, card.y + card.h / 2);
        assert_eq!(popup_menu::item_at(card, x, y), Some(1));
        tap_at(&mut page, x, y);
        assert_eq!(page.values.menu, 1);
        assert!(!page.values.menu_open, "a pick closes the menu");
    }

    #[test]
    fn a_tap_outside_the_menu_closes_it_without_picking() {
        let mut page = DataPage::default();
        tap(&mut page, Action::MenuOpen.tag());
        let before = page.values.menu;
        tap_at(&mut page, 4, 4);
        assert!(!page.values.menu_open);
        assert_eq!(page.values.menu, before);
    }

    #[test]
    fn the_sheet_rises_from_the_bottom_and_picks_a_row() {
        let mut page = DataPage::default();
        tap(&mut page, Action::SheetOpen.tag());
        assert!(page.values.sheet_open);
        let card = sheet::card(OVERLAY, SheetEdge::Bottom);
        assert_eq!(card.bottom(), CONTENT_BOTTOM as i32);
        let y = card.bottom() - sheet::ROW_H / 2 - 2;
        let (x, y) = (card.x + 10, y);
        assert_eq!(sheet::row_at(card, x, y), Some(1));
        tap_at(&mut page, x, y);
        assert_eq!(page.values.sheet, 1);
        assert!(!page.values.sheet_open, "a pick closes the sheet");
    }

    #[test]
    fn every_overlay_covers_the_whole_panel() {
        let mut ui = headless();
        declare(&FrameSnapshot::default(), &mut ui);
        finish(&mut ui);
        let rects: Vec<Rect> = ui.rects().collect();
        assert_eq!(
            &rects[rects.len() - 3..],
            &[OVERLAY; 3],
            "menu, sheet and dialog each cover the panel"
        );
    }

    #[test]
    fn a_row_a_bar_and_the_dial_each_pick_their_own() {
        let mut page = DataPage::default();
        let table = layout(&page).rect(table::TAG).expect("a table");
        let chart = layout(&page).rect(chart::TAG).expect("a chart");
        let row = table.y + i32::from(table::HEADER_H) + i32::from(table::ROW_H) * 2 + 4;
        assert_eq!(table::row_at(table, table.x + 4, row), Some(2));
        tap_value(&mut page, table::TAG, 2);
        assert_eq!(page.values.table, Some(2));

        assert_eq!(
            chart::column_at(chart, BARS.len(), chart.x + 4, chart.y + 4),
            Some(0)
        );
        tap_value(&mut page, chart::TAG, 0);
        assert_eq!(page.values.bar, Some(0));
        assert_eq!(page.values.gauge, BARS[0]);

        let before = page.values.gauge;
        tap(&mut page, gauge::TAG);
        assert_eq!(page.values.gauge, (before + 25).min(100));
    }

    #[test]
    fn the_dial_cycles_back_to_zero_after_a_full_sweep() {
        let mut page = DataPage::default();
        page.values.gauge = 100;
        tap(&mut page, gauge::TAG);
        assert_eq!(page.values.gauge, 0);
    }

    fn apply(page: &mut DataPage, intent: GestureIntent) {
        let mut state = DeviceState::default();
        page.remeasure(&layout(page));
        page.apply(
            &BusinessIntent::Gesture {
                wire: PageId::Data.code(),
                intent,
            },
            &mut state,
        );
    }

    #[test]
    fn a_horizontal_slide_unveils_the_row_and_lets_it_snap_back() {
        let mut page = DataPage::default();
        apply(
            &mut page,
            GestureIntent::Slide {
                id: 0,
                tag: Action::Swipe.tag(),
                dx: -50,
            },
        );
        assert_eq!(page.values.reveal, 50);
        apply(
            &mut page,
            GestureIntent::SlideEnd {
                id: 0,
                tag: Action::Swipe.tag(),
                dx: -50,
            },
        );
        assert_eq!(page.values.reveal, REVEAL_MAX);
        apply(
            &mut page,
            GestureIntent::SlideEnd {
                id: 0,
                tag: Action::Swipe.tag(),
                dx: -10,
            },
        );
        assert_eq!(page.values.reveal, 0, "a short release snaps back");
    }

    #[test]
    fn the_finger_and_the_declared_controls_agree() {
        let mut page = DataPage::default();
        tap_value(&mut page, popup_menu::ITEM, 1);
        assert_eq!(page.values.menu, 1);
        tap_value(&mut page, sheet::ROW, 0);
        assert_eq!(page.values.sheet, 0);
        tap(&mut page, Action::Empty.tag());
        assert!(page.values.empty_error);
        tap(&mut page, Action::DialogOpen.tag());
        assert!(page.values.dialog);
        tap(&mut page, dialog::CANCEL);
        assert!(!page.values.dialog);
    }

    #[test]
    fn the_dialog_answers_are_touch_sized_and_inside_the_card() {
        let rect = Rect::new(0, 0, PANEL_COLUMNS as i32 - 10, CONTENT_BOTTOM as i32 - 8);
        let card = dialog::card(rect);
        assert!(card.w <= rect.w && card.h <= rect.h);
        let y = card.bottom() - 4;
        assert_eq!(dialog::action_at(rect, card.x + 4, y), Some(false));
        assert_eq!(dialog::action_at(rect, card.right() - 4, y), Some(true));
        assert_eq!(dialog::action_at(rect, card.x + card.w / 2, card.y), None);
    }

    #[test]
    fn the_dialog_centres_its_card() {
        let card = dialog::card(OVERLAY);
        assert_eq!(card.x + card.w / 2, PANEL_COLUMNS as i32 / 2);
        assert_eq!(card.y + card.h / 2, CONTENT_BOTTOM as i32 / 2);
    }

    #[test]
    fn four_rows_fit_the_panel_without_a_tall_table() {
        assert_eq!(TABLE_H, 128, "a 16 px header over four 28 px rows");
        assert_eq!(table::ROW_H, page::LINE * 2 + 4);
    }

    /// The lift after a drag arrives as a tap; the page must let the arena answer it.
    #[test]
    fn a_dragged_lift_picks_no_mark_and_the_next_drag_still_scrolls() {
        let mut page = DataPage::default();
        page.scroll.park(60);
        let chart = layout(&page).rect(chart::TAG).expect("a chart");
        let x = chart.x + chart.w / 2;
        let area = page.scroll.area();
        let from = chart.y + chart.h / 2;
        let (x, from) = (u16::try_from(x).unwrap(), u16::try_from(from).unwrap());
        let to = from - 30;
        let before = area.offset;
        send(&mut page, GestureEvent::Press { id: 0, x, y: from });
        send(
            &mut page,
            GestureEvent::Drag {
                id: 0,
                x,
                y: to,
                at_ms: 20,
            },
        );
        let moved = page.scroll.area().offset;
        assert!(moved > before, "the first drag scrolls");

        send(
            &mut page,
            GestureEvent::Tap {
                id: 0,
                x,
                y: to,
                held_ms: 40,
                at_ms: 40,
            },
        );
        assert!(page.values.bar.is_none(), "a lift is not a pick");
        assert!(!page.scroll.dragging(), "the arena let the finger go");

        send(&mut page, GestureEvent::Press { id: 1, x, y: to });
        send(
            &mut page,
            GestureEvent::Drag {
                id: 1,
                x,
                y: to - 30,
                at_ms: 20,
            },
        );
        assert!(
            page.scroll.area().offset > moved,
            "the next drag still scrolls"
        );
    }

    fn send(page: &mut DataPage, event: GestureEvent) {
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(event),
        };
        let mut state = DeviceState::default();
        let layout = layout(page);
        if let Some(bound) = page.bind(&op, &state, &layout) {
            let BusinessIntent::Gesture { intent, .. } = bound else {
                panic!("not a gesture intent")
            };
            page.remeasure(&layout);
            page.apply(
                &BusinessIntent::Gesture {
                    wire: PageId::Data.code(),
                    intent,
                },
                &mut state,
            );
        }
    }

    #[test]
    fn a_scroll_frame_moves_only_the_page() {
        let mut page = DataPage::default();
        let before = FrameSnapshot {
            page: PageId::Data,
            pages: PageSnapshot {
                data: page.snapshot(),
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
            page: PageId::Data,
            pages: PageSnapshot {
                data: page.snapshot(),
                ..PageSnapshot::default()
            },
            ..FrameSnapshot::default()
        };
        assert!(after.pages.data.area.offset > 0);
        let shift = crate::shared::scroll::shift(&before, &after).expect("a pure scroll");
        assert_eq!(shift.shifts()[0], after.pages.data.area.offset);
    }
}
