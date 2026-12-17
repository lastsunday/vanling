use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Hit, Rect};

use crate::shared::intent::{GestureIntent, Key, Layer};
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::interaction::input::{at_ms, tap};

/// Keys across and down; the grid's shape is also its hit test.
pub const COLUMNS: usize = 4;
pub const ROWS: usize = 4;
pub const KEYS: usize = COLUMNS * ROWS;

/// One key's height: four rows plus a field fit the page body.
pub const KEY_H: i32 = TOUCH_MIN as i32;
pub const H: i16 = (KEY_H * ROWS as i32) as i16;

/// The keyboard's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Keyboard as u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Digit(usize),
    Literal(u8),
    Control(Key),
}

const CELLS: [Cell; KEYS] = [
    Cell::Digit(0),
    Cell::Digit(1),
    Cell::Digit(2),
    Cell::Control(Key::Backspace),
    Cell::Digit(3),
    Cell::Digit(4),
    Cell::Digit(5),
    Cell::Control(Key::Layer),
    Cell::Digit(6),
    Cell::Digit(7),
    Cell::Digit(8),
    Cell::Control(Key::Shift),
    Cell::Literal(b' '),
    Cell::Digit(9),
    Cell::Control(Key::Cancel),
    Cell::Control(Key::Ime),
];

/// The key in the grid's `cell`, if the cell holds one.
pub fn key_of(layer: Layer, cell: usize) -> Option<Key> {
    Some(match *CELLS.get(cell)? {
        Cell::Digit(digit) => Key::Char(layer.face(digit)),
        Cell::Literal(byte) => Key::Char(byte),
        Cell::Control(key) => key,
    })
}

/// The key a tap asks for, on the layer the frame's role carries.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let layer = Layer::from_code(hit.interaction.a);
    match gesture {
        GestureEvent::LongPress { x, y, .. } => {
            let cell = cell_at(hit.rect, i32::from(*x), i32::from(*y))?;
            (key_of(layer, cell) == Some(Key::Ime)).then_some(GestureIntent::Key {
                tag: TAG,
                key: Key::Script,
                at_ms: 0,
            })
        }
        _ => tap(gesture, |x, y| key_at(hit.rect, x, y, layer)).map(|key| GestureIntent::Key {
            tag: TAG,
            key,
            at_ms: at_ms(gesture),
        }),
    }
}

pub fn key_at(rect: Rect, x: i32, y: i32, layer: Layer) -> Option<Key> {
    key_of(layer, cell_at(rect, x, y)?)
}

fn cell_at(rect: Rect, x: i32, y: i32) -> Option<usize> {
    if !rect.contains(x, y) {
        return None;
    }
    let column = usize::try_from((x - rect.x) / key_width(rect)).ok()?;
    let row = usize::try_from((y - rect.y) / KEY_H).ok()?;
    (column < COLUMNS && row < ROWS).then_some(row * COLUMNS + column)
}

pub(super) fn key_width(rect: Rect) -> i32 {
    (rect.w / COLUMNS as i32).max(1)
}

/// The middle of the grid's `cell`, for a test that has to tap one.
pub fn key_centre(rect: Rect, cell: usize) -> (u16, u16) {
    let column = cell % COLUMNS;
    let row = cell / COLUMNS;
    (
        u16::try_from(rect.x + column as i32 * key_width(rect) + key_width(rect) / 2).unwrap_or(0),
        u16::try_from(rect.y + row as i32 * KEY_H + KEY_H / 2).unwrap_or(0),
    )
}
