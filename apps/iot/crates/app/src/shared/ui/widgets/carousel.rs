//! A pager that can run itself: the card strip, plus a dwell bar that says how long the next
//! turn has left. The layout is [`Pager`]'s; this only reserves the bar and draws it.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use super::pager::{self, Card, Pager, PagerState};
use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::controller::{Controller, EventResult};
use crate::shared::ui::interaction::input::{id, tap};

use super::paint;

/// The card a tap picks, against the strip without its bar.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    tap(gesture, |x, y| {
        pager::page_at(
            body(hit.rect),
            hit.interaction.a as u8,
            hit.interaction.b as u8,
            x,
            y,
        )
    })
    .map(|card| GestureIntent::Tap {
        id: finger,
        tag: CARD,
        value: u16::from(card),
        rect: hit.rect,
    })
}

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
}

impl CarouselState {
    pub const fn new(count: u8, index: u8, dwell_ms: u16) -> Self {
        Self {
            strip: PagerState::new(count, index),
            dwell_ms,
            dwell: 0,
            autoplay: false,
            progress: 0,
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

    /// The finger's travel and the strip's box, both read from the intent.
    pub fn slide(&mut self, dx: i16, rect: Rect) {
        self.strip.slide(dx, body(rect));
    }

    /// The lift turns the strip and restarts the dwell.
    pub fn release(&mut self, dx: i16) {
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

impl Controller for CarouselState {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        match *intent {
            GestureIntent::Tap { tag, value, .. } if tag == CARD => {
                CarouselState::tap(self, u8::try_from(value).unwrap_or(u8::MAX));
            }
            GestureIntent::Slide { tag, dx, rect, .. } if tag == TAG => {
                CarouselState::slide(self, dx, rect);
            }
            GestureIntent::SlideEnd { tag, dx, .. } if tag == TAG => {
                CarouselState::release(self, dx);
            }
            _ => return EventResult::Ignored,
        }
        EventResult::Handled
    }

    fn tick(&mut self, step_ms: u16) {
        CarouselState::tick(self, step_ms);
    }

    fn reset(&mut self) {
        CarouselState::reset(self);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Carousel<'a, const N: usize> {
    cards: [Card<'a>; N],
    index: u8,
    drag: i16,
    /// How far the dwell has run, 0 to 100.
    progress: u8,
    running: bool,
    width: i16,
    height: i16,
}

impl<'a, const N: usize> Carousel<'a, N> {
    pub const fn new(cards: [Card<'a>; N], index: u8, drag: i16) -> Self {
        Self {
            cards,
            index,
            drag,
            progress: 0,
            running: false,
            width: 0,
            height: 0,
        }
    }

    pub const fn progress(mut self, progress: u8) -> Self {
        self.progress = progress;
        self
    }

    pub const fn running(mut self, running: bool) -> Self {
        self.running = running;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn height(mut self, height: i16) -> Self {
        self.height = height;
        self
    }
}

impl<const N: usize> Widget for Carousel<'static, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new()
            .tag(TAG)
            .interact(role::CAROUSEL, u16::from(self.index), N as u16)
            .slide();
        if self.width > 0 {
            style = style.width(self.width);
        }
        if self.height > 0 {
            style = style.height(self.height);
        }
        paint(ui, style, move |canvas, rect, theme| {
            self.draw(canvas, rect, theme);
        })
    }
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

impl<const N: usize> Carousel<'_, N> {
    pub fn draw(self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        let body = body(rect);
        Pager::new(self.cards, self.index, self.drag).draw(canvas, body, theme);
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
