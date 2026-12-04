use super::*;
use crate::services::LocalPage;
use crate::shared::intent::recognize;
use crate::shared::ui::widgets::list::{More, Refresh};
use iot_core::drivers::input::{GestureEvent, InputEvent, SwipeDirection};
use iot_core::ui::Layout;

fn send(page: &mut ListPage, event: GestureEvent) {
    let intent = recognize(InputEvent::Gesture(event), 0);
    page.on_input(&intent, &DeviceState::default(), &Layout::default());
}

fn press(page: &mut ListPage, x: u16, y: u16) {
    send(page, GestureEvent::Press { id: 0, x, y });
}

fn drag(page: &mut ListPage, x: u16, y: u16) {
    send(
        page,
        GestureEvent::Drag {
            id: 0,
            x,
            y,
            at_ms: 40,
        },
    );
}

/// A lift the classifier did not name a swipe: the finger stops where it is.
fn lift(page: &mut ListPage, x: u16, y: u16) {
    send(
        page,
        GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 600,
        },
    );
}

fn swipe(page: &mut ListPage, direction: SwipeDirection, x: u16, y: u16) {
    send(
        page,
        GestureEvent::Swipe {
            id: 0,
            direction,
            x,
            y,
            end_x: x,
            end_y: y,
            held_ms: 80,
            distance_px: 90,
            at_ms: 100,
        },
    );
}

fn tap(page: &mut ListPage, x: u16, y: u16) {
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

#[test]
fn the_feed_starts_with_one_page() {
    let page = ListPage::default();
    assert_eq!(page.demo.loaded, PAGE);
    assert_eq!(page.list.rows(), PAGE);
    assert_eq!(page.demo.len(), PAGE);
}

#[test]
fn a_pull_down_asks_to_refresh_and_the_work_resets_the_page() {
    let mut page = ListPage::default();
    let rect = page.list.area().rect;
    let x = u16::try_from(rect.x + rect.w / 2).expect("inside the panel");
    press(
        &mut page,
        x,
        u16::try_from(rect.y + 4).expect("inside the panel"),
    );
    drag(
        &mut page,
        x,
        u16::try_from(rect.y + 120).expect("inside the panel"),
    );
    lift(
        &mut page,
        x,
        u16::try_from(rect.y + 120).expect("inside the panel"),
    );
    assert_eq!(page.list.refresh(), Refresh::Running);
    page.tick(list::WORK_MS);
    assert_eq!(page.list.refresh(), Refresh::Idle);
    assert_eq!(page.demo.loaded, PAGE);
    assert_eq!(page.list.rows(), PAGE);
}

#[test]
fn reaching_the_end_loads_the_next_page_and_then_ends() {
    let mut page = ListPage::default();
    page.list.scroll(60, 0);
    swipe(&mut page, SwipeDirection::Up, 40, 40);
    assert_eq!(page.list.more(), More::Running);
    page.tick(list::WORK_MS);
    assert_eq!(page.demo.loaded, 2 * PAGE);
    while page.demo.loaded < TOTAL {
        page.list.scroll(60, 0);
        swipe(&mut page, SwipeDirection::Up, 40, 40);
        page.tick(list::WORK_MS);
    }
    assert_eq!(page.demo.loaded, TOTAL);
    assert_eq!(page.list.more(), More::End);
}

#[test]
fn a_left_slide_uncovers_the_band_and_a_tap_there_deletes() {
    let mut page = ListPage::default();
    let rect = page.list.area().rect;
    let y = u16::try_from(rect.y + 20).expect("inside the panel");
    press(
        &mut page,
        u16::try_from(rect.right() - 10).expect("inside the panel"),
        y,
    );
    drag(
        &mut page,
        u16::try_from(rect.right() - 80).expect("inside the panel"),
        y,
    );
    let (row, by) = page.list.view().reveal.expect("the row slid");
    assert_eq!(row, 0);
    assert_eq!(by, 70);
    tap(
        &mut page,
        u16::try_from(rect.right() - 4).expect("inside the panel"),
        y,
    );
    assert_eq!(page.demo.len(), PAGE - 1, "the row is gone");
    assert!(page.list.view().reveal.is_none());
}

#[test]
fn a_tap_selects_the_row_under_it() {
    let mut page = ListPage::default();
    let rect = page.list.area().rect;
    tap(
        &mut page,
        u16::try_from(rect.x + 10).expect("inside the panel"),
        u16::try_from(rect.y + 60).expect("inside the panel"),
    );
    assert_eq!(page.list.view().selected, Some(1));
}
