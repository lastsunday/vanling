use super::*;
use crate::light::rgb565;
use crate::shared::intent::ime::Script;
use crate::shared::intent::{GestureIntent, Key, Layer, MULTITAP_WINDOW_MS};
use crate::shared::ui::foundation::selection::{Selection, Side};
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::controller::{Controller, EventResult};
use crate::shared::ui::widgets::TextField;
use crate::shared::ui::widgets::candidates::CELL as STRIP_CELL;
use crate::ui::panel::TOUCH_MIN;
use crate::ui::{BoxConstraints, Canvas, PX, PaintScreen, Rect, Ui};
use alloc::vec;
use alloc::vec::Vec;

#[test]
fn the_grid_holds_every_character_key_and_the_controls() {
    let keys: Vec<Key> = (0..KEYS)
        .filter_map(|cell| key_of(Layer::Abc, cell))
        .collect();
    assert_eq!(keys.len(), KEYS, "every cell is a key");
    for key in [
        Key::Backspace,
        Key::Shift,
        Key::Layer,
        Key::Cancel,
        Key::Ime,
    ] {
        assert!(keys.contains(&key), "{key:?} is missing");
    }
}

#[test]
fn a_tap_types_and_a_repeat_cycles() {
    let mut text = Text::<FIELD_BYTES>::default();
    let two = Layer::Abc.face(1);
    text.edit(Key::Char(two), 0);
    assert_eq!(text.as_bytes(), b"a");
    text.edit(Key::Char(two), 100);
    assert_eq!(text.as_bytes(), b"b");
    text.edit(Key::Char(two), 200);
    assert_eq!(text.as_bytes(), b"c");
    text.edit(Key::Char(two), 300);
    assert_eq!(text.as_bytes(), b"a");
}

#[test]
fn a_hold_on_a_grabbed_field_end_only_lets_it_go() {
    let rect = Rect::new(20, 10, 200, 44);
    let mut field = Field::<FIELD_BYTES>::new(7).lead(9);
    field.text_mut().paste(b"abc def");
    field.select_all();
    let x = field.text().x_at(7, field.value_rect(rect));
    let x = u16::try_from(x).expect("a panel x");
    field.handle_event(&GestureIntent::Press {
        id: 0,
        tag: 7,
        value: 0,
        x,
        y: 20,
        rect,
    });
    assert_eq!(field.text().grab(), Some(Side::Right));
    field.handle_event(&GestureIntent::Hold {
        id: 0,
        tag: 7,
        x,
        y: 20,
        rect,
    });
    assert_eq!(field.text().grab(), None, "the slow lift let the end go");
    assert_eq!(
        field.selection().map(Selection::range),
        Some((0, 7)),
        "and kept the whole run instead of re-selecting one word"
    );
}

#[test]
fn an_unfocused_field_ignores_keys_and_the_strip() {
    let mut field = Field::<FIELD_BYTES>::new(7);
    field.text_mut().set(b"kept");
    assert_eq!(
        field.handle_event(&GestureIntent::Key {
            tag: TAG,
            key: Key::Backspace,
            at_ms: 0,
        }),
        EventResult::Ignored
    );
    assert_eq!(field.text().as_bytes(), b"kept");
    assert_eq!(
        field.handle_event(&GestureIntent::Slide {
            id: 0,
            tag: STRIP_CELL as u16,
            dx: 10,
            x: 0,
            rect: Rect::new(0, 0, 100, 20),
        }),
        EventResult::Ignored
    );
    field.set_focused(true);
    assert_eq!(
        field.handle_event(&GestureIntent::Key {
            tag: TAG,
            key: Key::Backspace,
            at_ms: 0,
        }),
        EventResult::Handled
    );
    assert_eq!(field.text().as_bytes(), b"kep");
}

#[test]
fn a_gap_ends_the_cycle_and_backspace_removes_the_last() {
    let mut text = Text::<FIELD_BYTES>::default();
    let two = Layer::Abc.face(1);
    text.edit(Key::Char(two), 0);
    text.edit(Key::Char(two), MULTITAP_WINDOW_MS + 1);
    assert_eq!(text.as_bytes(), b"aa", "a new tap starts the cycle over");
    text.edit(Key::Backspace, 0);
    assert_eq!(text.as_bytes(), b"a");
}

#[test]
fn the_field_stops_at_its_capacity() {
    let mut text = Text::<4>::default();
    for _ in 0..8 {
        text.edit(Key::Char(b' '), 0);
    }
    assert_eq!(text.as_bytes(), b"    ");
}

#[test]
fn a_panel_point_reads_back_the_key_it_landed_on() {
    let rect = Rect::new(10, 20, 200, H as i32);
    for cell in 0..KEYS {
        let (x, y) = key_centre(rect, cell);
        assert_eq!(
            key_at(rect, i32::from(x), i32::from(y), Layer::Abc),
            key_of(Layer::Abc, cell),
            "cell {cell}"
        );
    }
    assert_eq!(key_at(rect, rect.x - 1, rect.y, Layer::Abc), None);
    assert_eq!(key_at(rect, rect.x, rect.bottom(), Layer::Abc), None);
}

#[test]
fn every_key_is_a_full_touch_target() {
    assert!(KEY_H >= TOUCH_MIN as i32);
    assert_eq!(H, (KEY_H * ROWS as i32) as i16);
}

#[test]
fn backspace_removes_a_whole_character() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste("中".as_bytes());
    assert_eq!(text.as_bytes(), "中".as_bytes());
    text.edit(Key::Backspace, 0);
    assert!(text.is_empty(), "the three bytes went together");
}

#[test]
fn a_selection_runs_in_either_direction_and_deletes_whole() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste("abc".as_bytes());
    text.select_all();
    let rect = Rect::new(0, 0, 100, 44);
    text.press_at(90, rect);
    text.drag_to(0, rect);
    assert_eq!(text.selected(), Some(&b"abc"[..]));
    assert!(text.delete_selection());
    assert!(text.is_empty());
}

#[test]
fn a_paste_takes_the_prefix_that_fits() {
    let mut text = Text::<4>::default();
    text.paste(b"ab");
    assert!(text.paste(b"cde"));
    assert_eq!(
        text.as_bytes(),
        b"abcd",
        "the head of the clipboard went in"
    );
}

#[test]
fn fitting_counts_the_selection_as_freed_and_stops_on_a_character() {
    let mut text = Text::<4>::default();
    text.paste(b"ab");
    assert_eq!(text.fitting(b"cde"), 2);
    text.select_all();
    assert_eq!(text.fitting(b"cde"), 3, "the selection makes room");
    assert_eq!(text.fitting(b"abcd"), 4);
    assert_eq!(text.fitting(b"abcde"), 4);
}

#[test]
fn a_paste_never_cuts_a_character_in_half() {
    let mut text = Text::<5>::default();
    text.paste(b"ab");
    assert_eq!(text.fitting("中".as_bytes()), 3);
    let mut short = Text::<4>::default();
    short.paste(b"ab");
    assert!(
        !short.paste("中".as_bytes()),
        "two free bytes hold no hanzi"
    );
    assert_eq!(short.as_bytes(), b"ab");
}

#[test]
fn a_paste_replaces_the_selection() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste(b"abc");
    text.select_all();
    assert!(text.paste(b"xy"));
    assert_eq!(text.as_bytes(), b"xy");
}

#[test]
fn the_ime_composes_letters_and_commits_the_first_candidate() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.edit(Key::Ime, 0);
    let mut at = 0;
    for (face, taps) in [(b'9', 4), (b'4', 2), (b'6', 3)] {
        for _ in 0..taps {
            at += 100;
            text.edit(Key::Char(face), at);
        }
    }
    assert_eq!(text.compose(), b"zho");
    text.edit(Key::Candidate(0), 0);
    assert_eq!(text.as_bytes(), "中".as_bytes());
    assert!(!text.composing());
}

fn compose_z(text: &mut Text<FIELD_BYTES>) {
    text.edit(Key::Ime, 0);
    let mut at = 0;
    for _ in 0..4 {
        at += 100;
        text.edit(Key::Char(b'9'), at);
    }
    assert_eq!(text.compose(), b"z");
}

#[test]
fn the_strip_follows_the_finger_and_snaps_to_a_cell() {
    let mut text = Text::<FIELD_BYTES>::default();
    compose_z(&mut text);
    let max = text.strip_max();
    assert!(max > 0, "z has more candidates than one window");
    text.slide(-30);
    assert_eq!(text.strip, 30);
    text.slide_end(-30);
    assert_eq!(text.strip, i32::from(STRIP_CELL), "30 px snaps to one cell");
    text.strip = max - 10;
    text.slide_end(-i16::MAX);
    assert_eq!(text.strip, max, "the rail stops at its last window");
    text.strip = 10;
    text.slide(i16::MAX);
    assert_eq!(text.strip, 0, "the rail stops at its head");
    text.edit(Key::Char(b'4'), 20_000);
    assert_eq!(text.strip, 0, "a new letter puts the rail back at its head");
}

#[test]
fn a_later_cell_commits_its_absolute_candidate() {
    let mut text = Text::<FIELD_BYTES>::default();
    compose_z(&mut text);
    text.slide(-STRIP_CELL);
    text.slide_end(-STRIP_CELL);
    assert_eq!(text.strip_start(), 1);
    let found = text.candidates();
    let expected = char::from_u32(found.chars[0]).expect("a candidate");
    text.commit(1);
    let mut buf = [0u8; 4];
    assert_eq!(text.as_bytes(), expected.encode_utf8(&mut buf).as_bytes());
}

#[test]
fn the_script_key_converts_the_whole_field_only_while_chinese_is_on() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste("发中".as_bytes());
    text.edit(Key::Script, 0);
    assert_eq!(text.as_bytes(), "发中".as_bytes(), "EN ignores the hold");
    text.edit(Key::Ime, 0);
    text.edit(Key::Script, 0);
    assert_eq!(text.script(), Script::Traditional);
    assert_eq!(text.as_bytes(), "發中".as_bytes());
    assert_eq!(text.script_face(), "繁".as_bytes());
    text.edit(Key::Script, 0);
    assert_eq!(text.as_bytes(), "发中".as_bytes());
    assert_eq!(text.script_face(), "中".as_bytes());
}

#[test]
fn a_hold_selects_the_word_under_the_finger() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste(b"ab cd");
    let rect = Rect::new(0, 0, 200, 44);
    text.select_word(21, rect);
    assert_eq!(text.selected(), Some(&b"cd"[..]));
    text.lift_selection();
    assert_eq!(text.selected(), Some(&b"cd"[..]), "the word stays selected");
}

#[test]
fn an_end_dragged_across_the_other_still_selects_the_run() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste(b"abcd");
    let rect = Rect::new(0, 0, 200, 44);
    text.select_all();
    text.press_at(3, rect);
    assert_eq!(text.grab(), Some(Side::Left));
    text.drag_to(3 + 6 * 2, rect);
    assert_eq!(text.selected(), Some(&b"cd"[..]));
    text.lift_selection();
    assert_eq!(text.selected(), Some(&b"cd"[..]), "a drag keeps its run");
    text.press_at(3 + 6 * 4, rect);
    assert_eq!(text.grab(), Some(Side::Right), "the nearest end is grabbed");
    text.drag_to(3 + 6, rect);
    assert_eq!(text.selected(), Some(&b"b"[..]), "the ends swap cleanly");
}

#[test]
fn a_press_with_no_run_places_the_caret_and_typing_inserts_there() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste(b"ac");
    let rect = Rect::new(0, 0, 200, 44);
    text.press_at(3 + 6, rect);
    assert_eq!(text.cursor(), 1);
    assert_eq!(text.mode(), Mode::Typing, "a caret keeps the keys up");
    text.push(b'b');
    assert_eq!(text.as_bytes(), b"abc");
    assert_eq!(text.cursor(), 2);
}

#[test]
fn backspace_after_a_press_removes_the_character_before_the_caret() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste(b"ac");
    text.press_at(3 + 6, Rect::new(0, 0, 200, 44));
    text.edit(Key::Backspace, 0);
    assert_eq!(text.as_bytes(), b"c");
    assert_eq!(text.cursor(), 0);
    assert_eq!(text.mode(), Mode::Typing, "the empty caret went with it");
}

#[test]
fn a_press_on_a_run_collapses_it_to_the_caret_under_the_finger() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste(b"abcdef");
    text.select_all();
    assert_eq!(text.mode(), Mode::Selecting);
    let rect = Rect::new(0, 0, 200, 44);
    text.press_at(3 + 6 * 3, rect);
    assert_eq!(text.cursor(), 3);
    assert_eq!(text.mode(), Mode::Selecting, "the bar stays until the lift");
    text.lift_selection();
    assert_eq!(text.selection(), None);
    assert_eq!(text.mode(), Mode::Typing);
    text.push(b'X');
    assert_eq!(text.as_bytes(), b"abcXdef");
}

#[test]
fn a_caret_lands_on_a_character_boundary() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste("中a".as_bytes());
    let rect = Rect::new(0, 0, 200, 44);
    text.press_at(3 + 2, rect);
    assert_eq!(
        text.cursor(),
        0,
        "inside the first byte would split the hanzi"
    );
    text.press_at(text.x_at(3, rect) - 2, rect);
    assert_eq!(text.cursor(), 3, "past the hanzi is its far edge");
}

#[test]
fn a_wordless_hold_keeps_the_bar_and_its_lift_returns_the_keys() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.caret_at(3, Rect::new(0, 0, 200, 44));
    assert_eq!(text.mode(), Mode::Selecting);
    text.lift_selection();
    assert_eq!(text.mode(), Mode::Typing);
}

#[test]
fn a_repeat_cycle_replaces_the_letter_at_the_caret() {
    let mut text = Text::<FIELD_BYTES>::default();
    text.paste(b"xz");
    text.press_at(3 + 6, Rect::new(0, 0, 200, 44));
    let two = Layer::Abc.face(1);
    text.edit(Key::Char(two), 0);
    text.edit(Key::Char(two), 100);
    assert_eq!(text.as_bytes(), b"xbz", "the cycle kept the tail");
}

#[test]
fn a_field_press_places_the_caret_and_a_drag_selects_from_it() {
    let rect = Rect::new(20, 10, 200, 44);
    let mut field = Field::<FIELD_BYTES>::new(7);
    field.text_mut().paste(b"abcd");
    let x = u16::try_from(field.text().x_at(1, field.value_rect(rect))).expect("a panel x");
    field.handle_event(&GestureIntent::Press {
        id: 0,
        tag: 7,
        value: 0,
        x,
        y: 20,
        rect,
    });
    assert_eq!(field.text().cursor(), 1);
    assert_eq!(field.mode(), Mode::Typing);
    let end = u16::try_from(field.text().x_at(3, field.value_rect(rect))).expect("a panel x");
    field.handle_event(&GestureIntent::Drag {
        id: 0,
        tag: 7,
        x: end,
        y: 20,
        at_ms: 20,
        rect,
    });
    assert_eq!(field.selected(), Some(&b"bc"[..]));
    assert_eq!(field.mode(), Mode::Selecting);
}

#[test]
fn the_keyboard_paints_an_opaque_panel_with_a_top_divider() {
    const W: usize = 320;
    const HGT: usize = 228;
    let mut frame = vec![0u8; W * HGT * 2];
    let mut canvas = Canvas::new(&mut frame, W, HGT, None);
    let theme = Theme::PANEL;
    let sentinel = theme.accent;
    canvas.set_color(Some(sentinel));
    canvas.fill_rect(Rect::new(0, 0, W as i32, HGT as i32));
    let rect = Rect::new(0, 52, W as i32, i32::from(H));
    draw(&mut canvas, rect, Text::<FIELD_BYTES>::default(), &theme);
    let pig = |x: i32, y: i32| {
        let at = (y as usize * W + x as usize) * 2;
        u16::from_be_bytes([frame[at], frame[at + 1]])
    };
    let surface = rgb565(theme.surface.rgb888());
    let outline = rgb565(theme.outline.rgb888());
    let sentinel = rgb565(sentinel.rgb888());
    assert_eq!(pig(rect.x + 2, rect.y + 2), surface, "the panel is paper");
    assert_eq!(pig(rect.x, rect.y), outline, "a divider separates the keys");
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            assert_ne!(
                pig(x, y),
                sentinel,
                "({x}, {y}) let the layer below through"
            );
        }
    }
}

#[test]
fn the_docked_editor_puts_the_field_on_top_of_the_keys() {
    let mut frame = vec![0u8; 320 * 228 * 2];
    let mut canvas = Canvas::new(&mut frame, 320, 228, None);
    let mut ui = Ui::new(&mut canvas, PaintScreen::default());
    ui.add(Editor::new(
        TextField::new(b"name")
            .tag(7)
            .width(306)
            .hint(b"New folder")
            .invalid(true),
        Text::<FIELD_BYTES>::default(),
    ));
    ui.paint(BoxConstraints::tight(320 * PX, 228 * PX));
    let layout = ui.geometry();
    let field = layout.rect(7).expect("the input field");
    let keys = layout.rect(TAG).expect("the keyboard");
    assert_eq!(field.bottom(), keys.y, "the field sits above the keyboard");
    assert_eq!(keys.h, i32::from(H));
    assert_eq!(keys.bottom(), 228);
    assert_eq!(field.y, 8, "the input band keeps its top margin");
    assert!(field.h >= TOUCH_MIN as i32);
}
