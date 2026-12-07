use super::*;
use crate::services::LocalPage;
use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::page::OVERLAY;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::surface::{finish, headless};
use crate::shared::ui::interaction::scroll::LINE_PX as SCROLL_LINE;
use crate::shared::ui::widgets::REVEAL_MAX;
use crate::shared::ui::widgets::SheetEdge;
use crate::shared::ui::widgets::context_menu;
use alloc::vec::Vec;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::light::rgb565;
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Layout, PX, Rect};

fn layout(page: &DataPage) -> Layout {
    crate::services::testkit::layout(page, PageId::Data)
}

fn tap(page: &mut DataPage, tag: u16) {
    crate::services::testkit::tap(page, PageId::Data, tag);
}

fn tap_value(page: &mut DataPage, tag: u16, value: u16) {
    crate::services::testkit::tap_value(page, PageId::Data, tag, value);
}

#[test]
fn the_whole_page_fits_one_declaration() {
    crate::services::testkit::assert_single_declaration::<DataPage>(PageId::Data);
}

#[test]
fn every_declared_control_is_drawn_once() {
    let page = DataPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let expected: Vec<u16> = [
        table::TAG,
        Action::DataTable.tag(),
        Action::Tree.tag(),
        Action::Casc0A.tag(),
        Action::Casc0B.tag(),
        Action::Casc1A.tag(),
        Action::Casc1B.tag(),
        Action::ContextOpen.tag(),
        Action::Swipe.tag(),
        Action::Empty.tag(),
        Action::Retry.tag(),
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
    for tag in [table::TAG, Action::DataTable.tag()] {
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
    page.scroll.scroll(0, lines, 0);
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

/// The panel sends `Press` on touch-down and `Tap` on the lift; a table row only answers the
/// second if its press was remembered rather than claimed by the scroll.
#[test]
fn a_press_then_a_tap_reaches_each_table() {
    let mut page = DataPage::default();
    let table = layout(&page).rect(table::TAG).expect("a table");
    let x = table.x + 4;
    let row = table.y + i32::from(table::HEADER_H) + i32::from(table::ROW_H) + 4;
    tap_at(&mut page, x, row);
    assert_eq!(page.view.table, Some(1));

    for tag in [Action::DataTable.tag(), Action::Tree.tag()] {
        let area = page.scroll.area();
        let mark = layout(&page).rect(tag).expect("a mark");
        let content = mark.y + mark.h / 2 + i32::from(area.offset);
        let target = content - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let mark = layout(&page).rect(tag).expect("a mark");
        tap_at(&mut page, mark.x + mark.w / 2, mark.bottom() - 4);
        assert_eq!(
            page.view.table,
            Some(1),
            "another table does not steal the pick"
        );
    }
    assert_eq!(page.view.data, Some(3), "the data table took the last row");
    assert_eq!(page.view.tree, Some(2), "the tree table took the last row");
}

#[test]
fn the_menu_hangs_under_its_trigger_and_picks_an_item() {
    let mut page = DataPage::default();
    tap(&mut page, Action::MenuOpen.tag());
    assert!(page.menu.open());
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
    assert_eq!(page.view.menu, 1);
    assert!(!page.menu.open(), "a pick closes the menu");
}

#[test]
fn a_tap_outside_the_menu_closes_it_without_picking() {
    let mut page = DataPage::default();
    tap(&mut page, Action::MenuOpen.tag());
    let before = page.view.menu;
    tap_at(&mut page, 4, 4);
    assert!(!page.menu.open());
    assert_eq!(page.view.menu, before);
}

#[test]
fn the_context_menu_stands_at_its_trigger_and_picks_a_row() {
    let mut page = DataPage::default();
    tap(&mut page, Action::ContextOpen.tag());
    assert!(page.context.open());
    let trigger = layout(&page)
        .rect(Action::ContextOpen.tag())
        .expect("a trigger");
    page.scroll
        .park(i16::try_from(trigger.bottom() - 60).unwrap_or(0));
    let card = context_menu::card(OVERLAY, 60, page.context.anchor(), MENU_ITEMS.len());
    let (x, y) = (card.x + 8, card.y + card.h / 2);
    assert_eq!(context_menu::item_at(card, MENU_ITEMS.len(), x, y), Some(1));
    tap_at(&mut page, x, y);
    assert_eq!(page.context_item, 1);
    assert!(!page.context.open(), "a pick closes the menu");
}

#[test]
fn a_tap_outside_the_context_menu_closes_it_without_picking() {
    let mut page = DataPage::default();
    tap(&mut page, Action::ContextOpen.tag());
    tap_at(&mut page, 4, 4);
    assert!(!page.context.open());
    assert_eq!(page.context_item, 0);
}

#[test]
fn the_sheet_rises_from_the_bottom_and_picks_a_row() {
    let mut page = DataPage::default();
    tap(&mut page, Action::SheetOpen.tag());
    assert!(page.sheet.open());
    let card = sheet::card(OVERLAY, SheetEdge::Bottom);
    assert_eq!(card.bottom(), CONTENT_BOTTOM as i32);
    let y = card.bottom() - sheet::ROW_H / 2 - 2;
    let (x, y) = (card.x + 10, y);
    assert_eq!(sheet::row_at(card, x, y), Some(1));
    tap_at(&mut page, x, y);
    assert_eq!(page.view.sheet, 1);
    assert!(!page.sheet.open(), "a pick closes the sheet");
}

#[test]
fn every_overlay_covers_the_whole_panel() {
    let mut ui = headless();
    DataPage::view(&FrameSnapshot::default(), &mut ui);
    finish(&mut ui);
    let rects: Vec<Rect> = ui.rects().collect();
    assert_eq!(
        &rects[rects.len() - 4..],
        &[OVERLAY; 4],
        "menu, sheet, dialog and context menu each cover the panel"
    );
}

#[test]
fn each_table_and_the_cascader_pick_their_own() {
    let mut page = DataPage::default();
    let table = layout(&page).rect(table::TAG).expect("a table");
    let row = table.y + i32::from(table::HEADER_H) + i32::from(table::ROW_H) * 2 + 4;
    assert_eq!(table::row_at(table, table.x + 4, row), Some(2));
    tap_value(&mut page, table::TAG, 2);
    assert_eq!(page.view.table, Some(2));

    let data = layout(&page)
        .rect(Action::DataTable.tag())
        .expect("a data table");
    let row = data.y + i32::from(table::HEADER_H) + i32::from(table::ROW_H) * 2 + 4;
    let picked = crate::shared::ui::widgets::tables::row_at(data, ROWS.len(), data.x + 4, row)
        .expect("a data row");
    tap_value(&mut page, Action::DataTable.tag(), u16::from(picked));
    assert_eq!(page.view.data, Some(2));

    let tree = layout(&page).rect(Action::Tree.tag()).expect("a tree");
    let row = tree.y + i32::from(table::ROW_H) + 2;
    let picked = crate::shared::ui::widgets::tables::tree_row_at(tree, TREE.len(), tree.x + 4, row)
        .expect("a tree row");
    tap_value(&mut page, Action::Tree.tag(), u16::from(picked));
    assert_eq!(page.view.tree, Some(1));

    tap(&mut page, Action::Casc0B.tag());
    tap(&mut page, Action::Casc1A.tag());
    assert_eq!(page.view.picks, [1, 0]);
}

fn apply(page: &mut DataPage, intent: GestureIntent) {
    page.remeasure(&layout(page));
    page.handle_event(intent, &DeviceState::default());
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
            x: 100,
            rect: Rect::default(),
        },
    );
    assert_eq!(page.reveal.offset(), 50);
    apply(
        &mut page,
        GestureIntent::SlideEnd {
            id: 0,
            tag: Action::Swipe.tag(),
            dx: -50,
            x: 100,
            rect: Rect::default(),
        },
    );
    assert_eq!(page.reveal.offset(), REVEAL_MAX);
    apply(
        &mut page,
        GestureIntent::SlideEnd {
            id: 0,
            tag: Action::Swipe.tag(),
            dx: -10,
            x: 100,
            rect: Rect::default(),
        },
    );
    assert_eq!(page.reveal.offset(), 0, "a short release snaps back");
}

#[test]
fn an_unveiled_row_keeps_the_page_ground_behind_it() {
    let mut page = DataPage::default();
    page.reveal.drag(Some(Action::Swipe.tag()), REVEAL_MAX);
    let rect = layout(&page)
        .rect(Action::Swipe.tag())
        .expect("a swipe row");
    let snapshot = FrameSnapshot {
        page: PageId::Data,
        pages: PageSnapshot {
            data: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    let frame = crate::services::tests::render_snapshot(&snapshot, false);
    let ground = crate::services::descriptor(PageId::Data)
        .ground()
        .unwrap_or_else(|| {
            crate::shared::ui::foundation::theme::Theme::of(snapshot.theme)
                .ground
                .rgb888()
        });
    let packed = rgb565(ground).to_be_bytes();
    let x = (rect.x + 2 * PX) / PX;
    let y = (rect.y + rect.h / 2) / PX;
    let at = (y as usize * PANEL_COLUMNS + x as usize) * 2;
    assert_eq!(
        &frame[at..at + 2],
        &packed,
        "the revealed strip shows the ground, not a selection wash"
    );
}

#[test]
fn the_finger_and_the_declared_controls_agree() {
    let mut page = DataPage::default();
    tap_value(&mut page, popup_menu::ITEM, 1);
    assert_eq!(page.view.menu, 1);
    tap_value(&mut page, sheet::ROW, 0);
    assert_eq!(page.view.sheet, 0);
    tap(&mut page, Action::Empty.tag());
    assert_eq!(page.view.empty, EmptyTone::Error);
    tap(&mut page, Action::Retry.tag());
    assert_eq!(page.view.empty, EmptyTone::Empty);
    tap(&mut page, Action::DialogOpen.tag());
    assert!(page.dialog.open());
    tap(&mut page, dialog::CANCEL);
    assert!(!page.dialog.open());
}

#[test]
fn the_empty_state_cycles_its_tones_and_the_action_resets_it() {
    let mut page = DataPage::default();
    assert_eq!(page.view.empty, EmptyTone::Empty);
    for tone in [
        EmptyTone::Error,
        EmptyTone::Success,
        EmptyTone::Warning,
        EmptyTone::Empty,
    ] {
        tap(&mut page, Action::Empty.tag());
        assert_eq!(page.view.empty, tone);
    }
    tap(&mut page, Action::Empty.tag());
    tap(&mut page, Action::Retry.tag());
    assert_eq!(page.view.empty, EmptyTone::Empty);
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
    assert_eq!(table::HEIGHT, 128, "a 16 px header over four 28 px rows");
    assert_eq!(table::ROW_H, page::LINE * 2 + 4);
}

/// The lift after a drag arrives as a tap; the page must let the arena answer it.
#[test]
fn a_dragged_lift_picks_no_mark_and_the_next_drag_still_scrolls() {
    let mut page = DataPage::default();
    page.scroll.park(60);
    let mark = layout(&page).rect(Action::DataTable.tag()).expect("a mark");
    let x = mark.x + mark.w / 2;
    let area = page.scroll.area();
    let from = mark.y + mark.h / 2;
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
    assert!(page.view.data.is_none(), "a lift is not a pick");
    assert!(!page.scroll.owns(0), "the arena let the finger go");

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
    let layout = layout(page);
    page.on_input(&op, &DeviceState::default(), &layout);
    page.remeasure(&layout);
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = DataPage::default();
    page.scroll.scroll(0, 1, 0);
    let before = FrameSnapshot {
        page: PageId::Data,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            data: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    page.scroll.scroll(0, 3, 0);
    let after = FrameSnapshot {
        page: PageId::Data,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            data: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    let moved = after.pages.scroll.first().offset - before.pages.scroll.first().offset;
    assert!(moved > 0);
    let shift = crate::shared::snapshot::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], moved);
}
