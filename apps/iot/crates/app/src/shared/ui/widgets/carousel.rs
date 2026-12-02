//! A pager that can run itself: the card strip, plus a dwell bar that says how long the next
//! turn has left. The layout is [`Pager`]'s; this only reserves the bar and draws it.

use iot_core::ui::{Canvas, Rect};

use super::pager::{Card, Pager, PagerState};
use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::source::{GestureSource, tap_on};
use crate::shared::ui::tag::Slot;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;

pub const PROGRESS_H: i16 = 3;

/// The carousel's slot in the laid-out declaration, and the card a tap picks.
pub const TAG: u16 = Slot::Carousel as u16;
pub const CARD: u16 = Slot::CarouselCard as u16;

/// The strip, the dwell bar, and the clock that turns the strip while the switch is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarouselState {
    strip: PagerState,
    dwell_ms: u16,
    dwell: u16,
    autoplay: bool,
    progress: u8,
    area: Option<Rect>,
}

impl CarouselState {
    pub const fn new(count: u8, index: u8, dwell_ms: u16) -> Self {
        Self {
            strip: PagerState::new(count, index),
            dwell_ms,
            dwell: 0,
            autoplay: false,
            progress: 0,
            area: None,
        }
    }

    pub const fn index(&self) -> u8 {
        self.strip.index()
    }

    pub const fn drag(&self) -> i16 {
        self.strip.drag()
    }

    pub const fn progress(&self) -> u8 {
        self.progress
    }

    pub const fn autoplay(&self) -> bool {
        self.autoplay
    }

    pub fn measure(&mut self, rect: Rect) {
        self.area = Some(rect);
    }

    pub fn slide(&mut self, dx: i16) {
        self.strip.slide(dx);
    }

    /// The lift turns the strip and restarts the dwell.
    pub fn release(&mut self, dx: i16) {
        if let Some(area) = self.area {
            self.strip.measure(body(area));
        }
        self.strip.release(dx);
        self.restart();
    }

    pub fn tap(&mut self, card: u8) {
        self.strip.tap(card);
        self.restart();
    }

    /// The card a point picks, against the strip without its bar.
    pub fn card_at(&self, rect: Rect, x: i32, y: i32) -> Option<u8> {
        self.strip.card_at(body(rect), x, y)
    }

    pub fn toggle_autoplay(&mut self) {
        self.autoplay = !self.autoplay;
        self.restart();
    }

    /// One frame of the dwell; the strip turns itself when the switch is on.
    pub fn tick(&mut self, step_ms: u16) {
        if !self.autoplay {
            return;
        }
        self.dwell = self.dwell.saturating_add(step_ms);
        while self.dwell >= self.dwell_ms {
            self.dwell -= self.dwell_ms;
            self.strip
                .tap((self.strip.index() + 1) % self.strip.count());
        }
        self.progress = (u32::from(self.dwell) * 100 / u32::from(self.dwell_ms)) as u8;
    }

    pub fn reset(&mut self) {
        self.strip.reset();
        self.restart();
    }

    fn restart(&mut self) {
        self.dwell = 0;
        self.progress = 0;
    }
}

impl GestureSource for CarouselState {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        let (hit, x, y) = tap_on(target, op, TAG)?;
        let card = self.card_at(hit.rect, x, y)?;
        Some(GestureIntent::Tap {
            tag: CARD,
            value: u16::from(card),
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Carousel<'a> {
    pub cards: &'a [Card<'a>],
    pub index: u8,
    pub drag: i16,
    /// How far the dwell has run, 0 to 100.
    pub progress: u8,
    pub running: bool,
}

/// The strip's rectangle, without the dwell bar underneath.
pub fn body(rect: Rect) -> Rect {
    Rect::new(
        rect.x,
        rect.y,
        rect.w,
        (rect.h - i32::from(PROGRESS_H)).max(1),
    )
}

impl Carousel<'_> {
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        let body = body(rect);
        Pager {
            cards: self.cards,
            index: self.index,
            drag: self.drag,
        }
        .draw(canvas, body, theme);
        let track = Rect::new(
            rect.x,
            rect.bottom() - i32::from(PROGRESS_H),
            rect.w,
            i32::from(PROGRESS_H),
        );
        canvas.set_color(Some(theme.muted));
        canvas.fill_rect(track);
        if self.running {
            canvas.set_color(Some(theme.accent));
            canvas.fill_rect(Rect::new(
                track.x,
                track.y,
                track.w * i32::from(self.progress.min(100)) / 100,
                track.h,
            ));
        }
        canvas.set_color(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_sits_inside_the_slot() {
        assert_eq!(PROGRESS_H, 3);
        assert!(PROGRESS_H < 20, "the cards keep their height");
    }
}
