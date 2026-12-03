use super::*;
use crate::services::LocalPage;
use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::route::PageId;
use crate::shared::surface::{finish, headless};
use crate::shared::ui::widgets::{dots, pager};
use alloc::vec::Vec;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Layout, PX};

fn layout(page: &AdvancedPage) -> Layout {
    crate::services::layout_of(page, PageId::Advanced)
}

fn tap(page: &mut AdvancedPage, action: Action) {
    tap_tag(page, action.tag());
}

fn tap_tag(page: &mut AdvancedPage, tag: u16) {
    tap_value(page, tag, 0);
}

fn tap_value(page: &mut AdvancedPage, tag: u16, value: u16) {
    let rect = layout(page).rect(tag).unwrap_or_default();
    page.handle_event(
        GestureIntent::Tap {
            id: 0,
            tag,
            value,
            rect,
        },
        &DeviceState::default(),
    );
}

#[test]
fn the_whole_page_fits_one_declaration() {
    for lang in Lang::ALL {
        let mut ui = headless();
        AdvancedPage::view(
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
    let page = AdvancedPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let expected: Vec<u16> = [
        Action::App.tag(),
        Action::Nav0.tag(),
        Action::Nav1.tag(),
        Action::Nav2.tag(),
        Action::Tab0.tag(),
        Action::Tab1.tag(),
        Action::Tab2.tag(),
        pager::TAG,
        dots::TAG,
        Action::Auto.tag(),
        carousel::TAG,
        Action::Accordion.tag(),
        Action::Seg0.tag(),
        Action::Seg1.tag(),
        Action::Seg2.tag(),
        Action::Step.tag(),
    ]
    .to_vec();
    assert_eq!(drawn, expected);
}

#[test]
fn a_tap_changes_the_control_it_lands_on() {
    let mut page = AdvancedPage::default();
    tap(&mut page, Action::Nav2);
    assert_eq!(page.view.nav, 2);
    tap(&mut page, Action::Tab0);
    assert_eq!(page.view.tab, 0);
    tap(&mut page, Action::Seg2);
    assert_eq!(page.view.segment, 2);
    tap(&mut page, Action::Step);
    assert_eq!(page.view.step, 1);
    tap(&mut page, Action::Accordion);
    assert!(!page.view.open);
    tap(&mut page, Action::App);
    assert!(page.view.action);
}

#[test]
fn the_dots_and_the_pager_share_one_index() {
    let mut page = AdvancedPage::default();
    assert_eq!(page.pager.index(), 1);
    tap_value(&mut page, pager::CARD, 2);
    assert_eq!(page.pager.index(), 2);
    tap_value(&mut page, pager::CARD, 0);
    assert_eq!(page.pager.index(), 0, "the left peek picks card 0");
}

fn send(page: &mut AdvancedPage, event: GestureEvent) {
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    };
    let layout = layout(page);
    page.on_input(&op, &DeviceState::default(), &layout);
    page.remeasure(&layout);
}

/// The lift after a drag arrives as a tap; the pager must let the arena answer it.
#[test]
fn a_dragged_lift_turns_no_card_and_the_next_drag_still_scrolls() {
    let mut page = AdvancedPage::default();
    let area = page.scroll.area();
    let pager = layout(&page).rect(pager::TAG).expect("a pager");
    let target = pager.y + pager.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let pager = layout(&page).rect(pager::TAG).expect("a pager");
    let card = pager::card_width(pager);
    let x = pager.x + (pager.w - card) / 2 + card / 2;
    let y = pager.y + pager.h / 2;
    let (x, y) = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    let index = page.pager.index();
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
    send(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x,
            y: y - 30,
            held_ms: 40,
            at_ms: 40,
        },
    );
    assert_eq!(page.pager.index(), index, "a lift turns no page");
    assert!(!page.scroll.owns(0), "the arena let the finger go");
    let moved = page.scroll.area().offset;
    send(
        &mut page,
        GestureEvent::Press {
            id: 1,
            x,
            y: y - 30,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
            id: 1,
            x,
            y: y - 60,
            at_ms: 20,
        },
    );
    assert!(page.scroll.area().offset > moved, "the next drag scrolls");
}

#[test]
fn a_tap_on_a_peeking_card_picks_that_card() {
    let mut page = AdvancedPage::default();
    let area = page.scroll.area();
    let pager = layout(&page).rect(pager::TAG).expect("a pager");
    let target = pager.y + pager.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let pager = layout(&page).rect(pager::TAG).expect("a pager");
    let card = pager::card_width(pager);
    let step = pager::pitch(pager);
    let origin = pager.x + (pager.w - card) / 2;
    let x = u16::try_from(origin + step + 4).unwrap();
    let y = u16::try_from(pager.y + pager.h / 2).unwrap();
    let layout = layout(&page);
    page.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 0,
                at_ms: 0,
            }),
        },
        &DeviceState::default(),
        &layout,
    );
    page.remeasure(&layout);
    assert_eq!(page.pager.index(), 2, "the right peek is the next card");
}

#[test]
fn a_slide_turns_the_pager_by_its_release_travel() {
    let mut page = AdvancedPage::default();
    let layout = layout(&page);
    for intent in [
        GestureIntent::Press {
            id: 0,
            tag: pager::TAG,
            value: 0,
            x: 100,
            y: 100,
            rect: layout.rect(pager::TAG).unwrap_or_default(),
        },
        GestureIntent::Slide {
            id: 0,
            tag: pager::TAG,
            dx: -80,
            x: 100,
            rect: layout.rect(pager::TAG).unwrap_or_default(),
        },
        GestureIntent::SlideEnd {
            id: 0,
            tag: pager::TAG,
            dx: -80,
            x: 100,
            rect: layout.rect(pager::TAG).unwrap_or_default(),
        },
    ] {
        page.handle_event(intent, &DeviceState::default());
    }
    assert_eq!(page.pager.index(), 2, "a left drag advances one card");
    assert_eq!(page.pager.drag(), 0, "the release snaps");
}

#[test]
fn every_dot_is_touch_wide_and_picks_its_own_card() {
    let mut page = AdvancedPage::default();
    let strip = layout(&page).rect(dots::TAG).expect("a dot strip");
    assert!(dots::fit(strip) >= PAGER_COUNT, "the strip holds every dot");
    let area = page.scroll.area();
    let target = strip.y + strip.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let strip = layout(&page).rect(dots::TAG).expect("a dot strip");
    let span = i32::from(PAGER_COUNT - 1) * dots::PITCH;
    let left = strip.x + (strip.w - span) / 2;
    let x = u16::try_from(left).unwrap();
    let y = u16::try_from(strip.y + strip.h / 2).unwrap();
    let layout = layout(&page);
    page.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 0,
                at_ms: 0,
            }),
        },
        &DeviceState::default(),
        &layout,
    );
    page.remeasure(&layout);
    assert_eq!(page.pager.index(), 0);
}

#[test]
fn the_auto_switch_turns_the_carousel_on_its_own_clock() {
    let mut page = AdvancedPage::default();
    assert!(!page.carousel.autoplay(), "a carousel waits for a finger");
    page.tick(1_000);
    assert_eq!(page.carousel.index(), 1, "a still carousel does not turn");
    tap(&mut page, Action::Auto);
    assert!(page.carousel.autoplay());
    page.tick(1_000);
    assert_eq!(page.carousel.index(), 1, "half the dwell is not a turn");
    assert_eq!(page.carousel.progress(), 50);
    page.tick(1_000);
    assert_eq!(page.carousel.index(), 2, "the dwell turns one card");
    assert_eq!(page.carousel.progress(), 0);
    page.tick(2_000);
    assert_eq!(page.carousel.index(), 0, "and wraps");
    tap(&mut page, Action::Auto);
    page.tick(1_000);
    assert_eq!(page.carousel.progress(), 0, "the switch stops the clock");
}

#[test]
fn a_swipe_turns_the_carousel_and_restarts_its_dwell() {
    let mut page = AdvancedPage::default();
    let layout = layout(&page);
    for intent in [
        GestureIntent::Press {
            id: 0,
            tag: carousel::TAG,
            value: 0,
            x: 100,
            y: 100,
            rect: layout.rect(carousel::TAG).unwrap_or_default(),
        },
        GestureIntent::Slide {
            id: 0,
            tag: carousel::TAG,
            dx: -80,
            x: 100,
            rect: layout.rect(carousel::TAG).unwrap_or_default(),
        },
        GestureIntent::SlideEnd {
            id: 0,
            tag: carousel::TAG,
            dx: -80,
            x: 100,
            rect: layout.rect(carousel::TAG).unwrap_or_default(),
        },
    ] {
        page.handle_event(intent, &DeviceState::default());
    }
    assert_eq!(page.carousel.index(), 2, "a left drag advances one card");
    assert_eq!(page.carousel.drag(), 0, "the release snaps");
    assert_eq!(page.carousel.progress(), 0);
}

#[test]
fn a_tap_on_a_carousel_card_picks_it_without_moving_the_pager() {
    let mut page = AdvancedPage::default();
    let area = page.scroll.area();
    let carousel = layout(&page).rect(carousel::TAG).expect("a carousel");
    let target = carousel.y + carousel.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let carousel = layout(&page).rect(carousel::TAG).expect("a carousel");
    let card = pager::card_width(carousel);
    let step = pager::pitch(carousel);
    let origin = carousel.x + (carousel.w - card) / 2;
    let x = u16::try_from(origin + step + 4).unwrap();
    let y = u16::try_from(carousel.y + carousel.h / 2).unwrap();
    let layout = layout(&page);
    page.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 0,
                at_ms: 0,
            }),
        },
        &DeviceState::default(),
        &layout,
    );
    page.remeasure(&layout);
    assert_eq!(page.carousel.index(), 2, "the right peek is the next card");
    assert_eq!(page.pager.index(), 1, "the pager above keeps its own card");
}

#[test]
fn the_dwell_bar_is_not_a_card() {
    let mut page = AdvancedPage::default();
    let area = page.scroll.area();
    let carousel = layout(&page).rect(carousel::TAG).expect("a carousel");
    let target = carousel.y + carousel.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let carousel = layout(&page).rect(carousel::TAG).expect("a carousel");
    let card = pager::card_width(carousel);
    let step = pager::pitch(carousel);
    let origin = carousel.x + (carousel.w - card) / 2;
    let x = u16::try_from(origin + step + 4).unwrap();
    let y = u16::try_from(carousel.bottom() - 2).unwrap();
    let layout = layout(&page);
    page.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 0,
                at_ms: 0,
            }),
        },
        &DeviceState::default(),
        &layout,
    );
    page.remeasure(&layout);
    assert_eq!(page.carousel.index(), 1, "the bar is decoration");
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = AdvancedPage::default();
    let before = FrameSnapshot {
        page: PageId::Advanced,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            advanced: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    page.scroll.scroll(0, 3, 0);
    let after = FrameSnapshot {
        page: PageId::Advanced,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            advanced: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    assert!(after.pages.scroll.first().offset > 0);
    let shift = crate::shared::snapshot::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], after.pages.scroll.first().offset);
}

#[test]
fn a_tap_that_stops_a_glide_still_steps_the_stepper() {
    let mut page = AdvancedPage::default();
    page.remeasure(&layout(&page));
    let area = page.scroll.area();
    page.scroll.park(area.max());
    let layout = layout(&page);
    let rect = layout
        .rect(Action::Step.tag())
        .expect("the stepper is visible");
    let (x, y) = (
        u16::try_from(rect.x + rect.w / 2).unwrap(),
        u16::try_from(rect.y + rect.h / 2).unwrap(),
    );
    page.scroll.fling(0, 400);
    assert!(page.scroll.moving(), "the page is still gliding");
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
    }
    assert_eq!(
        page.view.step, 1,
        "the touch that stops a glide taps what it landed on"
    );
}

#[test]
fn a_drag_that_stops_a_glide_does_not_step_the_stepper() {
    let mut page = AdvancedPage::default();
    page.remeasure(&layout(&page));
    let area = page.scroll.area();
    page.scroll.park(area.max());
    let layout = layout(&page);
    let rect = layout
        .rect(Action::Step.tag())
        .expect("the stepper is visible");
    let (x, y) = (
        u16::try_from(rect.x + rect.w / 2).unwrap(),
        u16::try_from(rect.y + rect.h / 2).unwrap(),
    );
    page.scroll.fling(0, 400);
    assert!(page.scroll.moving(), "the page is still gliding");
    for event in [
        GestureEvent::Press { id: 0, x, y },
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 20,
            at_ms: 20,
        },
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
    }
    assert_eq!(
        page.view.step, 0,
        "a finger that travelled scrolled the page instead of tapping"
    );
}
