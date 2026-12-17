//! The list: one scroll region, pull-to-refresh above and load-more below, plus the finger
//! that tells a scroll from a row tap or a slide. The page owns the rows; [`ListState`] owns
//! the input and edge timing and answers with a [`ListEvent`].

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Canvas, Color, Rect, ScrollInfo};

use crate::shared::intent::InputIntent;

use super::swipe_action::SwipeAction;
use super::{ListTile, REVEAL_MAX, Reveal};
use crate::shared::ui::foundation::slot::Slot;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::interaction::scroll::{Drag, ScrollConfig, ScrollState, swipe_lines};

pub const ROW_H: i16 = TOUCH_MIN as i16;
pub const FOOTER_H: i16 = 26;
/// How far the top edge must be pulled for a release to refresh.
pub const PULL_MIN: i16 = 28;
/// How close to the end a release has to be for it to ask for more.
pub const LOAD_AHEAD: i16 = 24;
/// Just over half a second of fake work per edge, so the indicator has time to be seen.
pub const WORK_MS: u16 = 600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Refresh {
    #[default]
    Idle,
    Running,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum More {
    #[default]
    Idle,
    Running,
    End,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Refresh,
    More,
}

/// What the list asks of the page: a row change, or the work an edge just finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListEvent {
    /// The row under a tap, or none when the tap missed.
    Select(Option<u16>),
    /// The band of `row` was tapped; the page removes it and calls [`ListState::removed`].
    Delete(u16),
    /// The edge's fake work is done; the page answers with [`ListState::loaded`] or its refresh.
    Edge(Edge),
}

/// What the list draws: the finger's effect on the rows, never the rows themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListViewData {
    pub pull: i16,
    pub refresh: Refresh,
    pub more: More,
    pub selected: Option<u16>,
    pub reveal: Option<(u16, i16)>,
}

/// The list's travel, in px, for `rows` rows and the footer that always closes the list.
pub const fn content(rows: u16) -> i16 {
    let rows = if rows > i16::MAX as u16 {
        i16::MAX
    } else {
        rows as i16
    };
    rows.saturating_mul(ROW_H).saturating_add(FOOTER_H)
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListState {
    scroll: ScrollState<1>,
    refresh: Refresh,
    more: More,
    rows: u16,
    /// The row count the last load was asked for; a change is what lets a second one through.
    asked_at: u16,
    drag: Option<Drag>,
    finger: Option<Finger>,
    reveal: Reveal,
    selected: Option<u16>,
    wait: Option<Edge>,
    wait_ms: u16,
    work_ms: u16,
}

impl Default for ListState {
    fn default() -> Self {
        Self {
            scroll: ScrollState::default(),
            refresh: Refresh::Idle,
            more: More::Idle,
            rows: 0,
            asked_at: u16::MAX,
            drag: None,
            finger: None,
            reveal: Reveal::default(),
            selected: None,
            wait: None,
            wait_ms: 0,
            work_ms: WORK_MS,
        }
    }
}

impl ListState {
    /// Reads the list's box out of the declaration; the rows are painted, not declared.
    pub fn measure(&mut self, rect: Rect, config: ScrollConfig) {
        self.scroll.measure_box(rect, content(self.rows), config);
    }

    /// How long each edge pretends to work; the page may shorten it.
    pub fn set_work_ms(&mut self, work_ms: u16) {
        self.work_ms = work_ms;
    }

    pub fn area(&self) -> ScrollInfo {
        self.scroll.areas()[0]
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// The rows changed: the region's travel follows, and an offset past the new end comes back.
    pub fn set_rows(&mut self, rows: u16) {
        self.rows = rows;
        self.scroll.set_content(0, content(rows));
    }

    pub fn drag(&mut self, delta: i16) {
        self.scroll.drag(0, delta);
    }

    pub fn scroll(&mut self, lines: i8, speed: u16) {
        self.scroll.scroll(0, lines, speed);
    }

    /// The finger lifted: the top edge wins over the bottom one, so one lift asks for one edge.
    pub fn release(&mut self, speed: i16) -> Option<Edge> {
        let pulled = self.pull();
        self.scroll.fling(0, speed);
        if self.refresh == Refresh::Idle && pulled >= PULL_MIN {
            self.refresh = Refresh::Running;
            self.start(Edge::Refresh);
            return Some(Edge::Refresh);
        }
        if matches!(self.more, More::Idle | More::Failed)
            && self.asked_at != self.rows
            && self.at_end()
        {
            self.more = More::Running;
            self.asked_at = self.rows;
            self.start(Edge::More);
            return Some(Edge::More);
        }
        None
    }

    /// The page's answer to [`ListEvent::Edge`]: the rows it now has, and whether that was the last.
    pub fn loaded(&mut self, rows: u16, end: bool) {
        self.set_rows(rows);
        self.refresh = Refresh::Idle;
        self.more = if end { More::End } else { More::Idle };
    }

    /// A refresh starts the list over: no row keeps its selection or its slid band.
    pub fn reloaded(&mut self, rows: u16) {
        self.loaded(rows, false);
        self.reveal.close();
        self.selected = None;
    }

    /// The page's answer when the load failed: a refresh just ends, a page waits for another pull.
    pub fn failed(&mut self) {
        self.refresh = Refresh::Idle;
        if self.more == More::Running {
            self.more = More::Failed;
            self.asked_at = u16::MAX;
        }
    }

    /// A row left the list: its band and its selection go with it.
    pub fn removed(&mut self, rows: u16) {
        self.set_rows(rows);
        self.reveal.close();
        self.selected = None;
    }

    pub fn pull(&self) -> i16 {
        self.scroll.pull(0)
    }

    /// Whether a release right now would refresh.
    pub fn armed(&self) -> bool {
        self.pull() >= PULL_MIN
    }

    pub fn refresh(&self) -> Refresh {
        self.refresh
    }

    pub fn more(&self) -> More {
        self.more
    }

    pub fn offset(&self) -> i16 {
        self.scroll.areas()[0].offset
    }

    pub fn moving(&self) -> bool {
        self.scroll.moving()
            || self.refresh == Refresh::Running
            || self.more == More::Running
            || self.wait.is_some()
    }

    /// Whether the rows themselves are gliding, apart from an edge load in flight.
    pub fn gliding(&self) -> bool {
        self.scroll.moving()
    }

    pub fn view(&self) -> ListViewData {
        ListViewData {
            pull: self.pull(),
            refresh: self.refresh,
            more: self.more,
            selected: self.selected,
            reveal: self.reveal.shown(),
        }
    }

    pub fn tick(&mut self, step_ms: u16) -> Option<ListEvent> {
        self.scroll.tick(step_ms);
        let edge = self.wait?;
        self.wait_ms = self.wait_ms.saturating_sub(step_ms);
        if self.wait_ms > 0 {
            return None;
        }
        self.wait = None;
        Some(ListEvent::Edge(edge))
    }

    pub fn reset(&mut self) {
        self.scroll.reset();
        self.refresh = Refresh::Idle;
        self.more = More::Idle;
        self.asked_at = u16::MAX;
        self.drag = None;
        self.finger = None;
        self.reveal.close();
        self.selected = None;
        self.wait = None;
    }

    /// The page's input stage: every raw gesture the list can read, answered once.
    pub fn consume(&mut self, op: &InputIntent) -> Option<ListEvent> {
        // A touch on a moving list stops it; that finger's lift is not a row tap.
        if let InputEvent::Gesture(GestureEvent::Press { .. }) = op.event
            && self.gliding()
        {
            self.scroll.fling(0, 0);
            return None;
        }
        match op.event {
            InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) => self.tap(x, y),
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                self.press(id, x, y);
                None
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                self.drag_to(id, x, y, at_ms);
                None
            }
            InputEvent::Gesture(GestureEvent::Swipe {
                id,
                direction,
                held_ms,
                distance_px,
                at_ms,
                ..
            }) => {
                let (lines, speed) = swipe_lines(direction, distance_px, held_ms);
                self.lift(id, lines, speed, Some(at_ms));
                None
            }
            InputEvent::Gesture(GestureEvent::LongPress { id, .. }) => {
                self.lift(id, 0, 0, None);
                None
            }
            _ => None,
        }
    }

    fn row_at(&self, y: i32) -> Option<u16> {
        let area = self.area();
        let content_y = y - area.rect.y + i32::from(area.offset);
        if content_y < 0 {
            return None;
        }
        let row = u16::try_from(content_y / i32::from(ROW_H)).ok()?;
        (row < self.rows).then_some(row)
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
            self.scroll.fling(0, 0);
        } else if let Some(drag) = self.drag.as_mut().filter(|drag| drag.id == id) {
            let delta = drag.step(y, at_ms);
            self.scroll.drag(0, delta);
        }
    }

    fn lift(&mut self, id: u8, lines: i8, speed: u16, at_ms: Option<u32>) {
        let Some(finger) = self.finger.take().filter(|finger| finger.id == id) else {
            if lines != 0 || speed != 0 {
                self.scroll.scroll(0, lines, speed);
                self.release(0);
            }
            return;
        };
        if finger.horizontal {
            self.reveal.settle();
            self.scroll.fling(0, 0);
        } else {
            let speed = self.drag.take().map_or(0, |drag| drag.release(at_ms));
            if lines != 0 {
                self.scroll.scroll(0, lines, speed.unsigned_abs());
            }
            self.release(speed);
        }
        self.drag = None;
    }

    fn tap(&mut self, x: u16, y: u16) -> Option<ListEvent> {
        self.finger = None;
        self.drag = None;
        let Some(row) = self.row_at(i32::from(y)) else {
            self.selected = None;
            self.reveal.close();
            return Some(ListEvent::Select(None));
        };
        if let Some((shown, by)) = self.reveal.shown()
            && shown == row
            && by > 0
        {
            let area = self.area();
            if i32::from(x) >= area.rect.right() - i32::from(by) {
                return Some(ListEvent::Delete(row));
            }
        }
        self.selected = Some(row);
        Some(ListEvent::Select(Some(row)))
    }

    fn start(&mut self, edge: Edge) {
        self.wait = Some(edge);
        self.wait_ms = self.work_ms;
    }

    fn at_end(&self) -> bool {
        let area = self.area();
        i32::from(area.max()) - i32::from(area.offset) <= i32::from(LOAD_AHEAD)
    }
}

/// One visible row's copy; the page answers from its own data.
#[derive(Clone, Copy, Debug)]
pub struct ListRow<'a> {
    pub title: &'a [u8],
    pub detail: &'a [u8],
    pub mark: char,
}

pub trait ListSource {
    fn len(&self) -> u16;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn row(&self, index: u16) -> ListRow<'_>;
}

/// The words the two edges and the empty list print.
#[derive(Clone, Copy, Debug)]
pub struct ListWords<'a> {
    pub refresh: &'a [u8],
    pub load: &'a [u8],
    pub end: &'a [u8],
    pub failed: &'a [u8],
    pub empty: &'a [u8],
    pub delete: &'a [u8],
}

pub fn draw(
    view: &ListViewData,
    rows: &dyn ListSource,
    offset: i16,
    words: &ListWords<'_>,
    canvas: &mut Canvas<'_>,
    rect: Rect,
    theme: &Theme,
) {
    let top = rect.y - i32::from(offset);
    let len = rows.len();
    canvas.push_clip(rect);
    for index in 0..len {
        let band = Rect::new(
            rect.x,
            top + i32::from(index) * i32::from(ROW_H),
            rect.w,
            i32::from(ROW_H),
        );
        if band.bottom() <= rect.y || band.y >= rect.bottom() {
            continue;
        }
        let row = rows.row(index);
        let reveal = match view.reveal {
            Some((shown, by)) if shown == index => by,
            _ => 0,
        };
        SwipeAction {
            tile: ListTile::new(row.title)
                .subtitle(row.detail)
                .leading(Slot::Glyph(row.mark))
                .state(if view.selected == Some(index) {
                    State::SELECTED
                } else {
                    State::NONE
                })
                .height(ROW_H),
            action: words.delete,
        }
        .draw(canvas, band, reveal, theme);
    }

    let footer = Rect::new(
        rect.x,
        top + i32::from(len) * i32::from(ROW_H),
        rect.w,
        i32::from(FOOTER_H),
    );
    if footer.bottom() > rect.y && footer.y < rect.bottom() {
        let (word, fg) = match view.more {
            More::Idle => (words.load, theme.muted),
            More::Running => (words.load, theme.accent),
            More::End => (words.end, theme.muted),
            More::Failed => (words.failed, theme.danger),
        };
        centered(canvas, footer, word, fg);
    }

    if rows.is_empty() {
        let box_ = Rect::new(rect.x, rect.y + i32::from(view.pull), rect.w, rect.h);
        centered(canvas, box_, words.empty, theme.muted);
    }
    canvas.pop_clip();

    if view.pull > 0 || view.refresh == Refresh::Running {
        let pull = view.pull.max(0);
        let cx = rect.x + rect.w / 2;
        let cy = if view.pull > 0 {
            rect.y + i32::from(pull) / 2
        } else {
            rect.y + 14
        };
        let radius = 5 + i32::from(pull) / 8;
        canvas.set_color(Some(theme.muted));
        canvas.draw_circle(cx as isize, cy as isize, radius as isize);
        canvas.set_color(Some(theme.accent));
        canvas.draw_circle(cx as isize, cy as isize, (radius - 2).max(1) as isize);
        if view.refresh == Refresh::Running {
            canvas.set_color(Some(theme.accent));
            canvas.draw_text(
                words.refresh,
                (cx + radius + 6).max(0) as usize,
                (cy - 6).max(0) as usize,
            );
        }
    }
    canvas.set_color(None);
}

fn centered(canvas: &mut Canvas<'_>, rect: Rect, run: &[u8], fg: Color) {
    let width = canvas.measure(run) as i32;
    canvas.set_color(Some(fg));
    canvas.draw_text(
        run,
        (rect.x + (rect.w - width) / 2).max(0) as usize,
        (rect.y + (rect.h - 12) / 2).max(0) as usize,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::intent::recognize;
    use crate::shared::model::ScrollBarMode;

    const CONFIG: ScrollConfig = ScrollConfig {
        bounce: true,
        bar: ScrollBarMode::Off,
        pull: 44,
    };

    fn host(rows: u16) -> ListState {
        let mut host = ListState::default();
        host.measure(Rect::new(0, 0, 100, 100), CONFIG);
        host.set_rows(rows);
        host
    }

    #[test]
    fn a_pull_past_the_threshold_asks_to_refresh() {
        let mut host = host(8);
        host.drag(-60);
        assert!(host.armed());
        assert_eq!(host.release(0), Some(Edge::Refresh));
        assert_eq!(host.refresh(), Refresh::Running);
        assert_eq!(host.release(0), None, "one lift asks for one edge");
    }

    #[test]
    fn a_short_pull_comes_home_without_asking() {
        let mut host = host(8);
        host.drag(-10);
        assert!(!host.armed());
        assert_eq!(host.release(0), None);
        for _ in 0..100 {
            host.tick(20);
        }
        assert_eq!(host.pull(), 0);
    }

    #[test]
    fn reaching_the_end_asks_for_more_once_per_row_count() {
        let mut host = host(8);
        host.scroll(30, 0);
        assert_eq!(host.release(0), Some(Edge::More));
        assert_eq!(
            host.release(0),
            None,
            "the same row count is not asked twice"
        );
        host.loaded(16, false);
        host.scroll(40, 0);
        assert_eq!(host.release(0), Some(Edge::More));
    }

    #[test]
    fn the_last_page_ends_the_footer() {
        let mut host = host(8);
        host.loaded(16, true);
        assert_eq!(host.more(), More::End);
        host.scroll(30, 0);
        assert_eq!(host.release(0), None, "an ended list asks for nothing");
    }

    #[test]
    fn a_failed_page_can_be_asked_again() {
        let mut host = host(8);
        host.scroll(30, 0);
        assert_eq!(host.release(0), Some(Edge::More));
        host.failed();
        assert_eq!(host.more(), More::Failed);
        host.scroll(10, 0);
        assert_eq!(host.release(0), Some(Edge::More));
    }

    #[test]
    fn a_row_count_past_the_axis_caps_the_travel() {
        assert_eq!(content(u16::MAX), i16::MAX);
    }

    #[test]
    fn fewer_rows_bring_a_scrolled_list_back_inside() {
        let mut host = host(20);
        host.scroll(20, 0);
        assert!(host.offset() > 0);
        host.set_rows(1);
        assert_eq!(host.offset(), 0);
    }

    #[test]
    fn the_edge_answers_when_its_work_runs_out() {
        let mut host = host(8);
        host.drag(-60);
        assert_eq!(host.release(0), Some(Edge::Refresh));
        assert!(host.moving(), "the running edge keeps the frame alive");
        assert_eq!(host.tick(WORK_MS), Some(ListEvent::Edge(Edge::Refresh)));
        assert_eq!(host.tick(1), None, "one edge answers once");
        host.reloaded(8);
        assert_eq!(host.refresh(), Refresh::Idle);
    }

    #[test]
    fn a_tap_on_the_uncovered_band_deletes_the_row() {
        let mut host = host(8);
        let area = host.area();
        let y = u16::try_from(area.rect.y + 20).expect("inside the panel");
        host.press(0, 90, y);
        host.drag_to(0, 30, y, 40);
        assert!(host.view().reveal.is_some());
        assert_eq!(
            host.consume(&recognize(tap_event(90, y), 0)),
            Some(ListEvent::Delete(0))
        );
    }

    fn tap_event(x: u16, y: u16) -> InputEvent {
        InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 40,
            at_ms: 40,
        })
    }
}
