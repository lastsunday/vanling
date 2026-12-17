use iot_core::ui::Rect;

use crate::shared::ui::foundation::selection::{Selection, Side, word_at};
use crate::shared::ui::foundation::theme::FIELD_PAD;

use super::text::Text;

/// How near a selection's end a press grabs it.
const GRAB: i32 = 12;

impl<const N: usize> Text<N> {
    pub fn select_all(&mut self) {
        if self.len == 0 {
            return;
        }
        self.compose_len = 0;
        self.end();
        self.sel = Some(Selection {
            anchor: 0,
            focus: self.len as u16,
        });
        self.cursor = self.len;
        self.grab = None;
        self.caret_bar = false;
    }

    pub fn deselect(&mut self) {
        self.sel = None;
        self.grab = None;
        self.caret_bar = false;
    }

    pub fn selected(&self) -> Option<&[u8]> {
        let (start, end) = self.sel?.range();
        if start >= end {
            return None;
        }
        let len = self.len();
        Some(&self.octets[start.min(len)..end.min(len)])
    }

    /// A press on the value: within reach of a run's end it grabs that end, otherwise it
    /// places the caret at `x`. A tap's caret keeps the keyboard; collapsing a run keeps the
    /// bar until the lift.
    pub fn press_at(&mut self, x: i32, rect: Rect) {
        let at = self.offset_at(x, rect);
        let Some(sel) = self.sel else {
            self.place_caret(at, false);
            return;
        };
        let (start, end) = sel.range();
        let left = self.x_at(start, rect);
        let right = self.x_at(end, rect);
        let (dl, dr) = ((x - left).abs(), (x - right).abs());
        if start < end && dl.min(dr) <= GRAB {
            self.grab = Some(if dl <= dr { Side::Left } else { Side::Right });
        } else {
            self.place_caret(at, start < end || self.caret_bar);
        }
    }

    /// Moves the grabbed end, or extends the selection from the press point.
    pub fn drag_to(&mut self, x: i32, rect: Rect) {
        let Some(mut sel) = self.sel else {
            return;
        };
        let at = self.offset_at(x, rect);
        match self.grab {
            Some(Side::Left) => sel.anchor = at,
            Some(Side::Right) => sel.focus = at,
            None => sel.focus = at,
        }
        self.sel = Some(sel);
        self.cursor = at as u8;
        self.caret_bar = false;
    }

    /// Selects the word under `x`: one hanzi, a run of ASCII word characters, or one symbol.
    /// `false` when the point holds no word, so the caller can place a caret instead.
    pub fn select_word(&mut self, x: i32, rect: Rect) -> bool {
        let at = self.offset_at(x, rect);
        let (start, end) = word_at(self.as_bytes(), usize::from(at));
        if start == end {
            return false;
        }
        self.compose_len = 0;
        self.end();
        self.sel = Some(Selection::new(start, end));
        self.cursor = end as u8;
        self.grab = None;
        self.caret_bar = false;
        true
    }

    /// Collapses the selection to the point `x` lands on, so the bar still offers Paste on an
    /// empty or wordless field.
    pub fn caret_at(&mut self, x: i32, rect: Rect) {
        self.place_caret(self.offset_at(x, rect), true);
    }

    fn place_caret(&mut self, at: u16, bar: bool) {
        self.compose_len = 0;
        self.end();
        self.sel = Some(Selection::new(at, at));
        self.cursor = at as u8;
        self.grab = None;
        self.caret_bar = bar;
    }

    /// The lift of a selection press: a grabbed end is let go, a collapsed tap drops the
    /// selection, and a drag's run stays.
    pub fn lift_selection(&mut self) {
        if self.grab.is_some() {
            self.grab = None;
        } else if self.sel.is_some_and(Selection::is_empty) {
            self.sel = None;
            self.caret_bar = false;
        }
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some(sel) = self.sel else {
            return false;
        };
        let (start, end) = sel.range();
        self.remove(start, end);
        self.sel = None;
        self.grab = None;
        self.caret_bar = false;
        true
    }

    /// How many of `bytes` fit when they replace the selection, or go in at the cursor, ending
    /// on a character boundary. A clipboard longer than the field is cut, not refused: a copied
    /// paragraph still gives its head to a short field.
    pub fn fitting(&self, bytes: &[u8]) -> usize {
        let freed = self.selected().map_or(0, <[u8]>::len);
        let free = N.saturating_sub(self.len() - freed);
        let mut take = 0;
        for (at, ch) in core::str::from_utf8(bytes).unwrap_or("").char_indices() {
            if at + ch.len_utf8() > free {
                break;
            }
            take = at + ch.len_utf8();
        }
        take
    }

    /// Whether any of `bytes` fits when it replaces the selection, or goes in at the cursor.
    pub fn room_for(&self, bytes: &[u8]) -> bool {
        self.fitting(bytes) > 0
    }

    /// Replaces the selection, or inserts at the cursor, with the longest prefix that fits. An
    /// empty value or one whose first character does not fit is a no-op.
    pub fn paste(&mut self, bytes: &[u8]) -> bool {
        let take = self.fitting(bytes);
        if take == 0 {
            return false;
        }
        let (start, end) = self
            .sel
            .map(Selection::range)
            .unwrap_or((usize::from(self.cursor), usize::from(self.cursor)));
        self.remove(start, end);
        self.sel = None;
        self.caret_bar = false;
        self.insert_at(start, &bytes[..take])
    }

    fn offset_at(&self, x: i32, rect: Rect) -> u16 {
        let mut pen = rect.x + i32::from(FIELD_PAD);
        if x <= pen {
            return 0;
        }
        let face = iot_core::ui::font::Face::new();
        let mut at = 0usize;
        for ch in core::str::from_utf8(self.as_bytes()).unwrap_or("").chars() {
            let advance = face.advance(ch) as i32;
            if x < pen + advance / 2 {
                break;
            }
            pen += advance;
            at += ch.len_utf8();
        }
        at as u16
    }

    /// The panel x a byte offset sits at, for placing and grabbing a selection's ends.
    pub(super) fn x_at(&self, offset: usize, rect: Rect) -> i32 {
        let bytes = self.as_bytes();
        let offset = offset.min(bytes.len());
        let mut pen = rect.x + i32::from(FIELD_PAD);
        let face = iot_core::ui::font::Face::new();
        for ch in core::str::from_utf8(&bytes[..offset]).unwrap_or("").chars() {
            pen += face.advance(ch) as i32;
        }
        pen
    }
}
