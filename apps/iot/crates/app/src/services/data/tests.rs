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
