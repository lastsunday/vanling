//! The Network page's boxes: the one geometry its drawing and its hit tests both read. The bands
//! are the page's layers in draw order — the header's three rows, the scan list or key grid, the
//! action strip under them, and whatever box is over them.

use iot_core::drivers::network::{LinkPhase, LinkStatus};
use iot_core::geometry::ControlRect;
use iot_core::ui::panel::{CONTENT_BOTTOM, GLYPH, LINE, PANEL_COLUMNS, ROW_PITCH, TOUCH_MIN};
use iot_core::ui::{Canvas, Layout};

use crate::shared::intent::{Key, Layer};
use crate::shared::model::NetworkView;

pub use crate::shared::model::LIST_ROWS;

/// The row below the header's three, where the page's own content starts.
const HEADER_Y: usize = 8;
pub const LIST_TOP: usize = HEADER_Y + 3 * ROW_PITCH;

/// The panel geometry of one screen: width and content height in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    width: usize,
    height: usize,
}

impl Shape {
    /// The physical panel's default shape, used by unit tests and the no-viewport fallback.
    pub const PANEL: Self = Self {
        width: PANEL_COLUMNS,
        height: CONTENT_BOTTOM,
    };

    pub const fn new(width: usize, height: usize) -> Self {
        Self { width, height }
    }

    pub fn from_layout(layout: &Layout) -> Self {
        let viewport = layout.viewport();
        Self::new(viewport.width, viewport.height)
    }

    pub fn from_canvas(canvas: &Canvas<'_>) -> Self {
        Self::new(canvas.width(), canvas.content_bottom())
    }

    pub const fn width(self) -> usize {
        self.width
    }

    pub const fn height(self) -> usize {
        self.height
    }

    // ---- The action strip ---------------------------------------------------------------

    pub const fn toolbar_h() -> usize {
        TOUCH_MIN
    }

    pub const fn toolbar_top(self) -> usize {
        self.height.saturating_sub(Self::toolbar_h())
    }

    pub const fn toolbar_box(self) -> ControlRect {
        ControlRect {
            x: 0,
            y: self.toolbar_top(),
            w: self.width,
            h: Self::toolbar_h(),
        }
    }

    pub const fn toolbar_at(self, y: u16) -> bool {
        let y = y as usize;
        y >= self.toolbar_top() && y < self.height
    }

    pub const fn toolbar_cell(self, cell: ToolbarCell) -> ControlRect {
        let index = match cell {
            ToolbarCell::Left => 0,
            ToolbarCell::Right => 1,
        };
        let slot = self.width / TOOLBAR_CELLS;
        ControlRect {
            x: index * slot + TOOLBAR_GAP / 2,
            y: self.toolbar_top(),
            w: slot.saturating_sub(TOOLBAR_GAP),
            h: Self::toolbar_h(),
        }
    }

    pub const fn toolbar_cell_at(self, x: u16, y: u16) -> Option<ToolbarCell> {
        if !self.toolbar_at(y) {
            return None;
        }
        Some(if (x as usize) < self.width / TOOLBAR_CELLS {
            ToolbarCell::Left
        } else {
            ToolbarCell::Right
        })
    }

    // ---- The scan list ------------------------------------------------------------------

    pub const fn list_row_h(self) -> usize {
        self.toolbar_top().saturating_sub(LIST_TOP) / LIST_ROWS
    }

    pub const fn band_lines_top(self, band: usize) -> usize {
        let row_h = self.list_row_h();
        let leftover = row_h.saturating_sub(ROW_PITCH + LINE);
        LIST_TOP + band * row_h + leftover / 2
    }

    pub fn list_band_at(self, y: u16) -> Option<usize> {
        let y = usize::from(y);
        let row_h = self.list_row_h();
        if row_h == 0 || y < LIST_TOP || y >= self.toolbar_top() {
            return None;
        }
        Some(((y - LIST_TOP) / row_h).min(LIST_ROWS - 1))
    }

    // ---- The key grid -------------------------------------------------------------------

    pub const fn key_w(self) -> usize {
        self.width / COLUMNS
    }

    pub const fn key_h(self) -> usize {
        self.height.saturating_sub(KEYBOARD_TOP) / ROWS
    }

    pub const fn key_box(self, cell: usize) -> Option<ControlRect> {
        if cell >= KEYS {
            return None;
        }
        Some(ControlRect {
            x: (cell % COLUMNS) * self.key_w(),
            y: KEYBOARD_TOP + (cell / COLUMNS) * self.key_h(),
            w: self.key_w(),
            h: self.key_h(),
        })
    }

    fn cell(self, x: usize, y: usize) -> Option<usize> {
        let key_h = self.key_h();
        let key_w = self.key_w();
        if key_w == 0 || x >= self.width || y < KEYBOARD_TOP || y >= self.height || key_h == 0 {
            return None;
        }
        let row = (y - KEYBOARD_TOP) / key_h;
        (row < ROWS).then_some(row * COLUMNS + x / key_w)
    }

    pub fn key_at(self, layer: Layer, x: u16, y: u16) -> Option<Key> {
        key_of(layer, self.cell(usize::from(x), usize::from(y))?)
    }

    // ---- The dialog ---------------------------------------------------------------------

    pub const fn dialog_w(self) -> usize {
        self.width * 4 / 5
    }

    pub const fn dialog_h(self) -> usize {
        self.height / 2 + 4
    }

    pub const fn dialog_x(self) -> usize {
        self.width.saturating_sub(self.dialog_w()) / 2
    }

    pub const fn dialog_top(self) -> usize {
        let span = self.toolbar_top().saturating_sub(LIST_TOP);
        LIST_TOP + span.saturating_sub(self.dialog_h()) / 2
    }

    pub const fn dialog_glyphs(self) -> usize {
        self.dialog_w().saturating_sub(2 * DIALOG_INSET) / GLYPH
    }

    pub const fn dialog_title_top(self) -> usize {
        self.dialog_top() + DIALOG_INSET / 2
    }

    pub const fn dialog_body_top(self) -> usize {
        self.dialog_title_top() + ROW_PITCH
    }

    pub const fn dialog_answer_w(self) -> usize {
        self.dialog_w()
            .saturating_sub(2 * DIALOG_INSET + DIALOG_GAP)
            / 2
    }

    pub const fn dialog_answer_box(self, choice: DialogChoice) -> ControlRect {
        let x = match choice {
            DialogChoice::Keep => self.dialog_x() + DIALOG_INSET,
            DialogChoice::Act => {
                self.dialog_x() + DIALOG_INSET + self.dialog_answer_w() + DIALOG_GAP
            }
        };
        ControlRect {
            x,
            y: self.dialog_top() + self.dialog_h() - DIALOG_INSET - TOUCH_MIN,
            w: self.dialog_answer_w(),
            h: TOUCH_MIN,
        }
    }

    pub fn dialog_choice_at(self, x: u16, y: u16) -> Option<DialogChoice> {
        [DialogChoice::Keep, DialogChoice::Act]
            .into_iter()
            .find(|choice| holds(self.dialog_answer_box(*choice), x, y))
    }
}

// ---- Bands ------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Band {
    Header,
    Content,
    Controls,
    Overlay,
}

impl Band {
    pub const IN_ORDER: [Band; 4] = [Band::Header, Band::Content, Band::Controls, Band::Overlay];

    pub fn hidden(self, draft: NetworkView, link: LinkStatus) -> bool {
        let question = draft.confirm.is_some();
        let boxed = question || link.shows_setup_box() || draft.setup_box_pending();
        let joining = joining(draft, link);
        match self {
            Band::Controls => question || draft.keyboard,
            Band::Content => boxed || joining,
            Band::Overlay => !boxed && !joining,
            Band::Header => false,
        }
    }

    pub fn showing(self, draft: NetworkView, link: LinkStatus) -> bool {
        !self.hidden(draft, link)
    }
}

/// Whether the page is showing the join it handed over: the radio is associating, or the join is
/// still unanswered and the page has not settled into setup meanwhile.
pub fn joining(draft: NetworkView, link: LinkStatus) -> bool {
    !draft.keyboard
        && !link.mode.is_setup()
        && (link.phase == LinkPhase::Connecting || draft.join_wait)
}

pub fn each_band<F: FnMut(Band)>(draft: NetworkView, link: LinkStatus, mut draw: F) {
    for band in Band::IN_ORDER {
        if band.showing(draft, link) {
            draw(band);
        }
    }
}

// ---- The action strip's shared measurements --------------------------------------------

/// The action strip under the list: the page's one control, one touch target tall.
pub const TOOLBAR_H: usize = TOUCH_MIN;

/// Which cell of the action strip a point is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ToolbarCell {
    #[default]
    Left,
    Right,
}

/// How many cells the strip has while it is split: the way back, and the host switch.
pub const TOOLBAR_CELLS: usize = 2;

/// The seam between two cells, taken out of the cells rather than out of the slots, so the
/// slots stay an exact division of the width and only the pixels move.
pub const TOOLBAR_GAP: usize = 8;

// ---- The key grid's shared measurements -------------------------------------------------

/// Keys across and keys down: the digits' own three columns and a column of controls beside
/// them, over a row that ends an entry.
pub const COLUMNS: usize = 4;
pub const ROWS: usize = 4;
/// Keys in all, which is every cell of the grid.
pub const KEYS: usize = COLUMNS * ROWS;
/// Top edge of the keyboard: the row below the three the header keeps.
pub const KEYBOARD_TOP: usize = LIST_TOP;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cell {
    Digit(usize),
    Control(Key),
}

const CELLS: [Cell; KEYS] = [
    Cell::Digit(0),
    Cell::Digit(1),
    Cell::Digit(2),
    Cell::Control(Key::Shift),
    Cell::Digit(3),
    Cell::Digit(4),
    Cell::Digit(5),
    Cell::Control(Key::Layer),
    Cell::Digit(6),
    Cell::Digit(7),
    Cell::Digit(8),
    Cell::Control(Key::Backspace),
    Cell::Control(Key::Cancel),
    Cell::Digit(9),
    Cell::Control(Key::Connect),
    Cell::Control(Key::Reveal),
];

/// The key in the grid's `cell`: a character key's own face or the control the layout table
/// puts there, and nothing past the grid.
pub fn key_of(layer: Layer, cell: usize) -> Option<Key> {
    Some(match *CELLS.get(cell)? {
        Cell::Digit(digit) => Key::Char(layer.face(digit)),
        Cell::Control(key) => key,
    })
}

/// The cell a named control sits in.
pub fn cell_of(key: Key) -> Option<usize> {
    (0..KEYS).find(|cell| matches!(CELLS[*cell], Cell::Control(own) if own == key))
}

/// The cell the `digit`-th character key sits in.
pub fn cell_for_digit(digit: usize) -> Option<usize> {
    (0..KEYS).find(|cell| CELLS[*cell] == Cell::Digit(digit))
}

// ---- The dialog's shared measurements ---------------------------------------------------

/// Which of a confirmation's two answers a tap landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogChoice {
    Keep,
    Act,
}

/// Margin between the box's edge and what it holds, and between its two answers.
pub const DIALOG_INSET: usize = 2 * LINE;
pub const DIALOG_GAP: usize = 2 * LINE / 3;

/// Glyphs the default panel's dialog line holds, for text buffers sized at compile time.
pub const DIALOG_GLYPHS: usize = Shape::PANEL.dialog_glyphs();

fn holds(rect: ControlRect, x: u16, y: u16) -> bool {
    let (x, y) = (usize::from(x), usize::from(y));
    (rect.x..rect.x + rect.w).contains(&x) && (rect.y..rect.y + rect.h).contains(&y)
}

#[cfg(test)]
mod legacy {
    use super::*;

    pub const TOOLBAR_TOP: usize = Shape::PANEL.toolbar_top();
    pub const LIST_ROW_H: usize = Shape::PANEL.list_row_h();
    pub const KEY_W: usize = Shape::PANEL.key_w();
    pub const KEY_H: usize = Shape::PANEL.key_h();
    pub const DIALOG_X: usize = Shape::PANEL.dialog_x();
    pub const DIALOG_TOP: usize = Shape::PANEL.dialog_top();
    pub const DIALOG_ANSWER_W: usize = Shape::PANEL.dialog_answer_w();

    pub fn toolbar_box() -> ControlRect {
        Shape::PANEL.toolbar_box()
    }
    pub fn toolbar_cell(cell: ToolbarCell) -> ControlRect {
        Shape::PANEL.toolbar_cell(cell)
    }
    pub fn toolbar_at(y: u16) -> bool {
        Shape::PANEL.toolbar_at(y)
    }
    pub fn toolbar_cell_at(x: u16, y: u16) -> Option<ToolbarCell> {
        Shape::PANEL.toolbar_cell_at(x, y)
    }
    pub fn band_lines_top(band: usize) -> usize {
        Shape::PANEL.band_lines_top(band)
    }
    pub fn list_band_at(y: u16) -> Option<usize> {
        Shape::PANEL.list_band_at(y)
    }
    pub fn key_box(cell: usize) -> Option<ControlRect> {
        Shape::PANEL.key_box(cell)
    }
    pub fn key_at(layer: Layer, x: u16, y: u16) -> Option<Key> {
        Shape::PANEL.key_at(layer, x, y)
    }
    pub fn dialog_answer_box(choice: DialogChoice) -> ControlRect {
        Shape::PANEL.dialog_answer_box(choice)
    }
    pub fn dialog_choice_at(x: u16, y: u16) -> Option<DialogChoice> {
        Shape::PANEL.dialog_choice_at(x, y)
    }
}

#[cfg(test)]
pub(crate) use legacy::*;

#[cfg(test)]
mod tests;
