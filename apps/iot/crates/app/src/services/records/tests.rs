use super::*;
use crate::services::LocalPage;
use crate::shared::intent::InputIntent;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use alloc::vec::Vec;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Layout;

fn layout(page: &RecordsPage) -> Layout {
    crate::services::testkit::layout(page, PageId::Records)
}

fn tap(page: &mut RecordsPage, tag: u16, value: u16) {
    crate::services::testkit::tap_value(page, PageId::Records, tag, value);
}

fn send(page: &mut RecordsPage, event: GestureEvent) {
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    };
    let layout = layout(page);
    page.on_input(&op, &DeviceState::default(), &layout);
    page.remeasure(&layout);
}

#[test]
fn the_whole_page_fits_one_declaration() {
    crate::services::testkit::assert_single_declaration::<RecordsPage>(PageId::Records);
}

#[test]
fn every_mark_is_drawn_once() {
    let page = RecordsPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    assert_eq!(
        drawn,
        [
            tree_view::TAG,
            timeline::TAG,
            heatmap::TAG,
            reorderable_list::TAG,
            reorderable_list::HANDLE_TAG,
        ]
    );
}

#[test]
fn a_tap_picks_the_tree_row_the_entry_and_the_cell() {
    let mut page = RecordsPage::default();
    tap(&mut page, tree_view::TAG, 3);
    assert_eq!(page.view.tree, Some(3));
    tap(&mut page, timeline::TAG, 2);
    assert_eq!(page.view.entry, Some(2));
    tap(&mut page, heatmap::TAG, 41);
    assert_eq!(page.view.cell, Some(41));
}

#[test]
fn a_branch_tap_folds_and_unfolds_its_leaves() {
    let mut page = RecordsPage::default();
    let rows = |page: &RecordsPage| {
        layout(page).rect(tree_view::TAG).expect("a tree").h / i32::from(tree_view::ROW_H)
    };
    assert_eq!(rows(&page), 6);
    tap(&mut page, tree_view::TAG, 0);
    assert_eq!(page.view.tree, Some(0));
    assert_eq!(page.view.open & 1, 0);
    assert_eq!(rows(&page), 4, "the two leaves under row 0 are gone");
    tap(&mut page, tree_view::TAG, 0);
    assert_eq!(page.view.open & 1, 1);
    assert_eq!(rows(&page), 6);
}

#[test]
fn a_visible_row_maps_back_to_its_original_index() {
    let mut page = RecordsPage::default();
    tap(&mut page, tree_view::TAG, 0);
    assert_eq!(
        original_of(page.view.open, 1),
        Some(3),
        "visible row 1 is the second branch"
    );
    tap(&mut page, tree_view::TAG, 2);
    assert_eq!(
        page.view.tree,
        Some(4),
        "visible row 2 is the first leaf under it"
    );
}

#[test]
fn a_drag_on_the_label_side_scrolls_with_the_list_on_screen() {
    let mut page = RecordsPage::default();
    let area = page.scroll.area();
    let list = layout(&page).rect(reorderable_list::TAG).expect("a list");
    page.scroll
        .park(i16::try_from((list.y - area.rect.y - 10).max(0)).unwrap_or(0));
    let before = page.scroll.area().offset;
    let list = layout(&page).rect(reorderable_list::TAG).expect("a list");
    let x = u16::try_from(list.x + 8).unwrap();
    let y = u16::try_from(list.y + 20).unwrap();
    assert!(
        page.scroll.area().rect.contains(i32::from(x), i32::from(y)),
        "the label side has to be on screen"
    );
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 30,
            at_ms: 20,
        },
    );
    assert!(page.scroll.area().offset > before, "the label side scrolls");
    assert_eq!(page.reorder.lifted(), None);
}

#[test]
fn a_handle_drag_moves_a_row_both_ways() {
    let mut page = RecordsPage::default();
    let area = page.scroll.area();
    let list = layout(&page).rect(reorderable_list::TAG).expect("a list");
    let target = list.y + list.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let list = layout(&page).rect(reorderable_list::TAG).expect("a list");
    let handle_x = u16::try_from(list.right() - 4).unwrap();
    let row_y =
        |row: i32| u16::try_from(list.y + row * i32::from(reorderable_list::ROW_H) + 4).unwrap();
    send(
        &mut page,
        GestureEvent::Press {
            id: 0,
            x: handle_x,
            y: row_y(0),
        },
    );
    assert_eq!(page.reorder.lifted(), Some(0));
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x: handle_x,
            y: row_y(3),
            at_ms: 20,
        },
    );
    assert_eq!(page.reorder.target(), Some(3));
    send(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x: handle_x,
            y: row_y(3),
            held_ms: 40,
            at_ms: 40,
        },
    );
    assert_eq!(page.reorder.order(), [1, 2, 3, 0, 4], "row 0 moved down");
    assert_eq!(page.reorder.lifted(), None);

    send(
        &mut page,
        GestureEvent::Press {
            id: 1,
            x: handle_x,
            y: row_y(4),
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
            id: 1,
            x: handle_x,
            y: row_y(1),
            at_ms: 20,
        },
    );
    send(
        &mut page,
        GestureEvent::Tap {
            id: 1,
            x: handle_x,
            y: row_y(1),
            held_ms: 40,
            at_ms: 40,
        },
    );
    assert_eq!(page.reorder.order(), [1, 4, 2, 3, 0], "row 4 moved up");
}

#[test]
fn a_drag_off_the_handle_still_scrolls() {
    let mut page = RecordsPage::default();
    let area = page.scroll.area();
    let x =
        u16::try_from(layout(&page).rect(reorderable_list::TAG).expect("a list").x + 8).unwrap();
    let from = u16::try_from(area.rect.y + area.rect.h - 6).unwrap();
    send(&mut page, GestureEvent::Press { id: 0, x, y: from });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: from - 30,
            at_ms: 20,
        },
    );
    assert!(page.scroll.area().offset > 0, "the label side scrolls");
    assert_eq!(page.reorder.lifted(), None);
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = RecordsPage::default();
    page.scroll.scroll(0, 1, 0);
    let before = FrameSnapshot {
        page: PageId::Records,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            records: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    page.scroll.scroll(0, 3, 0);
    let after = FrameSnapshot {
        page: PageId::Records,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            records: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    let moved = after.pages.scroll.first().offset - before.pages.scroll.first().offset;
    assert!(moved > 0);
    let shift = crate::shared::snapshot::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], moved);
}
