use super::*;
use crate::services::{LocalPage, Service};
use crate::shared::i18n::Lang;
use crate::shared::route::PageId;
use crate::shared::surface::{finish, headless};
use crate::shared::ui::scroll::LINE_PX as SCROLL_LINE;
use alloc::vec::Vec;
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Layout, PX};

fn layout(page: &ExtendedPage) -> Layout {
    crate::services::layout_of(page, PageId::Extended)
}

fn tap(page: &mut ExtendedPage, tag: u16) {
    let mut state = DeviceState::default();
    let intent = BusinessIntent::Gesture {
        wire: PageId::Extended.code(),
        intent: GestureIntent::Tap { tag, value: 0 },
    };
    page.remeasure(&layout(page));
    page.apply(&intent, &mut state);
}

#[test]
fn the_whole_page_fits_one_declaration() {
    for lang in Lang::ALL {
        let mut ui = headless();
        ExtendedPage::view(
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
fn the_focused_field_leaves_room_for_its_keyboard() {
    let mut focused = FrameSnapshot::default();
    focused.pages.extended.focus = true;
    let mut ui = headless();
    ExtendedPage::view(&focused, &mut ui);
    finish(&mut ui);
    assert_eq!(ui.tags().count(), 1, "only the keyboard is up while typing");
    assert!(ui.geometry().rect(keyboard::TAG).is_some());
}

#[test]
fn every_control_is_drawn_once() {
    let page = ExtendedPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let mut expected: Vec<u16> = Action::ALL.iter().map(|action| action.tag()).collect();
    expected.push(keypad::TAG);
    assert_eq!(drawn, expected);
}

#[test]
fn a_tap_changes_the_control_it_lands_on() {
    let mut page = ExtendedPage::default();
    tap(&mut page, Action::Chip2.tag());
    assert_eq!(page.values.chips, 1 | 4);
    tap(&mut page, Action::Inc.tag());
    assert_eq!(page.values.number, 4);
    tap(&mut page, Action::Dec.tag());
    tap(&mut page, Action::Dec.tag());
    assert_eq!(page.values.number, 2);
    tap(&mut page, Action::Form.tag());
    assert!(page.values.form_error);
    tap(&mut page, Action::Search.tag());
    assert!(page.values.focus);
}

#[test]
fn a_press_then_a_tap_reports_the_cell_under_the_finger() {
    let mut page = ExtendedPage::default();
    let area = page.scroll.area();
    let rect = layout(&page).rect(keypad::TAG).expect("a pad");
    let target = rect.y + rect.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let rect = layout(&page).rect(keypad::TAG).expect("a pad");
    let x = u16::try_from(rect.x + rect.w / 2).unwrap_or(0);
    let y = u16::try_from(rect.y + rect.h / 2).unwrap_or(0);
    assert!(
        page.scroll.area().rect.contains(i32::from(x), i32::from(y)),
        "the cell has to be on screen to be touched"
    );
    let cell = Keypad::key_at(rect, i32::from(x), i32::from(y)).expect("a cell");
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 40,
            at_ms: 40,
        },
    );
    assert_eq!(page.values.key, Some(cell));
}

#[test]
fn the_keypad_carries_its_own_tag() {
    let mut page = ExtendedPage::default();
    let rect = layout(&page).rect(keypad::TAG).expect("a pad");
    let area = page.scroll.area();
    let rows = rect.y + rect.h / 2 - (area.rect.y + area.rect.h / 2);
    let lines = i8::try_from((rows / i32::from(SCROLL_LINE)).clamp(-127, 127)).unwrap_or(0);
    page.scroll.apply(GestureIntent::Scroll {
        area: 0,
        lines,
        speed: 0,
    });
    let layout = layout(&page);
    let keypad = layout.rect(keypad::TAG).expect("a pad");
    assert_eq!(
        layout.at(keypad.x + 2, keypad.y + 2),
        Some(keypad::TAG),
        "the arena claims the scroll unless the pad is tagged"
    );
}

fn send(page: &mut ExtendedPage, event: GestureEvent) {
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
                wire: PageId::Extended.code(),
                intent,
            },
            &mut state,
        );
    }
}

/// The lift after a drag arrives as a tap; the pad must let the arena answer it.
#[test]
fn a_dragged_lift_presses_no_key_and_the_next_drag_still_scrolls() {
    let mut page = ExtendedPage::default();
    let area = page.scroll.area();
    let keypad = layout(&page).rect(keypad::TAG).expect("a pad");
    let target = keypad.y + keypad.h / 2 - (area.rect.y + area.rect.h / 2);
    page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
    let keypad = layout(&page).rect(keypad::TAG).expect("a pad");
    let x = keypad.x + keypad.w / 2;
    let y = keypad.y + keypad.h / 8;
    let (x, y) = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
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
    assert!(page.values.key.is_none(), "a lift presses no key");
    assert!(!page.scroll.dragging(), "the arena let the finger go");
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
fn the_pad_is_four_rows_of_full_touch_targets() {
    let page = ExtendedPage::default();
    let keypad = layout(&page).rect(keypad::TAG).expect("a pad");
    assert_eq!(keypad.h % 4, 0);
    assert!(keypad.h / 4 >= i32::from(page::TOUCH));
    for cell in 0..12u8 {
        let column = i32::from(cell % 3);
        let row = i32::from(cell / 3);
        let x = keypad.x + (column * 2 + 1) * keypad.w / 6;
        let y = keypad.y + (row * 2 + 1) * keypad.h / 8;
        assert_eq!(Keypad::key_at(keypad, x, y), Some(cell));
    }
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = ExtendedPage::default();
    let before = FrameSnapshot {
        page: PageId::Extended,
        pages: PageSnapshot {
            extended: page.snapshot(),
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
        page: PageId::Extended,
        pages: PageSnapshot {
            extended: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    assert!(after.pages.extended.area.offset > 0);
    let shift = crate::shared::scroll::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], after.pages.extended.area.offset);
}
