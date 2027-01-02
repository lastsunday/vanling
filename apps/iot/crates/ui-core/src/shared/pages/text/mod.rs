//! The Text page: the face's coverage, a wrapped paragraph, and the glyph rows — the last two as
//! independent scroll regions. Both are measured once at construction and broken once, so a
//! frame never walks the face again. A finger drags a region live; the lift flings it.

pub use crate::drivers::input::{GestureEvent, InputEvent, LONG_PRESS_MS};
pub use crate::shared::i18n::Msg;
pub use crate::shared::intent::{BusinessIntent, InputIntent, NavigationIntent, copy_intent};
pub use crate::shared::model::{DeviceState, ScrollBarMode};
pub use crate::shared::page::{Body, bar};
pub use crate::shared::route::PageId;
pub use crate::shared::snapshot::{
    FrameSnapshot, PageContext, PageSnapshot, ScrollAreaViewData, ScrollFrame, TEXT_AREAS,
    TEXT_LINES, TEXT_ROWS, TextLine, TextSnapshot,
};
pub use crate::shared::surface::{finish, headless};
pub use crate::shared::text::{TEXT_WINDOW_BYTES, TextPageData};
pub use crate::shared::ui::foundation::select::SelectSession;
pub use crate::shared::ui::foundation::selection::{Selection, Side};
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::foundation::theme::ButtonKind;
pub use crate::shared::ui::interaction::scroll::{BAR, DRAG_SLOP, LINE_PX, Scroll, ScrollConfig};
pub use crate::shared::ui::widgets::{
    Button, CopyBar, SelectableText, SelectionAction, SelectionHandles,
};
pub use crate::ui::font::{Face, Metrics as FontMetrics};
pub use crate::ui::panel::{LINE, ROW_PITCH};
pub use crate::ui::text::format_u16;
pub use crate::ui::typeset;
pub use crate::ui::{
    Children, Color, Each, Either, FontWeight, Layout, Length, NodeId, PaintScreen, Rect, ScrollId,
    Style, Ui, Widget,
};

pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Service};

/// The wrap region is the vector face's sample: outlines at this size, the standing rows and
/// the coverage line stay in the 12 px bitmap table.
pub const WRAP_PX: u8 = 24;

pub const WRAP: ScrollId = ScrollId::new(1);
pub const GLYPHS: ScrollId = ScrollId::new(2);
pub const AREAS: [ScrollId; TEXT_AREAS] = [WRAP, GLYPHS];

/// How near a selection's end a press grabs its handle.
pub const GRAB: i32 = 12;

/// How far past a bar's own line its handle still answers, above the top and below the bottom.
pub const GRAB_Y: i32 = 8;

/// The reading-mode return control; clear of widget and selection tags.
pub const TAG_FILES: u16 = 970;

/// The rest before a press opens the selection live. The recognizer's own hold threshold, so a
/// lift at the same moment still reads as a hold.
pub const HOLD_MS: u16 = LONG_PRESS_MS as u16;

/// The page's one switch for both regions: whether an edge gives, and whether a thumb is
/// drawn. Both are layout-neutral, so flipping either needs no re-measure.
pub const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: ScrollBarMode::Auto,
    pull: 0,
};

/// The region header above a box: one 12 px line and the row gap under it.
pub const HEADER_PX: i32 = ROW_PITCH as i32;

const _: () = assert!(HEADER_PX == 13);
/// The gutter beside a box: the air and the thumb.
pub const GUTTER_PX: i32 = 2 * BAR as i32;

/// The glyph rows' pitch: the 12 px face the standing rows are drawn in.
pub const GLYPH_PX: u8 = LINE as u8;
const _: () = assert!(LINE_PX == GLYPH_PX as i16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextContent {
    pub lines: [TextLine; TEXT_LINES],
    pub line_count: u8,
    pub rows: [u16; TEXT_ROWS],
    pub missing: u16,
    pub ascii: bool,
    pub window: [u8; TEXT_WINDOW_BYTES],
    pub window_len: u16,
    pub file: bool,
    pub page: u16,
    pub more: bool,
    pub limited: bool,
}

impl Default for TextContent {
    fn default() -> Self {
        Self {
            lines: [TextLine::default(); TEXT_LINES],
            line_count: 0,
            rows: [0; TEXT_ROWS],
            missing: 0,
            ascii: false,
            window: [0; TEXT_WINDOW_BYTES],
            window_len: 0,
            file: false,
            page: 0,
            more: false,
            limited: false,
        }
    }
}

impl TextContent {
    pub fn published(self) -> TextSnapshot {
        TextSnapshot {
            lines: self.lines,
            line_count: self.line_count,
            rows: self.rows,
            missing: self.missing,
            ascii: self.ascii,
            selection: None,
            active: 0,
            window: self.window,
            window_len: self.window_len,
            file: self.file,
            page: self.page,
            more: self.more,
            limited: self.limited,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        let len = usize::from(self.window_len).min(TEXT_WINDOW_BYTES);
        &self.window[..len]
    }

    pub fn load_specimen(&mut self, width: i32) {
        let len = WRAP_RUN.len().min(TEXT_WINDOW_BYTES);
        self.window = [0; TEXT_WINDOW_BYTES];
        self.window[..len].copy_from_slice(&WRAP_RUN[..len]);
        self.window_len = len as u16;
        self.file = false;
        self.page = 0;
        self.more = false;
        self.limited = false;
        self.reflow(width);
    }

    pub fn load_page(&mut self, data: &TextPageData, width: i32) {
        let len = usize::from(data.len).min(TEXT_WINDOW_BYTES);
        self.window = [0; TEXT_WINDOW_BYTES];
        self.window[..len].copy_from_slice(&data.window[..len]);
        self.window_len = len as u16;
        self.file = true;
        self.page = data.page;
        self.more = data.more;
        self.limited = data.limited;
        self.reflow(width);
    }

    pub fn reflow(&mut self, width: i32) {
        let face = Face::new();
        let width = usize::try_from(width.max(1)).unwrap_or(1);
        let paragraph = typeset::wrap(
            self.bytes(),
            width,
            TEXT_LINES,
            FontMetrics::at(u16::from(WRAP_PX)),
        );
        self.lines = [TextLine::default(); TEXT_LINES];
        for (slot, line) in self
            .lines
            .iter_mut()
            .zip(paragraph.lines[..paragraph.count].iter())
        {
            *slot = TextLine {
                start: line.start as u16,
                end: line.end as u16,
                width: line.width as u16,
            };
        }
        self.line_count = paragraph.count as u8;
        for (slot, row) in self.rows.iter_mut().zip(ROWS) {
            *slot = face.measure(row) as u16;
        }
        self.missing = if self.file {
            missing_of(&face, self.bytes())
        } else {
            missing(&face)
        };
        self.ascii = ascii_complete(&face);
    }
}

/// A press that may still become a hold: the finger, the point it would select, and the time it
/// has rested there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    pub id: u8,
    pub x: i32,
    pub y: i32,
    pub ms: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPage {
    pub scroll: Scroll<TEXT_AREAS>,
    pub text: TextContent,
    /// The page's one selection, read against `active`'s document.
    pub session: SelectSession,
    /// Which region owns the selection: 0 is the paragraph, 1 the glyph rows.
    pub active: usize,
    /// The press counting down to a live hold.
    pub hold: Option<Hold>,
    /// The finger whose hold opened the selection; its release belongs to the selection.
    pub live: Option<u8>,
    /// Width the current window was wrapped at, updated when the region remeasures.
    pub wrap_width: i32,
    /// A page turn has been earned by scrolling to the bottom and waits for the coordinator.
    pub next_requested: bool,
    /// The worker already owns the next-page request; cleared when the page lands.
    pub next_waiting: bool,
}

impl Default for TextPage {
    fn default() -> Self {
        // The region's width does not depend on its content, so one empty pass finds it and
        // the second pass measures the runs that width broke.
        let width = {
            let snapshot = FrameSnapshot::default();
            let mut ui = headless();
            declare(&PageContext::new(&snapshot, PaintScreen::default())).build(&mut ui);
            finish(&mut ui);
            ui.scroll_info(WRAP).map_or(0, |area| area.rect.w)
        };
        let text = text_layout(width);
        let mut snapshot = FrameSnapshot::default();
        snapshot.pages.text = text.published();
        let mut ui = headless();
        declare(&PageContext::new(&snapshot, PaintScreen::default())).build(&mut ui);
        finish(&mut ui);
        let mut scroll = Scroll::default();
        scroll.measure(&ui, AREAS, SCROLL);
        scroll.set_line_px(0, wrap_line_px());
        Self {
            scroll,
            text,
            session: SelectSession::new(),
            active: 0,
            hold: None,
            live: None,
            wrap_width: width,
            next_requested: false,
            next_waiting: false,
        }
    }
}

impl Service for TextPage {}

impl LocalPage for TextPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let InputEvent::Gesture(gesture) = op.event else {
            self.scroll.feed(op, layout, None);
            return None;
        };
        if let GestureEvent::Tap { x, y, .. } = gesture
            && layout
                .hit(i32::from(x), i32::from(y))
                .is_some_and(|hit| hit.tag == TAG_FILES)
        {
            return Some(BusinessIntent::Navigation(NavigationIntent::Go(
                PageId::Files.code(),
            )));
        }
        let release = release_id(gesture);
        // The lift of a hold that already opened the selection belongs to the selection.
        if let (Some(live), Some(id)) = (self.live, release)
            && live == id
        {
            self.live = None;
            return None;
        }
        // Whether this lift closes a press that never travelled.
        let resting = release.is_some_and(|id| self.hold.take_if(|hold| hold.id == id).is_some());
        match gesture {
            GestureEvent::LongPress { id, x, y, .. } => {
                let (x, y) = (i32::from(x), i32::from(y));
                let held_bar = self.session.on_bar();
                self.session.release_bar();
                let on_bar = self.bar_rect(layout).is_some_and(|bar| bar.contains(x, y));
                if held_bar || on_bar {
                    return None;
                }
                // A handle let go: its run stays, and the box under it never scrolled.
                if self.session.grab().is_some() {
                    self.session.lift();
                    return None;
                }
                // A finger that scrolled keeps its run; a resting one opens the word it holds.
                if !resting && self.scroll.owns(id) {
                    self.scroll.feed(op, layout, None);
                    return None;
                }
                if let Some(area) = self.scroll.area_at(x, y) {
                    let area = usize::from(area);
                    self.scroll.feed(op, layout, None);
                    if self.active != area {
                        self.session.clear();
                        self.active = area;
                    }
                    let at = self.offset_at(area, x, y);
                    self.begin_selection(area, at);
                    return None;
                }
            }
            GestureEvent::Tap { x, y, .. }
                if self.session.active() || self.session.grab().is_some() =>
            {
                let (x, y) = (i32::from(x), i32::from(y));
                self.session.release_bar();
                let on_bar = self.bar_rect(layout).is_some_and(|bar| bar.contains(x, y));
                if let Some(action) = layout
                    .hit(x, y)
                    .and_then(|hit| SelectionAction::from_tag(hit.tag))
                {
                    match action {
                        SelectionAction::Copy => return self.copy(),
                        SelectionAction::SelectAll => {
                            self.session.select_all(self.active_doc().len());
                            return None;
                        }
                        SelectionAction::Cancel => {
                            self.session.clear();
                            return None;
                        }
                        _ => {}
                    }
                }
                if on_bar {
                    return None;
                }
                if self.session.grab().is_some() {
                    self.session.lift();
                    return None;
                }
                // A press that never travelled drops the run; one that scrolled keeps it.
                if resting {
                    self.session.clear();
                }
            }
            GestureEvent::Press { id, x, y } if self.session.active() => {
                let (x, y) = (i32::from(x), i32::from(y));
                if self.bar_rect(layout).is_some_and(|bar| bar.contains(x, y)) {
                    self.session.press_bar();
                    return None;
                }
                if let Some(side) = self.handle_at(x, y) {
                    self.session
                        .press(self.offset_at(self.active, x, y), Some(side));
                    return None;
                }
                let Some(area) = self.scroll.area_at(x, y) else {
                    self.session.clear();
                    self.scroll.feed(op, layout, None);
                    return None;
                };
                let area = usize::from(area);
                if area != self.active {
                    self.session.clear();
                    self.active = area;
                    self.scroll.feed(op, layout, None);
                    return None;
                }
                // The run stays and the body is a scroll surface; a resting finger re-selects.
                self.scroll.feed(op, layout, None);
                self.hold = Some(Hold { id, x, y, ms: 0 });
                return None;
            }
            GestureEvent::Press { id, x, y } if self.hold.is_none() => {
                self.scroll.feed(op, layout, None);
                let (x, y) = (i32::from(x), i32::from(y));
                if self.scroll.area_at(x, y).is_some() {
                    self.hold = Some(Hold { id, x, y, ms: 0 });
                }
                return None;
            }
            GestureEvent::Drag { .. } if self.session.on_bar() => return None,
            GestureEvent::Drag { id, x, y, .. } => {
                // Only a grabbed end or the finger that opened the hold resizes the run.
                if self.session.grab().is_some() || self.live == Some(id) {
                    let (x, y) = (i32::from(x), i32::from(y));
                    self.session.track(x, y);
                    self.session.drag(self.offset_at(self.active, x, y));
                    return None;
                }
                if let Some(hold) = self.hold.filter(|hold| hold.id == id) {
                    let (x, y) = (i32::from(x), i32::from(y));
                    if (x - hold.x).abs() < i32::from(DRAG_SLOP)
                        && (y - hold.y).abs() < i32::from(DRAG_SLOP)
                    {
                        return None;
                    }
                    // It travels before the hold: the press was a scroll after all.
                    self.hold = None;
                }
            }
            GestureEvent::Swipe { .. } => {
                let was_bar = self.session.on_bar();
                self.session.release_bar();
                if was_bar {
                    return None;
                }
                // A quick drag of one end is still the handle's lift, never a flick.
                if self.session.grab().is_some() {
                    self.session.lift();
                    return None;
                }
            }
            _ => {}
        }
        self.session.release_bar();
        self.scroll.feed(op, layout, None);
        None
    }

    fn frame(&self) -> ScrollFrame {
        let mode = self.scroll.config().bar;
        let views: [ScrollAreaViewData; TEXT_AREAS] = core::array::from_fn(|index| {
            ScrollAreaViewData::with_header(
                self.scroll.areas()[index],
                self.scroll.bar_alpha(index, mode),
                HEADER_PX,
                GUTTER_PX,
            )
        });
        ScrollFrame::new(&views, self.scroll.moving()).with_bar(mode, self.scroll.bar_active())
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.text = self.text.published();
        pages.text.selection = self.session.selection();
        pages.text.active = self.active as u8;
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view)
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
        self.hold_tick(step_ms);
        self.auto_scroll(step_ms);
        self.check_next_page();
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        let width = self.scroll.areas()[0].rect.w.max(0);
        if width > 0 && width != self.wrap_width {
            self.wrap_width = width;
            self.text.reflow(width);
        }
    }

    fn on_leave(&mut self) {
        if self.text.file {
            self.text.load_specimen(self.wrap_width);
        }
        self.reset_view();
    }
}

impl TextPage {
    /// The document a region selects over: the paragraph, or the rows joined by newlines.
    pub fn doc(&self, area: usize) -> &[u8] {
        if area == 1 {
            &GLYPH_DOC
        } else {
            self.text.bytes()
        }
    }

    pub fn active_doc(&self) -> &[u8] {
        self.doc(self.active)
    }

    fn begin_selection(&mut self, area: usize, at: u16) -> bool {
        if area == 1 {
            self.session.begin(&GLYPH_DOC, at)
        } else {
            self.session.begin(self.text.bytes(), at)
        }
    }

    /// Replaces the page's document window with one worker page.
    pub fn load_document(&mut self, data: &TextPageData) {
        self.text.load_page(data, self.wrap_width);
        self.reset_view();
    }

    /// Restores the built-in specimen document.
    pub fn clear_document(&mut self) {
        self.text.load_specimen(self.wrap_width);
        self.reset_view();
    }

    /// The coordinator takes the earned next-page request once.
    pub fn take_next_request(&mut self) -> bool {
        core::mem::take(&mut self.next_requested)
    }

    fn reset_view(&mut self) {
        self.scroll.reset();
        self.session.clear();
        self.active = 0;
        self.hold = None;
        self.live = None;
        self.next_requested = false;
        self.next_waiting = false;
    }

    fn check_next_page(&mut self) {
        if !self.text.file || !self.text.more || self.next_waiting {
            return;
        }
        let area = self.scroll.areas()[0];
        let line = i32::from(self.line_px(0)).max(1);
        let offset = i32::from(area.offset);
        if area.max() > 0 && offset >= i32::from(area.max()) - line {
            self.next_waiting = true;
            self.next_requested = true;
        }
    }

    /// The pitch of a region's lines.
    pub fn line_px(&self, area: usize) -> i16 {
        if area == 1 {
            i16::from(GLYPH_PX)
        } else {
            wrap_line_px()
        }
    }

    /// The content point of a byte offset inside a region.
    pub fn point_of(&self, area: usize, offset: u16) -> (i32, i32) {
        if area == 1 {
            glyph_point_of(offset)
        } else {
            let lines = &self.text.lines[..usize::from(self.text.line_count)];
            wrap_point_of_in(
                self.text.bytes(),
                lines,
                i32::from(self.line_px(0)).max(1),
                offset,
            )
        }
    }

    /// The handle a panel point is near, if any: the nearer of the start's and the end's bar.
    pub fn handle_at(&self, x: i32, y: i32) -> Option<Side> {
        let (start, end) = self.session.selection()?.range();
        let area = self.scroll.areas()[self.active];
        let line_h = i32::from(self.line_px(self.active)).max(1);
        let mut best: Option<(i32, Side)> = None;
        for (side, offset) in [(Side::Left, start), (Side::Right, end)] {
            let (hx, hy) = self.point_of(self.active, offset as u16);
            let px = area.rect.x + hx;
            let top = area.rect.y - i32::from(area.offset) + hy;
            let dx = (x - px).abs();
            let dy = (top - y).max(y - (top + line_h)).max(0);
            if dx > GRAB || dy > GRAB_Y {
                continue;
            }
            let distance = dx * dx + dy * dy;
            if best.is_none_or(|(near, _)| distance < near) {
                best = Some((distance, side));
            }
        }
        best.map(|(_, side)| side)
    }

    /// The byte a panel point lands on in a region, clamped to its lines.
    pub fn offset_at(&self, area: usize, x: i32, y: i32) -> u16 {
        if area == 1 {
            self.glyph_offset_at(x, y)
        } else {
            self.wrap_offset_at(x, y)
        }
    }

    /// The byte a panel point lands on inside the wrap region, clamped to its lines.
    pub fn wrap_offset_at(&self, x: i32, y: i32) -> u16 {
        let area = self.scroll.areas()[0];
        let line_h = i32::from(self.line_px(0)).max(1);
        let top = area.rect.y - i32::from(area.offset);
        let last = i32::from(self.text.line_count).saturating_sub(1);
        let index = usize::try_from(((y - top) / line_h).clamp(0, last)).unwrap_or(0);
        let line = self.text.lines[index];
        let (start, end) = (usize::from(line.start), usize::from(line.end));
        let metrics = FontMetrics::at(u16::from(WRAP_PX));
        let mut pen = area.rect.x;
        let mut at = start;
        let run = self.text.bytes().get(start..end).unwrap_or(b"");
        for ch in core::str::from_utf8(run).unwrap_or("").chars() {
            let advance = metrics.advance(ch) as i32;
            if x < pen + advance / 2 {
                return at as u16;
            }
            pen += advance;
            at += ch.len_utf8();
        }
        end as u16
    }

    /// The byte a panel point lands on inside the glyph region, clamped to its rows.
    pub fn glyph_offset_at(&self, x: i32, y: i32) -> u16 {
        let area = self.scroll.areas()[1];
        let line_h = i32::from(self.line_px(1)).max(1);
        let top = area.rect.y - i32::from(area.offset);
        let last = i32::try_from(TEXT_ROWS.saturating_sub(1)).unwrap_or(i32::MAX);
        let index = usize::try_from(((y - top) / line_h).clamp(0, last)).unwrap_or(0);
        let row = ROWS[index];
        let mut pen = area.rect.x;
        let mut at = usize::from(GLYPH_BASES[index]);
        let metrics = FontMetrics::at(u16::from(GLYPH_PX));
        for ch in core::str::from_utf8(row).unwrap_or("").chars() {
            let advance = metrics.advance(ch) as i32;
            if x < pen + advance / 2 {
                return at as u16;
            }
            pen += advance;
            at += ch.len_utf8();
        }
        at as u16
    }

    /// The action bar's whole strip: its three buttons and the gaps between them, so a press
    /// that lands between two buttons still belongs to the bar.
    pub fn bar_rect(&self, layout: &Layout) -> Option<Rect> {
        [
            SelectionAction::Copy,
            SelectionAction::SelectAll,
            SelectionAction::Cancel,
        ]
        .into_iter()
        .filter_map(|action| layout.rect(action.tag()))
        .reduce(|a, b| {
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            Rect::new(
                x,
                y,
                a.right().max(b.right()) - x,
                a.bottom().max(b.bottom()) - y,
            )
        })
    }

    /// The selected bytes on the device clipboard, when there are any. Copying a read-only
    /// block closes the bar: the text is still there, but the action is done.
    pub fn copy(&mut self) -> Option<BusinessIntent> {
        let intent = copy_intent(self.session.selected(self.active_doc())?);
        self.session.clear();
        Some(intent)
    }

    /// Pulls the owning region along while a dragged selection rests at its edge, then pins
    /// the focus to the line that just arrived. The ends are clamped, so holding past the
    /// last line parks there instead of bouncing.
    pub fn auto_scroll(&mut self, step_ms: u16) {
        let area = self.scroll.areas()[self.active];
        let Some(step) = self.session.edge_step(area.rect, step_ms) else {
            return;
        };
        let line = i32::from(self.line_px(self.active));
        let offset = i32::from(area.offset);
        let target = (offset + i32::from(step) * line).clamp(0, i32::from(area.max()));
        if target == offset {
            return;
        }
        let area_index = u8::try_from(self.active).unwrap_or(0);
        self.scroll
            .drag(area_index, i16::try_from(target - offset).unwrap_or(0));
        if let Some((x, y)) = self.session.point() {
            self.session.drag(self.offset_at(self.active, x, y));
        }
    }

    /// Counts a resting press down to a live hold: at the threshold the region lets go of the
    /// finger and the word under it opens, so the same gesture can go on to drag the selection.
    pub fn hold_tick(&mut self, step_ms: u16) {
        let Some(mut hold) = self.hold else {
            return;
        };
        hold.ms = hold.ms.saturating_add(step_ms);
        if hold.ms < HOLD_MS {
            self.hold = Some(hold);
            return;
        }
        self.hold = None;
        let Some(area) = self.scroll.area_at(hold.x, hold.y) else {
            return;
        };
        let area = usize::from(area);
        let at = self.offset_at(area, hold.x, hold.y);
        if !self.begin_selection(area, at) {
            // Nothing to select: leave the box claimed so the lift's long press still runs.
            return;
        }
        self.scroll.let_go(hold.id);
        self.active = area;
        self.live = Some(hold.id);
    }
}

/// The finger a release event belongs to: a tap, a swipe, or a long press.
pub fn release_id(event: GestureEvent) -> Option<u8> {
    match event {
        GestureEvent::Tap { id, .. }
        | GestureEvent::Swipe { id, .. }
        | GestureEvent::LongPress { id, .. } => Some(id),
        _ => None,
    }
}

pub fn wrap_line_px() -> i16 {
    let height = typeset::line_height(FontMetrics::at(u16::from(WRAP_PX)));
    i16::try_from(height).unwrap_or(i16::MAX)
}

/// The content point of a paragraph byte offset: the pen inside its line and the line's top.
pub fn wrap_point_of(lines: &[TextLine], line_h: i32, offset: u16) -> (i32, i32) {
    wrap_point_of_in(WRAP_RUN, lines, line_h, offset)
}

/// The same point measured in an arbitrary document window.
pub fn wrap_point_of_in(text: &[u8], lines: &[TextLine], line_h: i32, offset: u16) -> (i32, i32) {
    if lines.is_empty() {
        return (0, 0);
    }
    let metrics = FontMetrics::at(u16::from(WRAP_PX));
    let mut picked = lines.len().saturating_sub(1);
    for (index, line) in lines.iter().enumerate() {
        if offset <= line.end {
            picked = index;
            break;
        }
    }
    let line = lines[picked];
    let start = usize::from(line.start);
    let end = usize::from(offset).clamp(start, usize::from(line.end));
    let run = text.get(start..end).unwrap_or(b"");
    let mut pen = 0i32;
    for ch in core::str::from_utf8(run).unwrap_or("").chars() {
        pen += metrics.advance(ch) as i32;
    }
    (pen, picked as i32 * line_h)
}

/// The content point of a glyph-document byte offset: the pen inside its row and the row's
/// top. An offset on a separator sits at the end of the row it closes.
pub fn glyph_point_of(offset: u16) -> (i32, i32) {
    let at = usize::from(offset);
    let mut picked = TEXT_ROWS.saturating_sub(1);
    for (index, row) in ROWS.iter().enumerate() {
        if at <= usize::from(GLYPH_BASES[index]) + row.len() {
            picked = index;
            break;
        }
    }
    let row = ROWS[picked];
    let base = usize::from(GLYPH_BASES[picked]);
    let end = at.clamp(base, base + row.len());
    let metrics = FontMetrics::at(u16::from(GLYPH_PX));
    let mut pen = 0i32;
    for ch in core::str::from_utf8(&row[..end - base])
        .unwrap_or("")
        .chars()
    {
        pen += metrics.advance(ch) as i32;
    }
    (pen, picked as i32 * i32::from(GLYPH_PX))
}

pub fn glyph_points(sel: Selection) -> [(i16, i16); 2] {
    let (sx, sy) = glyph_point_of(sel.start() as u16);
    let (ex, ey) = glyph_point_of(sel.end() as u16);
    [(sx as i16, sy as i16), (ex as i16, ey as i16)]
}

pub fn text_layout(width: i32) -> TextContent {
    let mut text = TextContent::default();
    text.load_specimen(width);
    text
}

pub fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let text = &snapshot.pages.text;
    let window = &text.window[..usize::from(text.window_len).min(TEXT_WINDOW_BYTES)];
    let accent = crate::shared::page::theme(snapshot).accent;
    let selection = text.selection.filter(|sel| !sel.is_empty());
    let wrap_selection = if text.active == 0 { selection } else { None };
    let glyph_selection = if text.active == 1 { selection } else { None };
    let lang = snapshot.lang;
    let bar = selection.map(|_| {
        CopyBar::new(
            [
                Msg::Copy.bytes(lang),
                Msg::SelectAll.bytes(lang),
                Msg::Cancel.bytes(lang),
            ],
            0,
        )
    });
    let handles = selection.map(|sel| {
        if text.active == 1 {
            SelectionHandles::new(glyph_points(sel), i16::from(GLYPH_PX), accent)
        } else {
            let lines = &text.lines[..usize::from(text.line_count)];
            let line_h = i32::from(wrap_line_px()).max(1);
            let (sx, sy) = wrap_point_of_in(window, lines, line_h, sel.start() as u16);
            let (ex, ey) = wrap_point_of_in(window, lines, line_h, sel.end() as u16);
            SelectionHandles::new(
                [(sx as i16, sy as i16), (ex as i16, ey as i16)],
                line_h as i16,
                accent,
            )
        }
    });
    let wrap_handles = if text.active == 0 { handles } else { None };
    let glyph_handles = if text.active == 1 { handles } else { None };
    let back = Either::new(
        text.file,
        Button::new(Msg::PageFiles.bytes(lang))
            .kind(ButtonKind::Text)
            .tag(TAG_FILES),
        (),
    );
    Body((
        back,
        Coverage(*text),
        Region::new(
            WRAP,
            b"WRAP",
            snapshot.pages.scroll.areas[0],
            (
                Each::new(
                    text.lines[..usize::from(text.line_count)]
                        .iter()
                        .enumerate(),
                    move |(index, line): (usize, &TextLine)| WrapLine {
                        run: window
                            .get(usize::from(line.start)..usize::from(line.end))
                            .unwrap_or(b""),
                        width: width_of(line.width),
                        base: line.start,
                        selection: wrap_selection,
                        first: index == 0,
                        accent,
                    },
                ),
                wrap_handles,
            ),
        ),
        Region::new(
            GLYPHS,
            b"GLYPHS",
            snapshot.pages.scroll.areas[1],
            (
                Each::new(
                    ROWS.iter().copied().zip(text.rows).enumerate(),
                    move |(index, (row, width)): (usize, (&'static [u8], u16))| {
                        FitWidth(
                            SelectableText::new(
                                row,
                                usize::from(GLYPH_BASES[index]),
                                Style::new().nowrap().width(width_of(width)),
                            )
                            .selection(glyph_selection),
                            width_of(width),
                        )
                    },
                ),
                glyph_handles,
            ),
        ),
        bar,
    ))
}

pub struct Coverage(TextSnapshot);

impl Widget for Coverage {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let text = self.0;
        let mut buf = [0u8; 96];
        let mut n = append(&mut buf, 0, b"TEXT 12+24PX 6/12 ASCII ");
        let ascii: &[u8] = if text.ascii { b"95/95" } else { b"---" };
        n = append(&mut buf, n, ascii);
        n = append(&mut buf, n, b" MISS ");
        n = append(&mut buf, n, &format_u16(text.missing));
        if text.file {
            n = append(&mut buf, n, b" READ P");
            n = append(&mut buf, n, &format_u16(text.page));
            if text.more {
                n = append(&mut buf, n, b"+");
            }
            if text.limited {
                n = append(&mut buf, n, b" LIMIT");
            }
        }
        ui.text(&buf[..n], Style::new().nowrap())
    }
}

pub struct WrapLine<'a> {
    pub run: &'a [u8],
    pub width: i16,
    pub base: u16,
    pub selection: Option<Selection>,
    pub first: bool,
    pub accent: Color,
}

impl Widget for WrapLine<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let mut style = Style::new()
            .nowrap()
            .width(self.width)
            .font_size(Length::Px(i16::from(WRAP_PX)));
        if self.first {
            style = style.font_weight(FontWeight::Bold).underline();
        }
        let mut text =
            SelectableText::new(self.run, usize::from(self.base), style).selection(self.selection);
        if self.first {
            text = text.lead(6, self.accent);
        }
        let id = Widget::build(text, ui);
        let limit = i16::try_from(ui.content_width()).unwrap_or(i16::MAX);
        let width = self.width.min(limit);
        ui.update_style(id, |style| style.width = Length::Px(width));
        id
    }
}

/// Clamps a run's fixed snapshot width to the screen's content width.
pub struct FitWidth<W>(W, i16);

impl<W: Widget> Widget for FitWidth<W> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = self.0.build(ui);
        let limit = i16::try_from(ui.content_width()).unwrap_or(i16::MAX);
        let width = self.1.min(limit);
        ui.update_style(id, |style| style.width = Length::Px(width));
        id
    }
}

/// One region: a fixed header, then the scroll box and its gutter. The region columns grow by
/// `basis(0)` so two of them split the leftover evenly instead of by their content heights.
pub struct Region<C> {
    pub id: ScrollId,
    pub label: &'static [u8],
    pub view: ScrollAreaViewData,
    pub children: C,
}

impl<C> Region<C> {
    pub const fn new(
        id: ScrollId,
        label: &'static [u8],
        view: ScrollAreaViewData,
        children: C,
    ) -> Self {
        Self {
            id,
            label,
            view,
            children,
        }
    }
}

impl<C: Children> Widget for Region<C> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let Self {
            id,
            label,
            view,
            children,
        } = self;
        ui.column(Style::new().grow(1).basis(0).stretch().gap(1), |ui| {
            header(ui, label, view);
            ui.row(Style::new().grow(1).basis(0).stretch().gap(BAR), |ui| {
                ui.scroll(
                    Style::new()
                        .grow(1)
                        .basis(0)
                        .scroll_area(id)
                        .scroll_offset(view.offset),
                    |ui| children.build(ui),
                );
                ui.stack(Style::new().width(BAR), |ui| bar(ui, view));
            });
        })
    }
}

pub fn width_of(width: u16) -> i16 {
    i16::try_from(width).unwrap_or(i16::MAX)
}

pub fn header(ui: &mut Ui<'_, '_>, label: &[u8], view: ScrollAreaViewData) {
    let mut buf = [0u8; 24];
    let mut n = append(&mut buf, 0, label);
    n = append(&mut buf, n, b" ");
    let offset = u16::try_from(view.offset.max(0)).unwrap_or(0);
    n = append(&mut buf, n, &format_u16(offset));
    n = append(&mut buf, n, b"/");
    let max = u16::try_from(view.max).unwrap_or(0);
    n = append(&mut buf, n, &format_u16(max));
    ui.text(&buf[..n], Style::new().nowrap());
}

pub fn append(buf: &mut [u8], n: usize, part: &[u8]) -> usize {
    let take = part.len().min(buf.len().saturating_sub(n));
    buf[n..n + take].copy_from_slice(&part[..take]);
    n + take
}

/// The wrap region's paragraph. The vector cutter reads `vector-sample.txt`, which now only
/// lists the glyphs the UI needs.
pub const WRAP_RUN: &[u8] = include_bytes!("../../../../assets/font/text-specimen.txt");

/// The page's standing rows, one per line the panel has room for. Widths are asserted in
/// `tests.rs`.
pub const ROWS: [&[u8]; TEXT_ROWS] = [
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZ",
    b"abcdefghijklmnopqrstuvwxyz",
    b"0123456789 `~!@#$%^&*()",
    b"_+-=[]{}|\\;:'\",<.>/?   ",
    "i=6 M=6 W=6 0=6 中=12 ，=12 …=12".as_bytes(),
    b"iiiiiiiiiiiiiiiiiiii|",
    b"MMMMMMMMMMMMMMMMMMMM|",
    b"00000000000000000000|",
    "中文中文中文中文中文|".as_bytes(),
    "简体：中文网络设置测试无线路由器".as_bytes(),
    "繁體：中文網路設定測試無線路由器".as_bytes(),
    "繁體：臺灣中華電信我的最愛分享".as_bytes(),
    "混合：中A文B中C文D 12345 abc".as_bytes(),
    "标点：，。！？；：、“”‘’《》…—·「」（）：".as_bytes(),
    "希腊 αβγδε 西里尔 абвгд".as_bytes(),
    "假名 あいうえお アイウエオ".as_bytes(),
    "符号 □=缺 …=省略 ←↑→↓ ┌─┐".as_bytes(),
    "漢字：中文繁體简体 网络網路 成功".as_bytes(),
];

/// The glyph rows as one document: rows separated by a newline, so a selection that crosses
/// a row copies the break with it.
pub const GLYPH_BYTES: usize = {
    let mut bytes = 0;
    let mut row = 0;
    while row < TEXT_ROWS {
        bytes += ROWS[row].len();
        if row + 1 < TEXT_ROWS {
            bytes += 1;
        }
        row += 1;
    }
    bytes
};

/// Each row's first byte inside [`GLYPH_DOC`].
pub const GLYPH_BASES: [u16; TEXT_ROWS] = {
    let mut bases = [0u16; TEXT_ROWS];
    let mut at = 0u16;
    let mut row = 0;
    while row < TEXT_ROWS {
        bases[row] = at;
        at += ROWS[row].len() as u16 + 1;
        row += 1;
    }
    bases
};

pub const GLYPH_DOC: [u8; GLYPH_BYTES] = {
    let mut doc = [0u8; GLYPH_BYTES];
    let mut at = 0;
    let mut row = 0;
    while row < TEXT_ROWS {
        let bytes = ROWS[row];
        let mut index = 0;
        while index < bytes.len() {
            doc[at] = bytes[index];
            at += 1;
            index += 1;
        }
        if row + 1 < TEXT_ROWS {
            doc[at] = b'\n';
            at += 1;
        }
        row += 1;
    }
    doc
};

pub fn ascii_complete(face: &Face) -> bool {
    (0x20..=0x7E).all(|code| face.has(char::from_u32(code).expect("ascii")))
}

pub fn missing(face: &Face) -> u16 {
    let mut count = 0u16;
    for run in ROWS.iter().copied().chain([WRAP_RUN]) {
        count = count.saturating_add(missing_of(face, run));
    }
    count
}

pub fn missing_of(face: &Face, run: &[u8]) -> u16 {
    let mut count = 0u16;
    for ch in core::str::from_utf8(run).unwrap_or_default().chars() {
        if !ch.is_control() && !face.has(ch) {
            count = count.saturating_add(1);
        }
    }
    count
}
