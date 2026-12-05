use super::*;
use crate::services::LocalPage;
use crate::shared::route::PageId;
use crate::shared::snapshot::PageSnapshot;
use crate::shared::ui::interaction::scroll::BAR_LINGER_MS;
use alloc::vec::Vec;
use iot_core::ui::Layout;

fn layout(page: &ScrollDemoPage) -> Layout {
    crate::services::testkit::layout(page, PageId::Scroll)
}

fn tap(page: &mut ScrollDemoPage, action: Action) {
    crate::services::testkit::tap(page, PageId::Scroll, action.tag());
}

#[test]
fn the_whole_page_fits_one_declaration() {
    crate::services::testkit::assert_single_declaration::<ScrollDemoPage>(PageId::Scroll);
}

#[test]
fn every_mode_is_drawn_once() {
    let page = ScrollDemoPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let expected: Vec<u16> = [Action::Off.tag(), Action::Auto.tag(), Action::On.tag()].to_vec();
    assert_eq!(drawn, expected);
}

#[test]
fn a_tap_picks_the_mode_and_the_frame_follows() {
    let mut page = ScrollDemoPage::default();
    assert_eq!(page.frame().mode, ScrollBarMode::Auto);

    tap(&mut page, Action::Off);
    assert_eq!(page.mode, ScrollBarMode::Off);
    assert_eq!(page.frame().mode, ScrollBarMode::Off);
    assert!(!page.frame().areas[0].bar);

    tap(&mut page, Action::On);
    assert_eq!(page.frame().mode, ScrollBarMode::On);
    assert!(page.frame().areas[0].bar);
}

#[test]
fn only_auto_keeps_the_render_loop_awake() {
    let mut page = ScrollDemoPage::default();
    page.scroll.scroll(0, 1, 0);
    assert!(page.frame().bar_active);

    tap(&mut page, Action::On);
    assert!(!page.frame().bar_active, "an always-on bar needs no tick");

    tap(&mut page, Action::Off);
    assert!(!page.frame().bar_active);
}

#[test]
fn the_page_publishes_the_mode_it_picked() {
    let mut page = ScrollDemoPage::default();
    tap(&mut page, Action::Off);
    let mut pages = PageSnapshot::default();
    page.publish(&mut pages);
    assert_eq!(pages.scroll_demo.mode, ScrollBarMode::Off);
}

#[test]
fn an_auto_bar_hides_after_the_linger() {
    let mut page = ScrollDemoPage::default();
    page.scroll.drag(0, 10);
    page.scroll.fling(0, 0);
    assert!(page.frame().areas[0].bar);
    assert!(page.frame().bar_active);

    for _ in 0..=(u32::from(BAR_LINGER_MS) / 20) {
        page.tick(20);
    }
    let frame = page.frame();
    assert!(!frame.areas[0].bar);
    assert!(!frame.bar_active);
}
