use super::*;
use crate::shared::ui::feed::{More, Refresh};
use crate::shared::ui::scroll::STEP_LINES;

#[test]
fn the_feed_starts_with_one_page() {
    let page = ListPage::default();
    assert_eq!(page.demo.loaded, PAGE);
    assert_eq!(page.feed.rows(), PAGE);
    assert_eq!(page.demo.len(), PAGE);
}

#[test]
fn a_pull_down_asks_to_refresh_and_the_work_resets_the_page() {
    let mut page = ListPage::default();
    let rect = page.feed.area().rect;
    let x = (rect.x + rect.w / 2) as u16;
    page.press(0, x, rect.y.max(0) as u16 + 4);
    page.drag_to(0, x, (rect.y + 120) as u16, 40);
    page.release(0, 0, 0, Some(40));
    assert_eq!(page.feed.refresh(), Refresh::Running);
    page.step(WORK_MS);
    assert_eq!(page.feed.refresh(), Refresh::Idle);
    assert_eq!(page.demo.loaded, PAGE);
    assert_eq!(page.feed.rows(), PAGE);
}

#[test]
fn reaching_the_end_loads_the_next_page_and_then_ends() {
    let mut page = ListPage::default();
    page.feed.scroll(60, 0);
    page.release(0, STEP_LINES, 0, None);
    assert_eq!(page.feed.more(), More::Running);
    page.step(WORK_MS);
    assert_eq!(page.demo.loaded, 2 * PAGE);
    while page.demo.loaded < TOTAL {
        page.feed.scroll(60, 0);
        page.release(0, STEP_LINES, 0, None);
        page.step(WORK_MS);
    }
    assert_eq!(page.demo.loaded, TOTAL);
    assert_eq!(page.feed.more(), More::End);
}

#[test]
fn a_left_slide_uncovers_the_band_and_a_tap_there_deletes() {
    let mut page = ListPage::default();
    let rect = page.feed.area().rect;
    let y = (rect.y + 20) as u16;
    page.press(0, (rect.x + rect.w - 10) as u16, y);
    page.drag_to(0, (rect.x + rect.w - 80) as u16, y, 40);
    let (row, by) = page.reveal.shown().expect("the row slid");
    assert_eq!(row, 0);
    assert_eq!(by, 70);
    page.tap((rect.right() - 4) as u16, y);
    assert_eq!(page.demo.len(), PAGE - 1, "the row is gone");
    assert!(page.reveal.shown().is_none());
}

#[test]
fn a_tap_selects_the_row_under_it() {
    let mut page = ListPage::default();
    let rect = page.feed.area().rect;
    page.tap((rect.x + 10) as u16, (rect.y + 60) as u16);
    assert_eq!(page.selected, Some(1));
}
