//! The Text page: the face's coverage, a wrapped paragraph, and the glyph rows — the last two as
//! independent scroll regions. Both are measured once at construction and broken once, so a
//! frame never walks the face again. A finger drags a region live; the lift flings it.

#[cfg(test)]
mod tests;

use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::snapshot::{
    FrameSnapshot, PageSnapshot, ScrollAreaViewData, ScrollFrame, TEXT_AREAS, TEXT_LINES,
    TEXT_ROWS, TextLine, TextSnapshot,
};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::scroll::REPAINT_MS;
use crate::shared::ui::scroll::{
    BAR, Drag, ScrollConfig, ScrollState, lift, swipe_lines, thumb as scroll_thumb,
};
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::font::{Face, Metrics as FontMetrics};
use iot_core::ui::text::format_u16;
use iot_core::ui::{Color, FontWeight, Length, Rect, RunStyle, ScrollId, Style, Ui};

use super::{PageDescriptor, Repaint};

/// The wrap region is the vector face's sample: outlines at this size, the standing rows and
/// the coverage line stay in the 12 px bitmap table.
const WRAP_PX: u8 = 24;

const WRAP: ScrollId = ScrollId::new(1);
const GLYPHS: ScrollId = ScrollId::new(2);
const AREAS: [ScrollId; TEXT_AREAS] = [WRAP, GLYPHS];

/// The page's one switch for both regions: whether an edge gives, and whether a thumb is
/// drawn. Both are layout-neutral, so flipping either needs no re-measure.
const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: true,
    pull: 0,
};

/// The region header above a box: one 12 px line and the row gap under it.
const HEADER_PX: i32 = 13;
/// The gutter beside a box: the air and the thumb.
const GUTTER_PX: i32 = 2 * BAR as i32;

/// What one swipe asks of a scroll region: which region, how many lines, and the release speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextIntent {
    /// A finger landed in a region: the region is now held.
    Press { id: u8, area: u8, y: i16 },
    /// That finger moved, in panel pixels.
    Drag { id: u8, x: u16, y: u16, at_ms: u32 },
    /// The lift. Falls back to `lines`/`speed` without a drag sample; `at_ms` is `None` for a hold.
    Release {
        id: u8,
        area: u8,
        lines: i8,
        speed: u16,
        at_ms: Option<u32>,
    },
    #[cfg(test)]
    Scroll { area: u8, lines: i8, speed: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct TextContent {
    lines: [TextLine; TEXT_LINES],
    line_count: u8,
    rows: [u16; TEXT_ROWS],
    missing: u16,
    ascii: bool,
}

impl TextContent {
    fn published(self) -> TextSnapshot {
        TextSnapshot {
            lines: self.lines,
            line_count: self.line_count,
            rows: self.rows,
            missing: self.missing,
            ascii: self.ascii,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPage {
    scroll: ScrollState<TEXT_AREAS>,
    text: TextContent,
    drag: [Option<Drag>; TEXT_AREAS],
}

impl Default for TextPage {
    fn default() -> Self {
        // The region's width does not depend on its content, so one empty pass finds it and
        // the second pass measures the runs that width broke.
        let width = {
            let mut ui = headless();
            declare(&FrameSnapshot::default(), &mut ui);
            finish(&mut ui);
            ui.scroll_info(WRAP).map_or(0, |area| area.rect.w)
        };
        let text = text_layout(width);
        let mut snapshot = FrameSnapshot::default();
        snapshot.pages.text = text.published();
        let mut ui = headless();
        declare(&snapshot, &mut ui);
        finish(&mut ui);
        let mut scroll = ScrollState::default();
        scroll.measure(&ui, AREAS, SCROLL);
        scroll.set_line_px(0, wrap_line_px());
        Self {
            scroll,
            text,
            drag: [None; TEXT_AREAS],
        }
    }
}

impl super::Service for TextPage {}

impl TextPage {
    /// The two regions as the frame carries them, with the header and gutter this page draws.
    pub(crate) fn frame(&self) -> ScrollFrame {
        let config = self.scroll.config();
        let views = self.scroll.areas().map(|area| {
            let max = area.max();
            let rect = area.rect;
            ScrollAreaViewData {
                rect,
                header: Rect::new(rect.x, rect.y - HEADER_PX, rect.w + GUTTER_PX, HEADER_PX),
                gutter: Rect::new(
                    rect.right() + i32::from(BAR),
                    rect.y,
                    i32::from(BAR),
                    rect.h,
                ),
                offset: area.offset,
                max,
                bar: config.bar && max > 0,
            }
        });
        ScrollFrame::new(&views, self.scroll.moving())
    }

    /// Binds `id` to `area` at `y`. A drag whose press was lost claims at the current point,
    /// so the region starts under the finger instead of jumping by the missing samples.
    fn claim(&mut self, id: u8, area: u8, y: i16, at_ms: u32) -> bool {
        let slot = usize::from(area).min(TEXT_AREAS - 1);
        if self.drag[slot].is_some() {
            return false;
        }
        self.scroll.drag(area, 0);
        self.drag[slot] = Some(Drag::new(id, area, y, at_ms));
        true
    }

    /// The region a held finger claimed, wherever it has since moved to.
    fn tracked(&self, id: u8) -> Option<u8> {
        self.drag
            .iter()
            .flatten()
            .find(|drag| drag.id == id)
            .map(|drag| drag.area)
    }

    pub(super) fn handle(&mut self, intent: TextIntent) {
        match intent {
            TextIntent::Press { id, area, y } => {
                // A region already held keeps the finger it has; a third finger finds no
                // region to claim and moves nothing.
                self.claim(id, area, y, 0);
            }
            TextIntent::Drag { id, x, y, at_ms } => {
                let y = i16::try_from(y).unwrap_or(i16::MAX);
                let Some(drag) = self.drag.iter_mut().flatten().find(|drag| drag.id == id) else {
                    if let Some(area) = self.scroll.area_at(i32::from(x), i32::from(y)) {
                        self.claim(id, area, y, at_ms);
                    }
                    return;
                };
                let delta = drag.step(y, at_ms);
                self.scroll.drag(drag.area, delta);
            }
            TextIntent::Release {
                id,
                area,
                lines,
                speed,
                at_ms,
            } => {
                for slot in &mut self.drag {
                    if let Some((area, speed)) = lift(slot, id, at_ms) {
                        self.scroll.fling(area, speed);
                        return;
                    }
                }
                self.scroll
                    .scroll(area, lines, if lines == 0 { 0 } else { speed });
            }
            #[cfg(test)]
            TextIntent::Scroll { area, lines, speed } => {
                self.scroll.scroll(area, lines, speed);
            }
        }
    }

    /// The intent this page's own scroll boxes claim from one input event.
    fn sample(&self, op: &InputIntent) -> Option<TextIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                let area = self.scroll.area_at(i32::from(x), i32::from(y))?;
                Some(TextIntent::Press {
                    id,
                    area,
                    y: i16::try_from(y).unwrap_or(i16::MAX),
                })
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                Some(TextIntent::Drag { id, x, y, at_ms })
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
                let area = self
                    .tracked(id)
                    .or_else(|| self.scroll.area_at(i32::from(x), i32::from(y)))?;
                Some(TextIntent::Release {
                    id,
                    area,
                    lines,
                    speed,
                    at_ms: Some(at_ms),
                })
            }
            InputEvent::Gesture(GestureEvent::Tap {
                id, x, y, at_ms, ..
            }) => {
                let area = self
                    .tracked(id)
                    .or_else(|| self.scroll.area_at(i32::from(x), i32::from(y)))?;
                Some(TextIntent::Release {
                    id,
                    area,
                    lines: 0,
                    speed: 0,
                    at_ms: Some(at_ms),
                })
            }
            InputEvent::Gesture(GestureEvent::LongPress { id, x, y, .. }) => {
                let area = self
                    .tracked(id)
                    .or_else(|| self.scroll.area_at(i32::from(x), i32::from(y)))?;
                Some(TextIntent::Release {
                    id,
                    area,
                    lines: 0,
                    speed: 0,
                    // A hold is not a flick: whatever the drag tail last measured is older
                    // than the long-press threshold by definition.
                    at_ms: None,
                })
            }
            _ => None,
        }
    }
}

impl super::LocalPage for TextPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        _layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        // A touch on a moving box stops it; the regions have no controls to tap.
        if let InputEvent::Gesture(GestureEvent::Press { .. }) = op.event {
            self.scroll.stop();
        }
        if let Some(intent) = self.sample(op) {
            self.handle(intent);
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.text.lines = self.text.lines;
        pages.text.line_count = self.text.line_count;
        pages.text.rows = self.text.rows;
        pages.text.missing = self.text.missing;
        pages.text.ascii = self.text.ascii;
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
        self.scroll.tick(step_ms);
    }

    fn on_leave(&mut self) {
        self.scroll.reset();
        self.drag = [None; TEXT_AREAS];
    }
}

fn wrap_line_px() -> i16 {
    let height = iot_core::ui::typeset::line_height(FontMetrics::at(u16::from(WRAP_PX)));
    i16::try_from(height).unwrap_or(i16::MAX)
}

fn text_layout(width: i32) -> TextContent {
    let face = Face::new();
    let width = usize::try_from(width.max(1)).unwrap_or(1);
    let paragraph = iot_core::ui::typeset::wrap(
        WRAP_RUN,
        width,
        TEXT_LINES,
        FontMetrics::at(u16::from(WRAP_PX)),
    );
    let mut text = TextContent::default();
    for (slot, line) in text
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
    text.line_count = paragraph.count as u8;
    for (slot, row) in text.rows.iter_mut().zip(ROWS) {
        *slot = face.measure(row) as u16;
    }
    text.missing = missing(&face);
    text.ascii = ascii_complete(&face);
    text
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let text = snapshot.pages.text;
    crate::shared::page::body(ui, |ui| {
        coverage(ui, text);
        region(ui, WRAP, b"WRAP", snapshot.pages.scroll.areas[0], |ui| {
            let accent = ui.color(Color::rgb(0xE0, 0x40, 0x40));
            for (index, line) in text.lines[..usize::from(text.line_count)]
                .iter()
                .enumerate()
            {
                let run = &WRAP_RUN[usize::from(line.start)..usize::from(line.end)];
                let mut style = Style::new()
                    .nowrap()
                    .width(width_of(line.width))
                    .font_size(Length::Px(i16::from(WRAP_PX)));
                if index == 0 {
                    style = style.font_weight(FontWeight::Bold).underline();
                }
                let id = ui.text(run, style);
                if index == 0 {
                    ui.span(
                        id,
                        0,
                        6,
                        RunStyle::default().color(accent).decoration_color(accent),
                    );
                }
            }
        });
        region(
            ui,
            GLYPHS,
            b"GLYPHS",
            snapshot.pages.scroll.areas[1],
            |ui| {
                for (row, width) in ROWS.iter().zip(text.rows) {
                    ui.text(row, Style::new().nowrap().width(width_of(width)));
                }
            },
        );
    });
}

fn width_of(width: u16) -> i16 {
    i16::try_from(width).unwrap_or(i16::MAX)
}

fn coverage(ui: &mut Ui<'_, '_>, text: TextSnapshot) {
    let mut buf = [0u8; 48];
    let mut digits = [0u8; 6];
    let mut n = append(&mut buf, 0, b"TEXT 12+24PX 6/12 ASCII ");
    let ascii: &[u8] = if text.ascii { b"95/95" } else { b"---" };
    n = append(&mut buf, n, ascii);
    n = append(&mut buf, n, b" MISS ");
    n = append(&mut buf, n, format_u16(text.missing, &mut digits));
    ui.text(&buf[..n], Style::new().nowrap());
}

/// One region: a fixed header, then the scroll box and its gutter. The region columns grow by
/// `basis(0)` so two of them split the leftover evenly instead of by their content heights.
fn region(
    ui: &mut Ui<'_, '_>,
    id: ScrollId,
    label: &[u8],
    view: ScrollAreaViewData,
    body: impl FnOnce(&mut Ui<'_, '_>),
) {
    ui.column(Style::new().grow(1).basis(0).stretch().gap(1), |ui| {
        header(ui, label, view);
        ui.row(Style::new().grow(1).basis(0).stretch().gap(BAR), |ui| {
            ui.scroll(
                Style::new()
                    .grow(1)
                    .basis(0)
                    .scroll_area(id)
                    .scroll_offset(view.offset),
                body,
            );
            ui.stack(Style::new().width(BAR), |ui| {
                if view.bar {
                    thumb(ui, view);
                }
            });
        });
    });
}

fn header(ui: &mut Ui<'_, '_>, label: &[u8], view: ScrollAreaViewData) {
    let mut buf = [0u8; 24];
    let mut digits = [0u8; 6];
    let mut n = append(&mut buf, 0, label);
    n = append(&mut buf, n, b" ");
    let offset = u16::try_from(view.offset.max(0)).unwrap_or(0);
    n = append(&mut buf, n, format_u16(offset, &mut digits));
    n = append(&mut buf, n, b"/");
    let max = u16::try_from(view.max).unwrap_or(0);
    n = append(&mut buf, n, format_u16(max, &mut digits));
    ui.text(&buf[..n], Style::new().nowrap());
}

/// A thumb beside the scroll box: its length is the viewport's share of the content, and its
/// position is the offset's share of the travel. A bordered 2 px box reads solid.
fn thumb(ui: &mut Ui<'_, '_>, view: ScrollAreaViewData) {
    if let Some((top, height)) = scroll_thumb(
        view.rect.h,
        view.offset,
        view.max,
        crate::shared::ui::scroll::MIN_THUMB,
    ) {
        ui.node(
            Style::new()
                .absolute()
                .top(top)
                .width(BAR)
                .height(height)
                .bordered(),
        );
    }
}

fn append(buf: &mut [u8], n: usize, part: &[u8]) -> usize {
    let take = part.len().min(buf.len().saturating_sub(n));
    buf[n..n + take].copy_from_slice(&part[..take]);
    n + take
}

/// The wrap region's paragraph. The vector cutter reads `vector-sample.txt`, which now only
/// lists the glyphs the UI needs.
const WRAP_RUN: &[u8] = include_bytes!("../../../../core/assets/font/text-specimen.txt");

/// The page's standing rows, one per line the panel has room for. Widths are asserted in
/// `tests.rs`.
const ROWS: [&[u8]; TEXT_ROWS] = [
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

fn ascii_complete(face: &Face) -> bool {
    (0x20..=0x7E).all(|code| face.has(char::from_u32(code).expect("ascii")))
}

fn missing(face: &Face) -> u16 {
    let mut count = 0u16;
    for run in ROWS.iter().copied().chain([WRAP_RUN]) {
        for ch in core::str::from_utf8(run).unwrap_or_default().chars() {
            if !ch.is_control() && !face.has(ch) {
                count = count.saturating_add(1);
            }
        }
    }
    count
}
