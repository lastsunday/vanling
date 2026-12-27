//! A selection over UTF-8 bytes: two ends in either order.

/// The visual end a handle holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// One selection: the byte `anchor` where the finger started and `focus` where it is now.
/// The two may be in either order, so the visible run is always `range`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    pub anchor: u16,
    pub focus: u16,
}

impl Selection {
    pub const fn new(anchor: u16, focus: u16) -> Self {
        Self { anchor, focus }
    }

    /// The selected bytes, always the smaller first.
    pub fn range(self) -> (usize, usize) {
        let (anchor, focus) = (usize::from(self.anchor), usize::from(self.focus));
        (anchor.min(focus), anchor.max(focus))
    }

    pub fn start(self) -> usize {
        self.range().0
    }

    pub fn end(self) -> usize {
        self.range().1
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.focus
    }
}

/// The one selection a read-only text block keeps, with the byte word rule the field shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SelectState {
    sel: Option<Selection>,
    grab: Option<Side>,
}

impl SelectState {
    pub const fn new() -> Self {
        Self {
            sel: None,
            grab: None,
        }
    }

    pub const fn selection(&self) -> Option<Selection> {
        self.sel
    }

    pub const fn grab(&self) -> Option<Side> {
        self.grab
    }

    pub fn active(&self) -> bool {
        self.sel.is_some_and(|sel| !sel.is_empty())
    }

    pub fn clear(&mut self) {
        self.sel = None;
        self.grab = None;
    }

    /// The selected bytes, clamped to `bytes`.
    pub fn selected<'a>(&self, bytes: &'a [u8]) -> Option<&'a [u8]> {
        let (start, end) = self.sel?.range();
        (start < end && end <= bytes.len()).then(|| &bytes[start..end])
    }

    /// Selects the word `at` falls inside; an empty word leaves the state alone.
    pub fn select_word(&mut self, bytes: &[u8], at: u16) -> bool {
        let (start, end) = word_at(bytes, usize::from(at));
        if start == end {
            return false;
        }
        self.sel = Some(Selection::new(start, end));
        self.grab = None;
        true
    }

    /// Selects every byte, so the bar can copy the whole block.
    pub fn select_all(&mut self, len: usize) {
        let end = u16::try_from(len).unwrap_or(u16::MAX);
        self.sel = Some(Selection::new(0, end));
        self.grab = None;
    }

    /// A press: it grabs the end `side` names, or starts a fresh collapsed run at `at`.
    pub fn press(&mut self, at: u16, side: Option<Side>) {
        if let Some(side) = side {
            if let Some(sel) = self.sel {
                let (start, end) = sel.range();
                self.sel = Some(Selection::new(start as u16, end as u16));
            }
            self.grab = Some(side);
        } else {
            self.sel = Some(Selection::new(at, at));
            self.grab = None;
        }
    }

    /// Moves the grabbed end, or extends the focus from the press point.
    pub fn drag(&mut self, at: u16) {
        let Some(mut sel) = self.sel else {
            self.sel = Some(Selection::new(at, at));
            return;
        };
        match self.grab {
            Some(Side::Left) => sel.anchor = at,
            Some(Side::Right) => sel.focus = at,
            None => sel.focus = at,
        }
        self.sel = Some(sel);
    }

    /// The lift lets go of a handle, and drops a run the finger never widened.
    pub fn lift(&mut self) {
        self.grab = None;
        if self.sel.is_some_and(Selection::is_empty) {
            self.sel = None;
        }
    }
}

/// The word `at` falls inside, as a byte range: one hanzi or other non-ASCII rune, a run of
/// ASCII letters, digits and `_`, or a single space or symbol.
pub fn word_at(bytes: &[u8], at: usize) -> (u16, u16) {
    let text = core::str::from_utf8(bytes).unwrap_or("");
    let at = at.min(bytes.len());
    let mut start = 0;
    let mut ch = None;
    for (index, rune) in text.char_indices() {
        if at < index + rune.len_utf8() || index == at {
            start = index;
            ch = Some(rune);
            break;
        }
    }
    let Some(rune) = ch else {
        return (at as u16, at as u16);
    };
    let end = start + rune.len_utf8();
    if rune.is_ascii_alphanumeric() || rune == '_' {
        let mut left = start;
        while left > 0 {
            let prev = text[..left].chars().next_back().unwrap_or(' ');
            if prev.is_ascii_alphanumeric() || prev == '_' {
                left -= prev.len_utf8();
            } else {
                break;
            }
        }
        let mut right = end;
        for next in text[end..].chars() {
            if next.is_ascii_alphanumeric() || next == '_' {
                right += next.len_utf8();
            } else {
                break;
            }
        }
        (left as u16, right as u16)
    } else {
        (start as u16, end as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_one_hanzi_a_run_of_letters_or_one_symbol() {
        let bytes = "hi 中,ok_1".as_bytes();
        assert_eq!(word_at(bytes, 0), (0, 2));
        assert_eq!(word_at(bytes, 1), (0, 2));
        assert_eq!(word_at(bytes, 3), (3, 6));
        assert_eq!(word_at(bytes, 6), (6, 7));
        assert_eq!(word_at(bytes, 8), (7, 11));
    }

    #[test]
    fn a_selection_reads_in_either_order() {
        let selection = Selection::new(9, 3);
        assert_eq!(selection.range(), (3, 9));
        assert_eq!(selection.start(), 3);
        assert_eq!(selection.end(), 9);
        assert!(!selection.is_empty());
    }

    #[test]
    fn a_grabbed_end_moves_alone_and_crossing_keeps_the_run() {
        let mut state = SelectState::new();
        state.select_all(6);
        state.press(0, Some(Side::Right));
        state.drag(1);
        assert_eq!(state.selection(), Some(Selection::new(0, 1)));
        state.drag(5);
        assert_eq!(state.selected(b"abcdef"), Some(&b"abcde"[..]));
        state.press(4, Some(Side::Left));
        state.drag(5);
        assert_eq!(
            state.selection(),
            Some(Selection::new(5, 5)),
            "the ends meet"
        );
        state.lift();
        assert_eq!(state.selection(), None, "an empty run drops on the lift");
    }
}
