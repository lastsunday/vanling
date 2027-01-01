use crate::ui::Rect;

use crate::shared::intent::{GestureIntent, Key};
use crate::shared::ui::foundation::selection::Selection;
use crate::shared::ui::interaction::controller::{Controller, EventResult};
use crate::shared::ui::widgets::candidates::{COMPOSE_W, TAG as STRIP_TAG};

use super::grid::{TAG, key_at};
use super::text::{Mode, Text};

/// A text field and the keyboard's focus: the draft it holds and whether the keys own the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field<const N: usize> {
    tag: u16,
    focused: bool,
    text: Text<N>,
    /// Where the value starts inside the box, for a field that draws a mark before it.
    lead: i16,
}

impl<const N: usize> Default for Field<N> {
    fn default() -> Self {
        Self::new(0)
    }
}

impl<const N: usize> Field<N> {
    /// `tag` is the box the field draws itself as; gestures on any other box are ignored.
    pub const fn new(tag: u16) -> Self {
        Self {
            tag,
            focused: false,
            text: Text::new(),
            lead: 0,
        }
    }

    /// How far the value sits from the box's left edge; presses read against the value.
    pub const fn lead(mut self, lead: i16) -> Self {
        self.lead = lead;
        self
    }

    pub const fn focused(&self) -> bool {
        self.focused
    }

    /// Replaces the draft wholesale, for a field a dropdown fills.
    pub fn set(&mut self, bytes: &[u8]) {
        self.text.set(bytes);
    }

    pub const fn text(&self) -> Text<N> {
        self.text
    }

    pub fn text_mut(&mut self) -> &mut Text<N> {
        &mut self.text
    }

    pub fn mode(&self) -> Mode {
        self.text.mode()
    }

    pub fn toggle(&mut self) {
        self.focused = !self.focused;
    }

    pub fn blur(&mut self) {
        self.focused = false;
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Replaces the draft from a browser text commit and leaves the caret at the end.
    pub fn commit(&mut self, bytes: &[u8]) {
        self.text.set(bytes);
        self.focused = true;
    }

    /// A key while the field owns the panel: `Cancel` steps back one level, every other key
    /// edits the draft.
    pub fn key(&mut self, key: Key, at_ms: u32) {
        if key != Key::Cancel {
            self.text.edit(key, at_ms);
        } else if self.text.selection().is_some() {
            self.text.deselect();
        } else if self.text.composing() {
            self.text.end_compose();
        } else {
            self.focused = false;
        }
    }

    pub fn select_all(&mut self) {
        self.text.select_all();
    }

    pub fn deselect(&mut self) {
        self.text.deselect();
    }

    pub fn selected(&self) -> Option<&[u8]> {
        self.text.selected()
    }

    pub fn selection(&self) -> Option<Selection> {
        self.text.selection()
    }

    pub fn cut(&mut self) -> bool {
        self.text.delete_selection()
    }

    pub fn paste(&mut self, bytes: &[u8]) -> bool {
        self.text.paste(bytes)
    }

    /// The key a panel point lands on, on the layer the draft has typed to.
    pub fn key_at(&self, rect: Rect, x: i32, y: i32) -> Option<Key> {
        key_at(rect, x, y, self.text.layer())
    }

    /// The box with its left edge at the value's own origin, so a press reads the byte under
    /// the finger rather than the mark the box drew before it.
    pub(super) fn value_rect(&self, rect: Rect) -> Rect {
        Rect::new(rect.x + i32::from(self.lead), rect.y, rect.w, rect.h)
    }
}

impl<const N: usize> Controller for Field<N> {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        match *intent {
            GestureIntent::Key { tag, key, at_ms } if tag == TAG && self.focused => {
                self.key(key, at_ms)
            }
            // The candidate strip lives outside the field's own box but feeds the same draft.
            GestureIntent::Slide { tag, dx, rect, .. } if tag == STRIP_TAG && self.focused => {
                self.text.set_strip_viewport(rect.w - i32::from(COMPOSE_W));
                self.text.slide(dx);
            }
            GestureIntent::SlideEnd { tag, dx, rect, .. } if tag == STRIP_TAG && self.focused => {
                self.text.set_strip_viewport(rect.w - i32::from(COMPOSE_W));
                self.text.slide_end(dx);
            }
            GestureIntent::Press { tag, x, rect, .. } if tag == self.tag => {
                self.text.press_at(i32::from(x), self.value_rect(rect));
            }
            GestureIntent::Drag { tag, x, rect, .. } if tag == self.tag => {
                self.text.drag_to(i32::from(x), self.value_rect(rect));
            }
            GestureIntent::Hold { tag, x, rect, .. } if tag == self.tag => {
                self.focused = true;
                if self.text.grab().is_some() {
                    // A slow drag of one end: the lift lets the handle go, the run stays.
                    self.text.lift_selection();
                } else if !self.text.select_word(i32::from(x), self.value_rect(rect)) {
                    self.text.caret_at(i32::from(x), self.value_rect(rect));
                }
            }
            GestureIntent::Tap { tag, .. }
                if tag == self.tag && self.text.selection().is_some() =>
            {
                self.text.lift_selection();
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn reset(&mut self) {
        self.blur();
        self.text.deselect();
        self.text.end_compose();
    }
}
