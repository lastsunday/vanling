//! The feed demo: one list that pulls to refresh, reaches its end to load more, and slides a
//! row left to delete it. The data is a stub: the component under test owns the edges.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::panel::PANEL_COLUMNS;
use iot_core::ui::{Rect, Style, Ui};

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page;
use crate::shared::snapshot::{
    FrameSnapshot, ListSnapshot, PageSnapshot, ScrollAreaViewData, ScrollFrame,
};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::feed::{self, Edge, Feed, Row, Source};
use crate::shared::ui::scroll::{BAR, Drag, ScrollConfig, swipe_lines};
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{REVEAL_MAX, Reveal};

use super::{PageDescriptor, Repaint};
use crate::shared::ui::scroll::REPAINT_MS;

const FEED_TAG: u16 = 1;
const TOTAL: u16 = 34;
const PAGE: u16 = 8;
/// Just over half a second of fake work per edge, so the indicator has time to be seen.
const WORK_MS: u16 = 600;

const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: false,
    pull: 44,
};

const TITLES: [&[u8]; 8] = [
    b"ALPHA", b"BRAVO", b"CHARLIE", b"DELTA", b"ECHO", b"FOXTROT", b"GOLF", b"HOTEL",
];
const DETAILS: [&[u8]; 4] = [
    b"TAP TO OPEN",
    b"HOLD TO MOVE",
    b"SWIPE TO DELETE",
    b"PINNED",
];
const MARKS: [char; 4] = ['#', '*', '+', '@'];

/// The stub data: generated rows, a loaded prefix, and the ones a swipe removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Demo {
    loaded: u16,
    removed: u64,
}

impl Default for Demo {
    fn default() -> Self {
        Self {
            loaded: PAGE.min(TOTAL),
            removed: 0,
        }
    }
}

impl Demo {
    fn present(&self, index: u16) -> bool {
        index < self.loaded && self.removed & (1u64 << index) == 0
    }

    /// The source index behind a visible row.
    fn source(&self, visible: u16) -> Option<u16> {
        let mut seen = 0;
        for index in 0..self.loaded {
            if self.present(index) {
                if seen == visible {
                    return Some(index);
                }
                seen += 1;
            }
        }
        None
    }

    fn remove(&mut self, visible: u16) -> bool {
        match self.source(visible) {
            Some(index) => {
                self.removed |= 1u64 << index;
                true
            }
            None => false,
        }
    }

    fn len(&self) -> u16 {
        (0..self.loaded)
            .filter(|index| self.present(*index))
            .count() as u16
    }
}

impl Source for Demo {
    fn len(&self) -> u16 {
        Demo::len(self)
    }

    fn row(&self, index: u16) -> Row<'_> {
        let source = self.source(index).unwrap_or(0);
        let step = usize::from(source);
        Row {
            title: TITLES[step % TITLES.len()],
            detail: DETAILS[step % DETAILS.len()],
            mark: MARKS[step % MARKS.len()],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Finger {
    id: u8,
    x0: i32,
    y0: i16,
    row: Option<u16>,
    base: i16,
    horizontal: bool,
}

/// What a finger asks of the feed demo: a row, a scroll, or one of the two edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ListIntent {
    /// The finger landed in the list.
    Press { id: u8, x: u16, y: u16 },
    /// The finger moved: horizontal travel uncovers an action, vertical travel scrolls.
    Drag { id: u8, x: u16, y: u16, at_ms: u32 },
    /// The finger lifted, with a swipe's step and speed when the classifier named one.
    Release {
        id: u8,
        x: u16,
        y: u16,
        lines: i8,
        speed: u16,
        at_ms: Option<u32>,
    },
    /// A lift that the classifier reported as a tap.
    Tap { x: u16, y: u16 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPage {
    feed: Feed,
    demo: Demo,
    drag: Option<Drag>,
    finger: Option<Finger>,
    reveal: Reveal,
    selected: Option<u16>,
    wait: Option<Edge>,
    wait_ms: u16,
}

impl Default for ListPage {
    fn default() -> Self {
        let mut ui = headless();
        declare(&FrameSnapshot::default(), &mut ui);
        finish(&mut ui);
        let rect = ui.geometry().rect(FEED_TAG).unwrap_or_default();
        let demo = Demo::default();
        let mut feed = Feed::default();
        feed.measure(rect, SCROLL);
        feed.set_rows(demo.len());
        Self {
            feed,
            demo,
            drag: None,
            finger: None,
            reveal: Reveal::default(),
            selected: None,
            wait: None,
            wait_ms: 0,
        }
    }
}

impl ListPage {
    fn snapshot(&self) -> ListSnapshot {
        ListSnapshot {
            rows: self.feed.rows(),
            loaded: self.demo.loaded,
            removed: self.demo.removed,
            selected: self.selected,
            reveal: self.reveal.shown(),
            pull: self.feed.pull(),
            refresh: self.feed.refresh(),
            more: self.feed.more(),
        }
    }

    fn moving(&self) -> bool {
        self.feed.moving() || self.wait.is_some()
    }

    /// The list's painted box: no header, no thumb, just the region the rows scroll in.
    pub(crate) fn frame(&self) -> ScrollFrame {
        let area = self.feed.area();
        let view = ScrollAreaViewData {
            rect: area.rect,
            header: Rect::default(),
            gutter: Rect::new(
                area.rect.right() + i32::from(BAR),
                area.rect.y,
                i32::from(BAR),
                area.rect.h,
            ),
            offset: area.offset,
            max: area.max(),
            bar: false,
        };
        ScrollFrame::new(&[view], self.moving())
    }

    fn row_at(&self, y: i32) -> Option<u16> {
        let area = self.feed.area();
        let content_y = y - area.rect.y + i32::from(area.offset);
        if content_y < 0 {
            return None;
        }
        let row = u16::try_from(content_y / i32::from(feed::ROW_H)).ok()?;
        (row < self.demo.len()).then_some(row)
    }

    fn press(&mut self, id: u8, x: u16, y: u16) {
        if self.finger.is_some() {
            return;
        }
        let y = i16::try_from(y).unwrap_or(i16::MAX);
        let row = self.row_at(i32::from(y));
        let base = self.reveal.base(row);
        self.finger = Some(Finger {
            id,
            x0: i32::from(x),
            y0: y,
            row,
            base,
            horizontal: false,
        });
        self.drag = Some(Drag::new(id, 0, y, 0));
    }

    fn drag_to(&mut self, id: u8, x: u16, y: u16, at_ms: u32) {
        let Some(finger) = self.finger.as_mut().filter(|finger| finger.id == id) else {
            self.press(id, x, y);
            return;
        };
        let y = i16::try_from(y).unwrap_or(i16::MAX);
        let dx = i32::from(x) - finger.x0;
        let dy = i32::from(y) - i32::from(finger.y0);
        if !finger.horizontal && (dx.abs() >= 5 || dy.abs() >= 5) {
            finger.horizontal = dx.abs() > dy.abs();
        }
        if finger.horizontal {
            let row = finger.row;
            let by = (i32::from(finger.base) - dx).clamp(0, i32::from(REVEAL_MAX));
            self.reveal.drag(row, by as i16);
            self.feed.calm();
        } else if let Some(drag) = self.drag.as_mut().filter(|drag| drag.id == id) {
            let delta = drag.step(y, at_ms);
            self.feed.drag(delta);
        }
    }

    fn release(&mut self, id: u8, lines: i8, speed: u16, at_ms: Option<u32>) {
        let Some(finger) = self.finger.take().filter(|finger| finger.id == id) else {
            if lines != 0 || speed != 0 {
                self.feed.scroll(lines, speed);
                if let Some(edge) = self.feed.release(0) {
                    self.start(edge);
                }
            }
            return;
        };
        if finger.horizontal {
            self.reveal.settle();
            self.feed.calm();
        } else {
            let speed = self.drag.take().map_or(0, |drag| drag.release(at_ms));
            if lines != 0 {
                self.feed.scroll(lines, speed.unsigned_abs());
            }
            if let Some(edge) = self.feed.release(speed) {
                self.start(edge);
            }
        }
        self.drag = None;
    }

    fn tap(&mut self, x: u16, y: u16) {
        self.finger = None;
        self.drag = None;
        let Some(row) = self.row_at(i32::from(y)) else {
            self.selected = None;
            self.reveal.close();
            return;
        };
        if let Some((shown, by)) = self.reveal.shown()
            && shown == row
            && by > 0
        {
            let area = self.feed.area();
            if i32::from(x) >= area.rect.right() - i32::from(by) {
                if self.demo.remove(row) {
                    self.feed.set_rows(self.demo.len());
                    self.reveal.close();
                    self.selected = None;
                }
                return;
            }
        }
        self.selected = Some(row);
    }

    fn step(&mut self, step_ms: u16) {
        self.feed.tick(step_ms);
        if let Some(edge) = self.wait {
            self.wait_ms = self.wait_ms.saturating_sub(step_ms);
            if self.wait_ms == 0 {
                self.wait = None;
                self.finish(edge);
            }
        }
    }

    fn start(&mut self, edge: Edge) {
        self.wait = Some(edge);
        self.wait_ms = WORK_MS;
    }

    fn finish(&mut self, edge: Edge) {
        match edge {
            Edge::Refresh => {
                self.demo.loaded = PAGE.min(TOTAL);
                self.demo.removed = 0;
                self.feed.loaded(self.demo.len(), false);
                self.reveal.close();
                self.selected = None;
            }
            Edge::More => {
                self.demo.loaded = (self.demo.loaded + PAGE).min(TOTAL);
                self.feed.loaded(self.demo.len(), self.demo.loaded >= TOTAL);
            }
        }
    }
}

impl super::Service for ListPage {}

impl ListPage {
    fn handle(&mut self, intent: ListIntent) {
        match intent {
            ListIntent::Press { id, x, y } => self.press(id, x, y),
            ListIntent::Drag { id, x, y, at_ms } => self.drag_to(id, x, y, at_ms),
            ListIntent::Release {
                id,
                lines,
                speed,
                at_ms,
                ..
            } => self.release(id, lines, speed, at_ms),
            ListIntent::Tap { x, y } => self.tap(x, y),
        }
    }
}

impl super::LocalPage for ListPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        // A touch on a moving list stops it; that finger's lift is not a row tap.
        if let InputEvent::Gesture(GestureEvent::Press { .. }) = op.event
            && self.feed.gliding()
        {
            self.feed.calm();
            return None;
        }
        let intent = match op.event {
            InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) => ListIntent::Tap { x, y },
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => ListIntent::Press { id, x, y },
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                ListIntent::Drag { id, x, y, at_ms }
            }
            InputEvent::Gesture(GestureEvent::Swipe {
                id,
                direction,
                x,
                y,
                held_ms,
                distance_px,
                at_ms,
                ..
            }) => {
                let (lines, speed) = swipe_lines(direction, distance_px, held_ms);
                ListIntent::Release {
                    id,
                    x,
                    y,
                    lines,
                    speed,
                    at_ms: Some(at_ms),
                }
            }
            InputEvent::Gesture(GestureEvent::LongPress { id, x, y, .. }) => ListIntent::Release {
                id,
                x,
                y,
                lines: 0,
                speed: 0,
                at_ms: None,
            },
            _ => return None,
        };
        self.handle(intent);
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.list = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    fn tick(&mut self, step_ms: u16) {
        self.step(step_ms);
    }

    fn on_leave(&mut self) {
        self.feed.reset();
        self.drag = None;
        self.finger = None;
        self.reveal.close();
        self.selected = None;
        self.wait = None;
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.list;
    let offset = snapshot.pages.scroll.first().offset;
    page::body(ui, |ui| {
        page::title(ui, Msg::ListTitle.bytes(lang));
        ui.custom(
            Style::new()
                .grow(1)
                .basis(0)
                .stretch()
                .width(PANEL_COLUMNS as i16 - page::MARGIN)
                .tag(FEED_TAG),
            move |canvas, rect, screen| {
                let view = feed::FeedView {
                    rows: &Demo {
                        loaded: w.loaded,
                        removed: w.removed,
                    },
                    offset,
                    pull: w.pull,
                    refresh: w.refresh,
                    more: w.more,
                    selected: w.selected,
                    reveal: w.reveal,
                    words: feed::Words {
                        refresh: Msg::Refresh.bytes(lang),
                        load: Msg::Loading.bytes(lang),
                        end: Msg::Ended.bytes(lang),
                        failed: Msg::Failed.bytes(lang),
                        empty: Msg::Empty.bytes(lang),
                        delete: Msg::Delete.bytes(lang),
                    },
                };
                feed::draw(&view, canvas, rect, Theme::of(screen.theme));
            },
        );
    });
}
