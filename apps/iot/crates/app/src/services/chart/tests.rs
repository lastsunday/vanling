use super::*;
use crate::shared::route::PageId;
use alloc::vec::Vec;

fn layout(page: &ChartPage) -> iot_core::ui::Layout {
    crate::services::testkit::layout(page, PageId::Chart)
}

fn tap(page: &mut ChartPage, tag: u16) {
    crate::services::testkit::tap(page, PageId::Chart, tag);
}

fn tap_value(page: &mut ChartPage, tag: u16, value: u16) {
    crate::services::testkit::tap_value(page, PageId::Chart, tag, value);
}

#[test]
fn the_whole_page_fits_one_declaration() {
    crate::services::testkit::assert_single_declaration::<ChartPage>(PageId::Chart);
}

#[test]
fn every_declared_control_is_drawn_once() {
    let page = ChartPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    assert_eq!(
        drawn,
        [
            chart::TAG,
            gauge::TAG,
            Action::Line.tag(),
            Action::Area.tag()
        ],
        "the bars, the dial, the line and the area each take one slot"
    );
}

#[test]
fn a_bar_picks_its_column_and_drives_the_dial() {
    let mut page = ChartPage::default();
    tap_value(&mut page, chart::TAG, 3);
    assert_eq!(page.view.column, Some(3));
    assert_eq!(page.view.gauge, BARS[3]);
}

#[test]
fn the_dial_advances_a_quarter_turn_per_tap() {
    let mut page = ChartPage::default();
    let start = page.view.gauge;
    tap(&mut page, gauge::TAG);
    assert_eq!(page.view.gauge, (start + 25).min(100));
}

#[test]
fn the_line_and_the_area_pick_their_own_columns() {
    let mut page = ChartPage::default();
    tap_value(&mut page, Action::Line.tag(), 5);
    tap_value(&mut page, Action::Area.tag(), 2);
    assert_eq!(page.view.line, Some(5));
    assert_eq!(page.view.area, Some(2));
}
