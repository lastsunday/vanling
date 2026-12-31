//! The roles a control can take, set where the widget is declared: a role code and two
//! parameters. The frame is the only list; no page keeps one. Zero is a plain tag: the page
//! reads the tag itself.

/// A box that answers a tap with its own tag.
pub const TAP: u16 = 0;
pub const TABLE: u16 = 1;
pub const TIMELINE: u16 = 2;
pub const TREE: u16 = 3;
pub const CHART: u16 = 4;
/// `a` is the year and `b` the month.
pub const CALENDAR: u16 = 5;
/// `a` is the star count.
pub const RATING: u16 = 6;
/// `a` is the dot count; the answer names the pager's card.
pub const DOTS: u16 = 7;
pub const HEATMAP: u16 = 8;
pub const KEYPAD: u16 = 9;
/// `a` is the keyboard layer.
pub const KEYBOARD: u16 = 10;
/// `a` is the column count.
pub const WHEEL: u16 = 11;
/// A two-axis canvas: the colour picker's square and strip.
pub const POINT: u16 = 12;
/// `a` is the row count; a press starts a reorder drag.
pub const HANDLE: u16 = 13;
/// `a` packs the row count above the dismiss tag; `b` is the anchor y.
pub const MENU: u16 = 14;
/// `a` is the dismiss tag; `b` is 1 for the left edge.
pub const SHEET: u16 = 15;
pub const DIALOG: u16 = 16;
pub const PICKER_DATE: u16 = 17;
/// `a` is the wheel column count.
pub const PICKER_TIME: u16 = 18;
/// `a` is the year and `b` the month.
pub const PICKER_MONTH: u16 = 19;
/// `a` is the card index and `b` the card count.
pub const PAGER: u16 = 20;
/// The same strip, under its dwell bar.
pub const CAROUSEL: u16 = 21;
/// A focused text field: a press places the cursor, a drag extends, a hold selects all.
pub const TEXT: u16 = 22;
/// The pinyin candidate strip: `a` is the first visible cell, `b` the rail's count.
pub const CANDIDATE: u16 = 23;
/// A flat tree table: `a` is the row count. Unlike [`TREE`], the rows are table-height.
pub const TREE_ROW: u16 = 24;
/// A free-standing menu: `a` is the dismiss tag, `b` the row count.
pub const CONTEXT_MENU: u16 = 25;
