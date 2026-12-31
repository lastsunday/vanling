//! A short list of verbs that hangs under its anchor; the page decides where and why.

use crate::drivers::input::GestureEvent;
use crate::ui::panel::{LINE, TOUCH_MIN};
use crate::ui::{Canvas, Hit, NodeId, Rect, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::theme::{CORNER, Theme};
use crate::shared::ui::interaction::input::{id, tap as read_tap};

use super::{layer, paint};

/// The layer's z order: the menu sits over the page but under the sheet and dialog.
pub const Z: u8 = 10;

const WIDTH: i32 = 200;
const ROW_H: i32 = TOUCH_MIN as i32;
const PAD: i32 = 3;
const DEFAULT_ROWS: usize = 3;

/// The row count rides above the dismiss tag in the layer's `a` parameter.
const ROWS_SHIFT: u16 = 12;
const TAG_MASK: u16 = (1 << ROWS_SHIFT) - 1;

/// A picked item, as the intent's `tag`; the row travels in `value`.
pub const ITEM: u16 = 120;

#[derive(Clone, Copy, Debug)]
pub struct PopupMenu<'a, const N: usize> {
    items: [&'a [u8]; N],
    selected: u8,
    open: bool,
    anchor: i16,
    tag: u16,
    dismiss: u16,
}

impl<'a, const N: usize> PopupMenu<'a, N> {
    pub const fn new(items: [&'a [u8]; N], selected: u8) -> Self {
        Self {
            items,
            selected,
            open: false,
            anchor: 0,
            tag: 0,
            dismiss: 0,
        }
    }

    pub const fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub const fn anchor(mut self, anchor: i16) -> Self {
        self.anchor = anchor;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    /// The tag a point outside the card answers, so the page can close the menu.
    pub const fn dismiss(mut self, tag: u16) -> Self {
        self.dismiss = tag;
        self
    }
}

impl<const N: usize> Widget for PopupMenu<'static, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let style = layer(
            ui,
            self.open,
            Z,
            self.tag,
            role::MENU,
            self.dismiss | ((N as u16) << ROWS_SHIFT),
            self.anchor as u16,
        );
        paint(ui, style, move |canvas, rect, theme| {
            if self.open {
                self.draw(canvas, rect, self.anchor, theme);
            }
        })
    }
}

/// The item a tap asks for, or the dismiss tag when it lands outside the card.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    read_tap(gesture, |x, y| {
        let rows = usize::from(hit.interaction.a >> ROWS_SHIFT);
        let dismiss = hit.interaction.a & TAG_MASK;
        let card = card_rows(hit.rect, hit.interaction.b as i16, rows);
        Some(tap_rows(card, x, y, rows).unwrap_or((dismiss, 0)))
    })
    .map(|(tag, value)| GestureIntent::Tap {
        id: finger,
        tag,
        value,
        rect: hit.rect,
    })
}

/// The card's rectangle for `rows` items, hung from `anchor` and clamped inside `rect`.
pub fn card_rows(rect: Rect, anchor: i16, rows: usize) -> Rect {
    let w = WIDTH.min((rect.w - 2 * PAD).max(0));
    let h = (ROW_H * i32::try_from(rows).unwrap_or(0) + 2 * PAD).min(rect.h);
    let top = i32::from(anchor).clamp(rect.y, rect.bottom() - h);
    Rect::new(rect.x + (rect.w - w) / 2, top, w, h)
}

/// The default three-row card, kept for callers that only need the Data menu geometry.
pub fn card(rect: Rect, anchor: i16) -> Rect {
    card_rows(rect, anchor, DEFAULT_ROWS)
}

/// The row a point picks from an explicit row count, or `None` on the frame or the padding.
pub fn item_at_rows(card: Rect, x: i32, y: i32, rows: usize) -> Option<u8> {
    let inner = Rect::new(
        card.x + PAD,
        card.y + PAD,
        card.w - 2 * PAD,
        card.h - 2 * PAD,
    );
    if !inner.contains(x, y) {
        return None;
    }
    u8::try_from((y - inner.y) / ROW_H)
        .ok()
        .filter(|row| usize::from(*row) < rows)
}

/// The item a point picks in the default three-row menu.
pub fn item_at(card: Rect, x: i32, y: i32) -> Option<u8> {
    item_at_rows(card, x, y, DEFAULT_ROWS)
}

/// The item a tap asks for in a menu with `rows` entries, as the intent's `(tag, value)`.
pub fn tap_rows(card: Rect, x: i32, y: i32, rows: usize) -> Option<(u16, u16)> {
    item_at_rows(card, x, y, rows).map(|row| (ITEM, u16::from(row)))
}

/// The item a tap asks for in the default three-row menu.
pub fn tap(card: Rect, x: i32, y: i32) -> Option<(u16, u16)> {
    tap_rows(card, x, y, DEFAULT_ROWS)
}

impl<const N: usize> PopupMenu<'_, N> {
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, anchor: i16, theme: &Theme) {
        canvas.set_color(Some(theme.ground));
        canvas.fill_rect(rect);
        let card = card_rows(rect, anchor, N);
        canvas.set_color(Some(theme.surface));
        canvas.fill_round_rect(card, CORNER);
        canvas.set_color(Some(theme.muted));
        canvas.stroke_round_rect(card, CORNER);
        for (index, item) in self.items.iter().enumerate() {
            let row = Rect::new(
                card.x + PAD,
                card.y + PAD + index as i32 * ROW_H,
                card.w - 2 * PAD,
                ROW_H,
            );
            if index == usize::from(self.selected) {
                canvas.set_color(Some(theme.selection));
                canvas.fill_rect(row);
            }
            canvas.set_color(Some(theme.foreground));
            canvas.push_clip(row);
            canvas.draw_text(
                item,
                (row.x + PAD).max(0) as usize,
                (row.y + (ROW_H - LINE as i32) / 2).max(0) as usize,
            );
            canvas.pop_clip();
        }
        canvas.set_color(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: Rect = Rect::new(0, 0, 320, 228);

    #[test]
    fn the_card_hangs_from_the_anchor_and_every_row_reads_back() {
        let card = card(PANEL, 40);
        assert_eq!(card.y, 40);
        for row in 0..DEFAULT_ROWS as u8 {
            let y = card.y + PAD + i32::from(row) * ROW_H + ROW_H / 2;
            assert_eq!(item_at(card, card.x + card.w / 2, y), Some(row));
        }
        assert_eq!(item_at(card, card.x + 1, card.y + 1), None);
    }

    #[test]
    fn the_card_stays_inside_the_panel_whatever_the_anchor() {
        for anchor in [-40i16, 0, 100, 400] {
            let card = card(PANEL, anchor);
            assert!(card.y >= PANEL.y, "{anchor}");
            assert!(card.bottom() <= PANEL.bottom(), "{anchor}");
        }
    }

    #[test]
    fn a_five_row_card_fits_the_content_area_and_reads_every_row() {
        let card = card_rows(PANEL, 20, 5);
        assert!(card.y >= PANEL.y);
        assert!(card.bottom() <= PANEL.bottom());
        for row in 0..5u8 {
            let y = card.y + PAD + i32::from(row) * ROW_H + ROW_H / 2;
            assert_eq!(item_at_rows(card, card.x + card.w / 2, y, 5), Some(row));
        }
        assert_eq!(
            item_at_rows(card, card.x + card.w / 2, card.y + card.h - 1, 5),
            None
        );
    }
}
