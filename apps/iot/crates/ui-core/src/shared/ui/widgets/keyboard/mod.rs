//! The panel's keyboard: the text a field holds, the key grid it is typed on, the multi-tap
//! that fits a whole alphabet into ten keys, and the pinyin composition the same keys feed.

mod field;
mod grid;
mod render;
mod selection;
mod text;
mod typing;

#[cfg(test)]
mod tests;

pub use field::Field;
pub use grid::{COLUMNS, H, KEY_H, KEYS, ROWS, TAG, key_at, key_centre, key_of, resolve};
pub use render::{Editor, Keyboard, draw};
pub use text::{FIELD_BYTES, Mode, Text};
pub(crate) use text::{Pending as TextPending, Shift as TextShift};
