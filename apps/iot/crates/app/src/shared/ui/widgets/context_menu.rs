//! A short menu that stands where the finger pressed, not under a control.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::{LINE, TOUCH_MIN};
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::theme::{CORNER, Theme};
use crate::shared::ui::interaction::input::id;

use super::{overlay, paint};

/// Above the page, below the sheet and dialog.
pub const Z: u8 = 11;
const WIDTH: i32 = 168;
const ROW_H: i32 = TOUCH_MIN as i32;
const PAD: i32 = 3;

#[derive(Clone, Copy, Debug)]
pub struct ContextMenu<'a, const N: usize> {
    items: [&'a [u8]; N],
    open: bool,
    at: (i16, i16),
    tag: u16,
    dismiss: u16,
}

impl<'a, const N: usize> ContextMenu<'a, N> {
    pub const fn new(items: [&'a [u8]; N]) -> Self {
        Self {
            items,
            open: false,
            at: (0, 0),
            tag: 0,
            dismiss: 0,
        }
    }

    pub const fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Where the menu's top-left corner should stand.
    pub const fn at(mut self, x: i16, y: i16) -> Self {
        self.at = (x, y);
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn dismiss(mut self, tag: u16) -> Self {
        self.dismiss = tag;
        self
    }
}

impl<const N: usize> Widget for ContextMenu<'static, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let frame = overlay(ui.viewport());
        if !self.open {
            return ui.node(Style::new().at(frame));
        }
        // The page under the card stays reachable only through this dismiss backdrop.
        ui.node(
            Style::new()
                .at(frame)
                .z_index(Z)
                .tag(self.dismiss)
                .interact(role::CONTEXT_MENU, 0, 0),
        );
        let card = card(frame, self.at.0, self.at.1, N);
        let style = Style::new().at(card).z_index(Z).tag(self.tag).interact(
            role::CONTEXT_MENU,
            self.dismiss,
            N as u16,
        );
        paint(ui, style, move |canvas, rect, theme| {
            self.draw(canvas, rect, theme)
        })
    }
}

/// The row a tap picks; the card's padding and the backdrop answer the dismiss tag.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let GestureEvent::Tap { x, y, .. } = gesture else {
        return None;
    };
    let (x, y) = (i32::from(*x), i32::from(*y));
    let row = item_at(hit.rect, usize::from(hit.interaction.b), x, y);
    Some(GestureIntent::Tap {
        id: id(gesture),
        tag: match row {
            Some(_) => hit.tag,
            None if hit.interaction.b > 0 => hit.interaction.a,
            None => hit.tag,
        },
        value: row.map_or(0, u16::from),
        rect: hit.rect,
    })
}

/// The card's rectangle for `rows` items, clamped inside the frame.
pub fn card(rect: Rect, x: i16, y: i16, rows: usize) -> Rect {
    let w = WIDTH.min(rect.w);
    let h = (ROW_H * 4 + 2 * PAD).min(rect.h);
    let h = (ROW_H * i32::try_from(rows).unwrap_or(0) + 2 * PAD).min(h);
    let left = i32::from(x).clamp(rect.x, rect.right() - w);
    let top = i32::from(y).clamp(rect.y, rect.bottom() - h);
    Rect::new(left, top, w, h)
}

/// The row a point picks; `None` on the padding or the frame.
pub fn item_at(card: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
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
        .filter(|row| usize::from(*row) < count)
}

impl<const N: usize> ContextMenu<'_, N> {
    fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        canvas.set_color(Some(theme.surface));
        canvas.fill_round_rect(rect, CORNER);
        canvas.set_color(Some(theme.muted));
        canvas.stroke_round_rect(rect, CORNER);
        for (index, item) in self.items.iter().enumerate() {
            let row = Rect::new(
                rect.x + PAD,
                rect.y + PAD + index as i32 * ROW_H,
                rect.w - 2 * PAD,
                ROW_H,
            );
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
    use super::super::OVERLAY;
    use super::*;
    use crate::shared::surface::{finish, headless};
    use iot_core::ui::Layout;
    const PANEL: Rect = Rect::new(0, 0, 320, 228);

    fn show() -> Layout {
        let mut ui = headless();
        ui.open(Style::new().width(PANEL.w as i16).height(PANEL.h as i16));
        // A box with only absolute children measures zero and never places them.
        ui.node(Style::new());
        ui.add(
            ContextMenu::new([b"one", b"two", b"three"])
                .open(true)
                .tag(7)
                .dismiss(8)
                .at(40, 30),
        );
        ui.close();
        finish(&mut ui);
        ui.geometry()
    }

    #[test]
    fn the_card_stands_at_the_press_and_stays_inside() {
        let first = card(PANEL, 40, 10, 2);
        assert_eq!((first.x, first.y), (40, 10));
        for point in [(-20, -20), (400, 400)] {
            let clamped = card(PANEL, point.0, point.1, 2);
            assert!(clamped.x >= PANEL.x && clamped.right() <= PANEL.right());
            assert!(clamped.y >= PANEL.y && clamped.bottom() <= PANEL.bottom());
        }
    }

    #[test]
    fn every_row_reads_back() {
        let card = card(PANEL, 10, 10, 3);
        for row in 0..3u8 {
            let y = card.y + PAD + i32::from(row) * ROW_H + ROW_H / 2;
            assert_eq!(item_at(card, 3, card.x + card.w / 2, y), Some(row));
        }
    }

    #[test]
    fn a_tap_picks_the_row_under_it_and_the_rest_dismisses() {
        let card = card(OVERLAY, 40, 30, 3);
        let tap = |x: i32, y: i32| GestureEvent::Tap {
            id: 0,
            x: u16::try_from(x).unwrap(),
            y: u16::try_from(y).unwrap(),
            held_ms: 0,
            at_ms: 0,
        };
        let layout = show();
        let y = card.y + PAD + ROW_H + ROW_H / 2;
        let point = |x: i32, y: i32| layout.hit(x, y).expect("a hit");
        let Some(GestureIntent::Tap { tag, value, .. }) =
            resolve(point(card.x + 4, y), &tap(card.x + 4, y))
        else {
            panic!("a tap on a row answers");
        };
        assert_eq!((tag, value), (7, 1));
        let Some(GestureIntent::Tap { tag, value, .. }) =
            resolve(point(card.x + 2, card.y + 1), &tap(card.x + 2, card.y + 1))
        else {
            panic!("a tap on the padding answers");
        };
        assert_eq!((tag, value), (8, 0), "the padding dismisses");
        let Some(GestureIntent::Tap { tag, .. }) = resolve(point(2, 2), &tap(2, 2)) else {
            panic!("the backdrop answers");
        };
        assert_eq!(tag, 8, "a tap outside the card dismisses");
    }

    #[test]
    fn the_card_is_its_own_hit_box_and_the_backdrop_takes_the_rest() {
        let layout = show();
        let card = card(OVERLAY, 40, 30, 3);
        assert_eq!(layout.rect(7), Some(card));
        assert_eq!(layout.at(2, 2), Some(8));
    }
}
