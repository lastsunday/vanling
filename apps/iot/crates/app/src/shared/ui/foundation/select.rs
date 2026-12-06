//! The finger's side of a selection: which byte the press grabbed, how a drag grows the run,
//! and when resting at a region's edge asks for the next line. The page still maps points to
//! bytes and owns the document and scroll; this only remembers the run between events.

use iot_core::ui::Rect;

use crate::shared::ui::foundation::selection::{SelectState, Selection, Side};

/// How near a region's edge a dragged selection starts pulling its content along.
pub const EDGE: i32 = 12;

/// How long the finger rests at the edge before one more line is asked for.
pub const EDGE_MS: u16 = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SelectSession {
    state: SelectState,
    /// The finger landed on the action bar; a drag from there is the bar's, not the text's.
    on_bar: bool,
    /// Where the finger holding a selection is, for the edge pull.
    drag: Option<(i32, i32)>,
    /// Time spent resting at the edge since the last line step.
    edge_ms: u16,
}

impl SelectSession {
    pub const fn new() -> Self {
        Self {
            state: SelectState::new(),
            on_bar: false,
            drag: None,
            edge_ms: 0,
        }
    }

    pub const fn selection(&self) -> Option<Selection> {
        self.state.selection()
    }

    pub const fn grab(&self) -> Option<Side> {
        self.state.grab()
    }

    pub fn active(&self) -> bool {
        self.state.active()
    }

    pub fn clear(&mut self) {
        self.state.clear();
        self.drag = None;
        self.edge_ms = 0;
        self.on_bar = false;
    }

    /// A long press: selects the word `at` lands on, or leaves the last run alone when the
    /// word is empty.
    pub fn begin(&mut self, bytes: &[u8], at: u16) -> bool {
        self.drag = None;
        self.edge_ms = 0;
        self.on_bar = false;
        self.state.select_word(bytes, at)
    }

    pub fn select_word(&mut self, bytes: &[u8], at: u16) -> bool {
        self.state.select_word(bytes, at)
    }

    /// A press inside a live selection: grabs `side`, or starts a fresh collapsed run.
    pub fn press(&mut self, at: u16, side: Option<Side>) {
        self.state.press(at, side);
        self.drag = None;
        self.on_bar = false;
    }

    /// The finger landed on the bar, so the coming drag and lift belong to it.
    pub fn press_bar(&mut self) {
        self.on_bar = true;
        self.drag = None;
        self.edge_ms = 0;
    }

    pub const fn on_bar(&self) -> bool {
        self.on_bar
    }

    pub fn release_bar(&mut self) {
        self.on_bar = false;
    }

    /// Remembers the finger point the edge pull reads; call it with every drag.
    pub fn track(&mut self, x: i32, y: i32) {
        self.drag = Some((x, y));
    }

    /// The tracked finger point, for remapping after an edge step moved the content.
    pub const fn point(&self) -> Option<(i32, i32)> {
        self.drag
    }

    pub fn drag(&mut self, at: u16) {
        self.state.drag(at);
    }

    pub fn lift(&mut self) {
        self.state.lift();
        self.drag = None;
        self.edge_ms = 0;
    }

    pub fn select_all(&mut self, len: usize) {
        self.state.select_all(len);
    }

    pub fn selected<'a>(&self, bytes: &'a [u8]) -> Option<&'a [u8]> {
        self.state.selected(bytes)
    }

    /// One line per [`EDGE_MS`] while the tracked finger rests within [`EDGE`] of `rect`'s top
    /// or bottom. The page applies the step and feeds the new offset back through [`Self::drag`].
    pub fn edge_step(&mut self, rect: Rect, step_ms: u16) -> Option<i8> {
        let (_, y) = self.drag?;
        if self.state.selection().is_none() {
            self.drag = None;
            self.edge_ms = 0;
            return None;
        }
        let dir = if y < rect.y + EDGE {
            -1
        } else if y >= rect.bottom() - EDGE {
            1
        } else {
            self.edge_ms = 0;
            return None;
        };
        self.edge_ms = self.edge_ms.saturating_add(step_ms);
        if self.edge_ms < EDGE_MS {
            return None;
        }
        self.edge_ms -= EDGE_MS;
        Some(i8::try_from(dir).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: Rect = Rect::new(10, 40, 100, 30);

    #[test]
    fn a_word_is_selected_and_a_lift_keeps_a_dragged_run() {
        let mut session = SelectSession::new();
        assert!(session.begin(b"hello world", 7));
        assert_eq!(session.selection().map(Selection::range), Some((6, 11)));
        session.press(6, None);
        session.track(10, 50);
        session.drag(8);
        session.lift();
        assert_eq!(session.selection().map(Selection::range), Some((6, 8)));
    }

    #[test]
    fn the_edge_pull_asks_for_a_line_only_after_the_dwell() {
        let mut session = SelectSession::new();
        session.begin(b"abc", 0);
        session.press(0, None);
        session.drag(2);
        session.track(10, 60);
        assert_eq!(session.edge_step(RECT, EDGE_MS - 1), None);
        assert_eq!(session.edge_step(RECT, 1), Some(1));
        assert_eq!(session.edge_step(RECT, EDGE_MS - 1), None);
        session.track(10, 41);
        assert_eq!(session.edge_step(RECT, EDGE_MS), Some(-1));
    }

    #[test]
    fn the_middle_of_the_region_and_every_lift_stop_the_pull() {
        let mut session = SelectSession::new();
        session.begin(b"abc", 0);
        session.press(0, None);
        session.drag(2);
        session.track(10, 55);
        assert_eq!(session.edge_step(RECT, 10 * EDGE_MS), None);
        session.track(10, 40);
        assert_eq!(session.edge_step(RECT, EDGE_MS), Some(-1));
        session.lift();
        assert_eq!(session.edge_step(RECT, 10 * EDGE_MS), None);
    }

    #[test]
    fn a_press_on_the_bar_owns_the_drag_until_the_lift() {
        let mut session = SelectSession::new();
        session.begin(b"abc", 0);
        session.press_bar();
        assert!(session.on_bar());
        session.release_bar();
        assert!(!session.on_bar());
        session.press(0, None);
        assert!(!session.on_bar(), "a text press clears the bar claim");
    }
}
