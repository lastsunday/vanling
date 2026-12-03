use super::*;
use crate::services::{LocalPage, PageBody};
use crate::shared::i18n::Lang;
use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::route::PageId;
use crate::shared::surface::{finish, headless};
use alloc::vec::Vec;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Layout, PX};

fn layout(page: &FeedbackPage) -> Layout {
    crate::services::layout_of(page, PageId::Feedback)
}

fn tap(page: &mut FeedbackPage, action: Action) {
    page.handle_event(
        GestureIntent::Tap {
            id: 0,
            tag: action.tag(),
            value: 0,
            rect: iot_core::ui::Rect::default(),
        },
        &DeviceState::default(),
    );
}

#[test]
fn the_whole_page_fits_one_declaration() {
    for lang in Lang::ALL {
        let mut ui = headless();
        FeedbackPage::view(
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
fn every_control_is_drawn_once() {
    let page = FeedbackPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let expected: Vec<u16> = Action::ALL.iter().map(|action| action.tag()).collect();
    assert_eq!(drawn, expected);
}

#[test]
fn the_banner_raises_a_toast_and_the_toast_takes_itself_down() {
    let mut page = FeedbackPage::default();
    assert!(!page.view.toast);
    tap(&mut page, Action::Banner);
    assert!(page.view.toast);
    assert!(page.view.banner);
    tap(&mut page, Action::Toast);
    assert!(!page.view.toast);
    tap(&mut page, Action::Banner);
    assert!(page.view.toast);
    assert!(!page.view.banner, "the second tap flips the notice");
}

#[test]
fn the_placeholder_swaps_for_content_and_the_overlay_covers_the_box() {
    let mut page = FeedbackPage::default();
    assert!(page.view.skeleton);
    tap(&mut page, Action::Skeleton);
    assert!(!page.view.skeleton);
    assert!(!page.view.overlay);
    tap(&mut page, Action::Overlay);
    assert!(page.view.overlay);
    tap(&mut page, Action::Overlay);
    assert!(!page.view.overlay);
}

#[test]
fn the_overlay_is_a_touch_target_while_it_is_up() {
    let mut page = FeedbackPage::default();
    tap(&mut page, Action::Overlay);
    let area = page.scroll.area();
    let max = i32::from(area.max());
    let rect = layout(&page).rect(Action::Overlay.tag()).expect("the box");
    let target = (rect.y + rect.h / 2 - (area.rect.y + area.rect.h / 2)).clamp(0, max);
    page.scroll.park(i16::try_from(target).unwrap_or(0));
    let rect = layout(&page).rect(Action::Overlay.tag()).expect("the box");
    let x = u16::try_from(rect.x + rect.w / 2).unwrap();
    let y = u16::try_from(rect.y + rect.h / 2).unwrap();
    let layout = layout(&page);
    for event in [
        GestureEvent::Press { id: 0, x, y },
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 40,
            at_ms: 40,
        },
    ] {
        page.on_input(
            &InputIntent {
                source: 0,
                event: InputEvent::Gesture(event),
            },
            &DeviceState::default(),
            &layout,
        );
        page.remeasure(&layout);
    }
    assert!(!page.view.overlay);
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = FeedbackPage::default();
    let before = FrameSnapshot {
        page: PageId::Feedback,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            feedback: page.view,
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    page.scroll.scroll(0, 3, 0);
    let after = FrameSnapshot {
        page: PageId::Feedback,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            feedback: page.view,
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    assert!(after.pages.scroll.first().offset > 0);
    let shift = crate::shared::snapshot::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], after.pages.scroll.first().offset);
}

fn tap_pixels(page: &mut FeedbackPage, x: u16, y: u16) {
    let layout = layout(page);
    for event in [
        GestureEvent::Press { id: 0, x, y },
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 40,
            at_ms: 40,
        },
    ] {
        page.on_input(
            &InputIntent {
                source: 0,
                event: InputEvent::Gesture(event),
            },
            &DeviceState::default(),
            &layout,
        );
        page.remeasure(&layout);
    }
}

#[test]
fn the_button_and_the_overlay_it_raises_answer_by_their_pixels() {
    let mut page = FeedbackPage::default();
    // Scroll to the last control the way the board does: park at the real max.
    let first = layout(&page);
    let info = first.scroll(crate::shared::page::AREA).unwrap();
    page.scroll.park(info.max());
    let second = layout(&page);
    let button = second.rect(Action::Overlay.tag()).expect("the button");
    let x = u16::try_from(button.x + button.w / 2).unwrap();
    let y = u16::try_from(button.y + button.h / 2).unwrap();
    tap_pixels(&mut page, x, y);
    assert!(page.view.overlay, "the button raises the overlay");
    // The overlay is now drawn at the same place; tap it by its own pixels.
    let third = layout(&page);
    let overlay = third.rect(Action::Overlay.tag()).expect("the overlay");
    let x = u16::try_from(overlay.x + overlay.w / 2).unwrap();
    let y = u16::try_from(overlay.y + overlay.h / 2).unwrap();
    tap_pixels(&mut page, x, y);
    assert!(
        !page.view.overlay,
        "the overlay comes down on its own pixels"
    );
}
