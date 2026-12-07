//! Small gauges: a compass, signal bars, a battery, and a level meter.

use iot_core::ui::{NodeId, Rect, Style, Ui, Widget};

use super::charts::point;
use super::paint;

/// A heading dial: the needle points at `heading` degrees clockwise from north.
#[derive(Clone, Copy, Debug)]
pub struct Compass {
    heading: u16,
    size: i16,
    tag: u16,
}

impl Compass {
    pub const fn new(heading: u16) -> Self {
        Self {
            heading: heading % 360,
            size: 64,
            tag: 0,
        }
    }

    pub const fn size(mut self, size: i16) -> Self {
        self.size = size;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Compass {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().size(self.size, self.size);
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        paint(ui, style, move |canvas, rect, theme| {
            let radius = rect.w.min(rect.h) / 2 - 1;
            if radius <= 0 {
                return;
            }
            let (cx, cy) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
            canvas.set_color(Some(theme.muted));
            canvas.draw_circle(cx as isize, cy as isize, radius as isize);
            for tick in [0, 90, 180, 270] {
                let (dx, dy) = point(radius, tick + 90);
                canvas.draw_line(
                    (cx + dx * 3 / 4) as isize,
                    (cy + dy * 3 / 4) as isize,
                    (cx + dx) as isize,
                    (cy + dy) as isize,
                );
            }
            let heading = i32::from(self.heading);
            let (dx, dy) = point(radius - 2, heading + 90);
            canvas.set_color(Some(theme.accent));
            canvas.draw_line(
                cx as isize,
                cy as isize,
                (cx + dx) as isize,
                (cy + dy) as isize,
            );
            canvas.set_color(Some(theme.foreground));
            canvas.draw_circle(cx as isize, cy as isize, 1);
            canvas.set_color(None);
        })
    }
}

/// A fixed count of bars with the first `level` lit.
#[derive(Clone, Copy, Debug)]
pub struct SignalBars {
    level: u8,
    bars: u8,
    width: i16,
    height: i16,
}

impl SignalBars {
    pub const fn new(level: u8, bars: u8) -> Self {
        Self {
            level,
            bars,
            width: 40,
            height: 20,
        }
    }

    pub const fn size(mut self, width: i16, height: i16) -> Self {
        self.width = width;
        self.height = height;
        self
    }
}

impl Widget for SignalBars {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        paint(
            ui,
            Style::new().size(self.width, self.height),
            move |canvas, rect, theme| {
                let bars = self.bars.max(1) as i32;
                let slot = (rect.w / bars).max(1);
                let gap = 2.min(slot / 2);
                for index in 0..bars {
                    let height = (rect.h - 1) * (index + 1) / bars;
                    let left = rect.x + index * slot;
                    canvas.set_color(Some(if index < i32::from(self.level) {
                        theme.accent
                    } else {
                        theme.muted
                    }));
                    canvas.fill_rect(Rect::new(
                        left,
                        rect.bottom() - height,
                        (slot - gap).max(1),
                        height,
                    ));
                }
                canvas.set_color(None);
            },
        )
    }
}

/// A battery body with a percentage fill and an optional bolt while charging.
#[derive(Clone, Copy, Debug)]
pub struct BatteryIndicator {
    percent: u8,
    charging: bool,
    width: i16,
    height: i16,
}

impl BatteryIndicator {
    pub const fn new(percent: u8) -> Self {
        Self {
            percent: if percent < 100 { percent } else { 100 },
            charging: false,
            width: 40,
            height: 20,
        }
    }

    pub const fn charging(mut self, charging: bool) -> Self {
        self.charging = charging;
        self
    }

    pub const fn size(mut self, width: i16, height: i16) -> Self {
        self.width = width;
        self.height = height;
        self
    }
}

impl Widget for BatteryIndicator {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        paint(
            ui,
            Style::new().size(self.width, self.height),
            move |canvas, rect, theme| {
                let nub = (rect.w / 12).max(2);
                let body = Rect::new(rect.x, rect.y, rect.w - nub - 1, rect.h);
                canvas.set_color(Some(theme.muted));
                canvas.stroke_rect(body);
                canvas.fill_rect(Rect::new(
                    body.right() + 1,
                    rect.y + rect.h / 3,
                    nub,
                    rect.h / 3,
                ));
                let inset = 2;
                let fill = (body.w - 2 * inset) * i32::from(self.percent) / 100;
                canvas.set_color(Some(if self.percent <= 20 {
                    theme.danger
                } else {
                    theme.success
                }));
                canvas.fill_rect(Rect::new(
                    body.x + inset,
                    body.y + inset,
                    fill.max(0),
                    body.h - 2 * inset,
                ));
                if self.charging {
                    canvas.set_color(Some(theme.warning));
                    let (cx, cy) = (body.x + body.w / 2, body.y + body.h / 2);
                    canvas.fill_rect(Rect::new(cx - 1, cy - 3, 2, 6));
                    canvas.fill_rect(Rect::new(cx - 3, cy, 6, 2));
                }
                canvas.set_color(None);
            },
        )
    }
}

/// A horizontal meter: the lit run grows from the left in green, then amber, then red.
#[derive(Clone, Copy, Debug)]
pub struct AudioLevel {
    level: u8,
    width: i16,
    height: i16,
}

impl AudioLevel {
    pub const fn new(level: u8) -> Self {
        Self {
            level: if level < 100 { level } else { 100 },
            width: 80,
            height: 8,
        }
    }

    pub const fn size(mut self, width: i16, height: i16) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }
}

impl Widget for AudioLevel {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        paint(
            ui,
            Style::new().size(self.width, self.height),
            move |canvas, rect, theme| {
                canvas.set_color(Some(theme.muted));
                canvas.fill_rect(Rect::new(rect.x, rect.y + rect.h / 2, rect.w, 1));
                let segments = (rect.w / 4).max(1);
                let lit = segments * i32::from(self.level) / 100;
                canvas.set_color(Some(if self.level > 85 {
                    theme.danger
                } else if self.level > 65 {
                    theme.warning
                } else {
                    theme.success
                }));
                canvas.fill_rect(Rect::new(rect.x, rect.y, 4 * lit, rect.h));
                canvas.set_color(None);
            },
        )
    }
}

/// An analog clock face at a static time.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    hour: u8,
    minute: u8,
    second: u8,
    size: i16,
    tag: u16,
}

impl Clock {
    pub const fn new(hour: u8, minute: u8, second: u8) -> Self {
        Self {
            hour: hour % 24,
            minute: minute % 60,
            second: second % 60,
            size: 64,
            tag: 0,
        }
    }

    pub const fn size(mut self, size: i16) -> Self {
        self.size = size;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Clock {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new().size(self.size, self.size);
        if self.tag != 0 {
            style = style.tag(self.tag);
        }
        paint(ui, style, move |canvas, rect, theme| {
            let radius = rect.w.min(rect.h) / 2 - 1;
            if radius <= 0 {
                return;
            }
            let (cx, cy) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
            canvas.set_color(Some(theme.muted));
            canvas.draw_circle(cx as isize, cy as isize, radius as isize);
            let hour = i32::from(self.hour % 12) * 30 + i32::from(self.minute) / 2;
            let minute = i32::from(self.minute) * 6;
            let second = i32::from(self.second) * 6;
            for (degrees, length, color) in [
                (hour, radius * 2 / 5, theme.foreground),
                (minute, radius * 3 / 5, theme.foreground),
                (second, radius * 4 / 5, theme.accent),
            ] {
                let (dx, dy) = point(length, degrees + 90);
                canvas.set_color(Some(color));
                canvas.draw_line(
                    cx as isize,
                    cy as isize,
                    (cx + dx) as isize,
                    (cy + dy) as isize,
                );
            }
            canvas.set_color(Some(theme.foreground));
            canvas.draw_circle(cx as isize, cy as isize, 1);
            canvas.set_color(None);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    #[test]
    fn every_gauge_is_one_painted_leaf() {
        for build in [
            |ui: &mut Ui<'_, '_>| Compass::new(45).build(ui),
            |ui: &mut Ui<'_, '_>| SignalBars::new(3, 4).build(ui),
            |ui: &mut Ui<'_, '_>| BatteryIndicator::new(60).build(ui),
            |ui: &mut Ui<'_, '_>| AudioLevel::new(50).build(ui),
            |ui: &mut Ui<'_, '_>| Clock::new(10, 20, 30).build(ui),
        ] {
            let mut ui = headless();
            build(&mut ui);
            finish(&mut ui);
            assert_eq!(ui.node_count(), 2);
        }
    }

    #[test]
    fn a_compass_needle_follows_its_heading() {
        assert_eq!(super::super::charts::point(10, 90), (0, -10));
        assert_eq!(super::super::charts::point(10, 0), (10, 0));
    }

    #[test]
    fn a_low_battery_and_a_charged_one_differ() {
        assert_eq!(BatteryIndicator::new(5).percent, 5);
        assert!(BatteryIndicator::new(5).charging(true).charging);
    }
}
