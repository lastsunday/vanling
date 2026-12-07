use super::*;
use crate::services::LocalPage;
use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::route::PageId;
use crate::shared::surface::{finish, headless};
use crate::shared::ui::foundation::theme;
use crate::shared::ui::interaction::scroll::LINE_PX as SCROLL_LINE;
use alloc::vec::Vec;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Layout;
use iot_core::ui::panel::CONTENT_BOTTOM;

fn layout(page: &ExtendedPage) -> Layout {
    crate::services::testkit::layout(page, PageId::Extended)
}

fn tap(page: &mut ExtendedPage, tag: u16) {
    crate::services::testkit::tap(page, PageId::Extended, tag);
}

#[test]
fn the_whole_page_fits_one_declaration() {
    crate::services::testkit::assert_single_declaration::<ExtendedPage>(PageId::Extended);
}

#[test]
fn the_focused_field_leaves_room_for_its_keyboard() {
    let mut focused = FrameSnapshot::default();
    focused.pages.extended.focus = true;
    let mut ui = headless();
    ExtendedPage::view(&focused, &mut ui);
    finish(&mut ui);
    let tags: Vec<u16> = ui.tags().map(|(tag, _)| tag).collect();
    assert_eq!(
        tags,
        [Action::Search.tag(), keyboard::TAG],
        "typing shows the field and the keyboard, not the gallery"
    );
    let layout = ui.geometry();
    let field = layout.rect(Action::Search.tag()).expect("a field");
    let keys = layout.rect(keyboard::TAG).expect("a keyboard");
    assert_eq!(field.bottom(), keys.y, "the field sits on the keyboard");
    assert_eq!(keys.h, i32::from(keyboard::H));
    assert_eq!(keys.bottom(), CONTENT_BOTTOM as i32);
}

#[test]
fn a_hold_on_the_search_value_selects_the_word_under_the_finger() {
    let mut page = ExtendedPage::default();
    tap(&mut page, Action::Search.tag());
    page.field.text_mut().paste(b"alpha beta");
    let rect = layout(&page).rect(Action::Search.tag()).expect("a field");
    let face = iot_core::ui::font::Face::new();
    let lead = i32::from(search_field::lead()) + i32::from(theme::FIELD_PAD);
    let x = rect.x + lead + face.measure(b"alpha ") as i32 + 2;
    let (x, y) = (
        u16::try_from(x).expect("a panel x"),
        u16::try_from(rect.y + rect.h / 2).expect("a panel y"),
    );
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 700,
        },
    );
    assert_eq!(
        page.field.selected(),
        Some(&b"beta"[..]),
        "the press is read against the value, past the mark and its gap"
    );
}

#[test]
fn the_search_caret_starts_past_the_mark_and_follows_the_cursor() {
    let mut text = keyboard::Text::<FIELD_BYTES>::default();
    text.paste(b"ab");
    let mut snapshot = FrameSnapshot::default();
    snapshot.pages.extended = ExtendedSnapshot {
        focus: true,
        text,
        ..Default::default()
    };
    let mut ui = headless();
    ExtendedPage::view(&snapshot, &mut ui);
    finish(&mut ui);
    let field = ui.geometry().rect(Action::Search.tag()).expect("a field");
    let face = iot_core::ui::font::Face::new();
    let x = field.x
        + i32::from(theme::FIELD_PAD)
        + i32::from(search_field::lead())
        + face.measure(b"ab") as i32;
    let caret = ui
        .rects()
        .find(|rect| rect.w == 1 && rect.h == iot_core::ui::panel::LINE as i32 && rect.x == x)
        .expect("a caret past the mark at the cursor");
    assert!(caret.y >= field.y && caret.y < field.bottom());
}

#[test]
fn focusing_drops_the_scroll_box_and_the_keyboard_drag_does_not_scroll() {
    let mut page = ExtendedPage::default();
    tap(&mut page, Action::Search.tag());
    assert!(page.field.focused());
    let layout = layout(&page);
    page.remeasure(&layout);
    assert!(page.scroll.area().id.is_none(), "the gallery is gone");
    let keys = layout.rect(keyboard::TAG).expect("a keyboard");
    let x = u16::try_from(keys.x + keys.w / 2).unwrap();
    let y = u16::try_from(keys.y + keys.h / 2).unwrap();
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
    assert_eq!(page.scroll.area().offset, 0, "no stale box to scroll");
}

#[test]
fn every_control_is_drawn_once() {
    let page = ExtendedPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let mut expected: Vec<u16> = Action::ALL
        .iter()
        .filter(|action| !matches!(action, Action::Combo0 | Action::Combo1 | Action::Combo2))
        .map(|action| action.tag())
        .collect();
    let at = expected
        .iter()
        .position(|tag| *tag == Action::Range.tag())
        .expect("the range follows the pad");
    expected.insert(at, keypad::TAG);
    assert_eq!(drawn, expected);
}

#[test]
fn opening_the_combobox_draws_its_rows() {
    let mut page = ExtendedPage::default();
    tap(&mut page, Action::ComboField.tag());
    assert!(page.view.combo_open);
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    for action in [Action::Combo0, Action::Combo1, Action::Combo2] {
        assert!(drawn.contains(&action.tag()), "the row is a touch target");
    }
    tap(&mut page, Action::Combo1.tag());
    assert_eq!(page.view.combo, Some(1));
    assert!(!page.view.combo_open, "a pick closes the list");
}

#[test]
fn the_password_reveals_and_the_code_tracks_its_cell() {
    let mut page = ExtendedPage::default();
    assert!(!page.view.reveal);
    tap(&mut page, Action::Password.tag());
    assert!(page.view.reveal);
    tap(&mut page, Action::Otp2.tag());
    assert_eq!(page.view.otp_focus, Some(2));
}

#[test]
fn a_drag_moves_the_nearer_range_end() {
    let mut page = ExtendedPage::default();
    page.remeasure(&layout(&page));
    let rect = layout(&page).rect(Action::Range.tag()).expect("a range");
    page.handle_event(
        GestureIntent::Slide {
            id: 0,
            tag: Action::Range.tag(),
            dx: 0,
            x: 5,
            rect,
        },
        &DeviceState::default(),
    );
    let dragged = page.snapshot();
    assert_eq!(dragged.range_low, 0, "the nearer end follows the point");
    assert_eq!(dragged.range_high, 70, "the far end stays");

    page.handle_event(
        GestureIntent::Slide {
            id: 0,
            tag: Action::Range.tag(),
            dx: 0,
            x: u16::try_from(rect.w).unwrap_or(0),
            rect,
        },
        &DeviceState::default(),
    );
    let dragged = page.snapshot();
    assert!(dragged.range_high > 70, "the high end follows the point");
    assert_eq!(dragged.range_low, 0, "the ends never cross");
}

#[test]
fn a_tap_changes_the_control_it_lands_on() {
    let mut page = ExtendedPage::default();
    tap(&mut page, Action::Chip2.tag());
    assert_eq!(page.view.chips, 1 | 4);
    tap(&mut page, Action::Inc.tag());
    assert_eq!(page.view.number, 4);
    tap(&mut page, Action::Dec.tag());
    tap(&mut page, Action::Dec.tag());
    assert_eq!(page.view.number, 2);
    tap(&mut page, Action::Form.tag());
    assert!(page.view.form_error);
    tap(&mut page, Action::Search.tag());
    assert!(page.field.focused());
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
    assert_eq!(page.keypad.key(), Some(cell));
}

#[test]
fn the_keypad_carries_its_own_tag() {
    let mut page = ExtendedPage::default();
    let rect = layout(&page).rect(keypad::TAG).expect("a pad");
    let area = page.scroll.area();
    let rows = rect.y + rect.h / 2 - (area.rect.y + area.rect.h / 2);
    let lines = i8::try_from((rows / i32::from(SCROLL_LINE)).clamp(-127, 127)).unwrap_or(0);
    page.scroll.scroll(0, lines, 0);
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
    let layout = layout(page);
    page.on_input(&op, &DeviceState::default(), &layout);
    page.remeasure(&layout);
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
    assert!(page.keypad.key().is_none(), "a lift presses no key");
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
    page.scroll.scroll(0, 1, 0);
    let before = FrameSnapshot {
        page: PageId::Extended,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            extended: page.view,
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    page.scroll.scroll(0, 3, 0);
    let after = FrameSnapshot {
        page: PageId::Extended,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            extended: page.view,
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    let moved = after.pages.scroll.first().offset - before.pages.scroll.first().offset;
    assert!(moved > 0);
    let shift = crate::shared::snapshot::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], moved);
}

#[test]
fn a_clipboard_value_copied_elsewhere_pastes_here() {
    let mut page = ExtendedPage::default();
    let mut state = DeviceState::default();
    state.clipboard.set(b"hi");
    page.on_action(SelectionAction::Paste.tag(), 0, &state);
    assert_eq!(page.field.text().as_bytes(), b"hi");
}
