//! A single-sided timeline: a rail, one dot per entry, the time above the words.

use iot_core::drivers::input::GestureEvent;
use iot_core::ui::{Canvas, Hit, NodeId, Rect, Style, Ui, Widget};

use crate::shared::intent::GestureIntent;
use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::tag::Slot;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::input::{id, tap};

use super::paint;

pub const ROW_H: i16 = 40;
pub const RAIL: i16 = 5;
pub const DOT: isize = 3;
pub const TEXT: i16 = 18;

/// The timeline's slot in the laid-out declaration.
pub const TAG: u16 = Slot::Timeline as u16;

#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    pub time: &'a [u8],
    pub text: &'a [u8],
    pub lit: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Timeline<'a, const N: usize> {
    entries: [Entry<'a>; N],
    width: i16,
}

impl<'a, const N: usize> Timeline<'a, N> {
    pub const fn new(entries: [Entry<'a>; N]) -> Self {
        Self { entries, width: 0 }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl<const N: usize> Widget for Timeline<'static, N> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style =
            Style::new()
                .height(height(N))
                .tag(TAG)
                .interact(role::TIMELINE, N as u16, 0);
        if self.width > 0 {
            style = style.width(self.width);
        }
        paint(ui, style, move |canvas, rect, theme| {
            self.draw(canvas, rect, theme);
        })
    }
}

pub const fn height(count: usize) -> i16 {
    ROW_H * count as i16
}

/// The entry a tap asks for, when the frame's role carries the entry count.
pub fn resolve(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let finger = id(gesture);
    tap(gesture, |x, y| {
        row_at(hit.rect, usize::from(hit.interaction.a), x, y)
    })
    .map(|value| GestureIntent::Tap {
        id: finger,
        tag: hit.tag,
        value: u16::from(value),
        rect: hit.rect,
    })
}

/// The entry a panel point picks, on the same pitch the draw uses.
pub fn row_at(rect: Rect, count: usize, x: i32, y: i32) -> Option<u8> {
    if !rect.contains(x, y) {
        return None;
    }
    let row = (y - rect.y) / i32::from(ROW_H);
    (row < count as i32).then_some(row as u8)
}

impl<const N: usize> Timeline<'_, N> {
    pub fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
        if self.entries.is_empty() {
            return;
        }
        let rail = rect.x + i32::from(RAIL);
        let pitch = i32::from(ROW_H);
        let last = rect.y + (self.entries.len() as i32 - 1) * pitch + pitch / 2;
        canvas.set_color(Some(theme.muted));
        canvas.draw_line(
            rail as isize,
            (rect.y + pitch / 2) as isize,
            rail as isize,
            last as isize,
        );
        for (index, entry) in self.entries.iter().enumerate() {
            let top = rect.y + index as i32 * pitch;
            canvas.set_color(Some(if entry.lit { theme.accent } else { theme.muted }));
            canvas.draw_circle(rail as isize, (top + pitch / 2) as isize, DOT);
            canvas.set_color(Some(theme.muted));
            canvas.draw_text(
                entry.time,
                (rect.x + i32::from(TEXT)).max(0) as usize,
                (top + 3).max(0) as usize,
            );
            canvas.set_color(Some(theme.foreground));
            canvas.draw_text(
                entry.text,
                (rect.x + i32::from(TEXT)).max(0) as usize,
                (top + 17).max(0) as usize,
            );
        }
        canvas.set_color(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_entries_fit_the_page() {
        assert_eq!(height(4), 160);
        assert!(height(4) <= 306);
        assert!(i32::from(TEXT) + 5 * 6 <= 300, "a five-digit time fits");
    }
}
