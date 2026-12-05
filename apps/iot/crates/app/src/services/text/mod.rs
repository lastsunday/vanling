//! The Text page: the face's coverage, a wrapped paragraph, and the glyph rows — the last two as
//! independent scroll regions. Both are measured once at construction and broken once, so a
//! frame never walks the face again. A finger drags a region live; the lift flings it.

#[cfg(test)]
mod tests;

use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::{DeviceState, ScrollBarMode};
use crate::shared::page::Body;
use crate::shared::snapshot::{
    FrameSnapshot, PageContext, PageSnapshot, ScrollAreaViewData, ScrollFrame, TEXT_AREAS,
    TEXT_LINES, TEXT_ROWS, TextLine, TextSnapshot,
};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::interaction::scroll::{BAR, Scroll, ScrollConfig, thumb as scroll_thumb};
use iot_core::ui::font::{Face, Metrics as FontMetrics};
use iot_core::ui::text::format_u16;
use iot_core::ui::{
    Children, Color, Each, FontWeight, Length, NodeId, RunStyle, Screen, ScrollId, Style, Text, Ui,
    Widget,
};

use super::PageDescriptor;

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
    bar: ScrollBarMode::Auto,
    pull: 0,
};

/// The region header above a box: one 12 px line and the row gap under it.
const HEADER_PX: i32 = iot_core::ui::panel::ROW_PITCH as i32;

const _: () = assert!(HEADER_PX == 13);
/// The gutter beside a box: the air and the thumb.
const GUTTER_PX: i32 = 2 * BAR as i32;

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
    scroll: Scroll<TEXT_AREAS>,
    text: TextContent,
}

impl Default for TextPage {
    fn default() -> Self {
        // The region's width does not depend on its content, so one empty pass finds it and
        // the second pass measures the runs that width broke.
        let width = {
            let snapshot = FrameSnapshot::default();
            let mut ui = headless();
            declare(&PageContext::new(&snapshot, Screen::default())).build(&mut ui);
            finish(&mut ui);
            ui.scroll_info(WRAP).map_or(0, |area| area.rect.w)
        };
        let text = text_layout(width);
        let mut snapshot = FrameSnapshot::default();
        snapshot.pages.text = text.published();
        let mut ui = headless();
        declare(&PageContext::new(&snapshot, Screen::default())).build(&mut ui);
        finish(&mut ui);
        let mut scroll = Scroll::default();
        scroll.measure(&ui, AREAS, SCROLL);
        scroll.set_line_px(0, wrap_line_px());
        Self { scroll, text }
    }
}

impl super::Service for TextPage {}

impl super::LocalPage for TextPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &iot_core::ui::Layout,
    ) -> Option<BusinessIntent> {
        // The regions have no controls to tap: the box takes every finger and every lift.
        self.scroll.feed(op, layout, None);
        None
    }

    fn frame(&self) -> ScrollFrame {
        let mode = self.scroll.config().bar;
        let show = self.scroll.bar_visible(mode);
        let views = self
            .scroll
            .areas()
            .map(|area| ScrollAreaViewData::with_header(area, show, HEADER_PX, GUTTER_PX));
        ScrollFrame::new(&views, self.scroll.moving()).with_bar(mode, self.scroll.bar_active())
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.text = self.text.published();
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view)
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
    }

    fn on_leave(&mut self) {
        self.scroll.reset();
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

fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let text = &snapshot.pages.text;
    let accent = Color::rgb(0xE0, 0x40, 0x40);
    Body((
        Coverage(*text),
        Region::new(
            WRAP,
            b"WRAP",
            snapshot.pages.scroll.areas[0],
            Each::new(
                text.lines[..usize::from(text.line_count)]
                    .iter()
                    .enumerate(),
                move |(index, line): (usize, &TextLine)| WrapLine {
                    run: &WRAP_RUN[usize::from(line.start)..usize::from(line.end)],
                    width: width_of(line.width),
                    first: index == 0,
                    accent,
                },
            ),
        ),
        Region::new(
            GLYPHS,
            b"GLYPHS",
            snapshot.pages.scroll.areas[1],
            Each::new(
                ROWS.iter().copied().zip(text.rows),
                |(row, width): (&'static [u8], u16)| {
                    Text::new(row, Style::new().nowrap().width(width_of(width)))
                },
            ),
        ),
    ))
}

struct Coverage(TextSnapshot);

impl Widget for Coverage {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let text = self.0;
        let mut buf = [0u8; 48];
        let mut n = append(&mut buf, 0, b"TEXT 12+24PX 6/12 ASCII ");
        let ascii: &[u8] = if text.ascii { b"95/95" } else { b"---" };
        n = append(&mut buf, n, ascii);
        n = append(&mut buf, n, b" MISS ");
        n = append(&mut buf, n, &format_u16(text.missing));
        ui.text(&buf[..n], Style::new().nowrap())
    }
}

struct WrapLine<'a> {
    run: &'a [u8],
    width: i16,
    first: bool,
    accent: Color,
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
        let id = ui.text(self.run, style);
        if self.first {
            let accent = ui.color(self.accent);
            ui.span(
                id,
                0,
                6,
                RunStyle::default().color(accent).decoration_color(accent),
            );
        }
        id
    }
}

/// One region: a fixed header, then the scroll box and its gutter. The region columns grow by
/// `basis(0)` so two of them split the leftover evenly instead of by their content heights.
struct Region<C> {
    id: ScrollId,
    label: &'static [u8],
    view: ScrollAreaViewData,
    children: C,
}

impl<C> Region<C> {
    const fn new(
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
                ui.stack(Style::new().width(BAR), |ui| {
                    if view.bar {
                        thumb(ui, view);
                    }
                });
            });
        })
    }
}

fn width_of(width: u16) -> i16 {
    i16::try_from(width).unwrap_or(i16::MAX)
}

fn header(ui: &mut Ui<'_, '_>, label: &[u8], view: ScrollAreaViewData) {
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

/// A thumb beside the scroll box: its length is the viewport's share of the content, and its
/// position is the offset's share of the travel. A bordered 2 px box reads solid.
fn thumb(ui: &mut Ui<'_, '_>, view: ScrollAreaViewData) {
    if let Some((top, height)) = scroll_thumb(
        view.rect.h,
        view.offset,
        view.max,
        crate::shared::ui::interaction::scroll::MIN_THUMB,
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
