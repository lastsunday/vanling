//! A modal question on a scrim: title, one line of body, two answers.
//!
//! Drawing and hit testing share [`card`], so the button a finger lands on is the one drawn.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::panel::{LINE, MARGIN, PANEL_COLUMNS, TOUCH_MIN};
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{id, tap as read_tap};

use super::{layer, paint};

/// The layer's z order: the topmost modal.
pub const Z: u8 = 30;

const CARD_W: i32 = PANEL_COLUMNS as i32 * 3 / 4;

const _: () = assert!(CARD_W == 240);
const ACTION_H: i32 = TOUCH_MIN as i32;
const TITLE_TOP: i32 = LINE as i32;
const BODY_TOP: i32 = TITLE_TOP + LINE as i32 + MARGIN as i32;
const CARD_H: i32 = ACTION_H + BODY_TOP + LINE as i32 + MARGIN as i32;

/// The dialog's answers, as the intent's `tag`.
pub const OK: u16 = 90;
pub const CANCEL: u16 = 91;

#[derive(Clone, Copy, Debug)]
pub struct Dialog<'a> {
    title: &'a [u8],
    body: &'a [u8],
    ok: &'a [u8],
    cancel: &'a [u8],
    open: bool,
    tag: u16,
}

impl<'a> Dialog<'a> {
    pub const fn new(title: &'a [u8], body: &'a [u8], ok: &'a [u8], cancel: &'a [u8]) -> Self {
        Self {
            title,
            body,
            ok,
            cancel,
            open: false,
            tag: 0,
        }
    }

    pub const fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Dialog<'static> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let style = layer(self.open, Z, self.tag, role::DIALOG, 0, 0);
        paint(ui, style, move |canvas, rect, theme| {
            if self.open {
                self.draw(canvas, rect, theme);
            }
        })
    }
}

/// The answer a tap asks for, by its own tag.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    read_tap(gesture, |x, y| Some(tap(hit.rect, x, y))).map(|(tag, value)| GestureIntent::Tap {
        id: finger,
        tag,
        value,
        rect: hit.rect,
    })
}

/// The card's rectangle inside `rect`, clamped to what the panel has.
pub fn card(rect: Rect) -> Rect {
    let w = CARD_W.min(rect.w);
    let h = CARD_H.min(rect.h);
    Rect::new(rect.x + (rect.w - w) / 2, rect.y + (rect.h - h) / 2, w, h)
}

impl Dialog<'_> {
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        canvas.set_color(Some(theme.ground));
        canvas.fill_rect(rect);
        let card = card(rect);
        canvas.set_color(Some(theme.surface));
        canvas.fill_round_rect(card, 4);
        canvas.set_color(Some(theme.muted));
        canvas.stroke_round_rect(card, 4);
        canvas.push_clip(card);
        let width = canvas.measure(self.title) as i32;
        canvas.set_color(Some(theme.foreground));
        canvas.draw_text(
            self.title,
            (card.x + (card.w - width) / 2).max(0) as usize,
            (card.y + TITLE_TOP).max(0) as usize,
        );
        let width = canvas.measure(self.body) as i32;
        canvas.set_color(Some(theme.muted));
        canvas.draw_text(
            self.body,
            (card.x + (card.w - width) / 2).max(0) as usize,
            (card.y + BODY_TOP).max(0) as usize,
        );
        canvas.pop_clip();
        canvas.set_color(Some(theme.muted));
        canvas.draw_line(
            card.x as isize,
            (card.bottom() - ACTION_H) as isize,
            card.right() as isize,
            (card.bottom() - ACTION_H) as isize,
        );
        let half = card.w / 2;
        self.label(
            canvas,
            Rect::new(card.x, card.bottom() - ACTION_H, half, ACTION_H),
            self.cancel,
            theme,
            false,
        );
        self.label(
            canvas,
            Rect::new(
                card.x + half,
                card.bottom() - ACTION_H,
                card.w - half,
                ACTION_H,
            ),
            self.ok,
            theme,
            true,
        );
        canvas.set_color(None);
    }

    fn label(&self, canvas: &mut Canvas<'_>, rect: Rect, run: &[u8], theme: &Theme, accent: bool) {
        let width = canvas.measure(run) as i32;
        canvas.push_clip(rect);
        canvas.set_color(Some(if accent { theme.accent } else { theme.muted }));
        canvas.draw_text(
            run,
            (rect.x + (rect.w - width) / 2).max(0) as usize,
            (rect.y + (rect.h - LINE as i32) / 2).max(0) as usize,
        );
        canvas.pop_clip();
    }
}

/// The answer a point picks: `Some(true)` for OK, `Some(false)` for cancel, `None` elsewhere.
pub fn action_at(rect: Rect, x: i32, y: i32) -> Option<bool> {
    let card = card(rect);
    let row = Rect::new(card.x, card.bottom() - ACTION_H, card.w, ACTION_H);
    if !row.contains(x, y) {
        return None;
    }
    Some(x >= card.x + card.w / 2)
}

/// The answer a tap asks for, as the intent's `(tag, value)`; the scrim cancels.
pub fn tap(rect: Rect, x: i32, y: i32) -> (u16, u16) {
    let tag = if action_at(rect, x, y) == Some(true) {
        OK
    } else {
        CANCEL
    };
    (tag, 0)
}
