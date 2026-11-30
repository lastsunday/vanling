//! The records-widget page: a tree, a timeline, a year heatmap and a list whose rows move by
//! their handle. Each mark is one canvas slot whose draw and hit test share one geometry.

#[cfg(test)]
mod tests;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Style, Ui};

use crate::shared::gesture;
use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{self, CONTENT_W};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, RecordsSnapshot};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{
    Heatmap, ReorderState, ReorderableList, Timeline, TimelineEntry, TreeRow, TreeView, heatmap,
    reorderable_list, timeline, tree_view,
};

use super::{Descriptor, Repaint};
use crate::shared::scroll::{REPAINT_MS, Scroller};

const TREE_ROWS: usize = 6;
const ENTRY_ROWS: usize = 4;
const LIST_ROWS: usize = 5;

const TREE_DEPTH: [u8; TREE_ROWS] = [0, 1, 1, 0, 1, 1];
const TREE_OPEN: [bool; TREE_ROWS] = [true, false, false, true, false, false];
const TREE_LEAF: [bool; TREE_ROWS] = [false, true, true, false, true, true];
const TREE_LABEL: [Msg; TREE_ROWS] = [
    Msg::Name,
    Msg::Mail,
    Msg::Save,
    Msg::Details,
    Msg::Value,
    Msg::BodyCopy,
];

const TIMES: [&[u8]; ENTRY_ROWS] = [b"09:00", b"10:30", b"12:15", b"18:40"];
const ENTRY_LABEL: [Msg; ENTRY_ROWS] = [Msg::Name, Msg::Mail, Msg::Save, Msg::Details];

const LIST_LABEL: [Msg; LIST_ROWS] = [Msg::Name, Msg::Mail, Msg::Save, Msg::Details, Msg::Value];
const LIST_DETAIL: [Msg; LIST_ROWS] = [
    Msg::Detail,
    Msg::Detail,
    Msg::Detail,
    Msg::Detail,
    Msg::Detail,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RecordsState {
    tree: Option<u8>,
    entry: Option<u8>,
    cell: Option<u16>,
    seed: u16,
}

impl Default for RecordsState {
    fn default() -> Self {
        Self {
            tree: None,
            entry: None,
            cell: None,
            seed: 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordsPage {
    scroll: Scroller,
    reorder: ReorderState<LIST_ROWS>,
    values: RecordsState,
}

impl Default for RecordsPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            reorder: ReorderState::default(),
            values: RecordsState::default(),
        }
    }
}

impl RecordsPage {
    fn snapshot(&self) -> RecordsSnapshot {
        let state = self.values;
        RecordsSnapshot {
            area: self.scroll.view(),
            moving: self.scroll.moving(),
            tree: state.tree,
            entry: state.entry,
            cell: state.cell,
            order: self.reorder.order(),
            lifted: self.reorder.lifted(),
            target: self.reorder.target(),
            seed: state.seed,
        }
    }

    fn tap_tag(&mut self, tag: u16, value: u16) {
        match tag {
            tree_view::TAG if usize::from(value) < TREE_ROWS => {
                self.values.tree = Some(value as u8);
            }
            timeline::TAG if usize::from(value) < ENTRY_ROWS => {
                self.values.entry = Some(value as u8);
            }
            heatmap::TAG if value < heatmap::CELLS => self.values.cell = Some(value),
            _ => {}
        }
    }
}

impl super::Service for RecordsPage {}

impl RecordsPage {
    fn handle(&mut self, intent: GestureIntent) {
        match intent {
            GestureIntent::Tap { tag, value } => {
                if self.reorder.lifted().is_some() {
                    self.reorder.release();
                } else {
                    self.tap_tag(tag, value);
                }
            }
            GestureIntent::Press { id, tag, value, .. } if tag == reorderable_list::TAG => {
                let row = u8::try_from(value).unwrap_or(0).min(LIST_ROWS as u8 - 1);
                self.reorder.press(id, row);
            }
            GestureIntent::Drag { id, y, .. } if self.reorder.holding(id) => {
                self.reorder.drag(id, i32::from(y));
            }
            _ => {}
        }
        self.scroll.apply(intent);
    }
}

impl GestureSource for RecordsPage {
    fn captured(&self, id: u8) -> bool {
        self.reorder.holding(id)
    }

    fn held(&self, op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms })
                if self.reorder.holding(id) =>
            {
                Some(GestureIntent::Drag {
                    id,
                    tag: reorderable_list::TAG,
                    x,
                    y,
                    at_ms,
                })
            }
            InputEvent::Gesture(
                GestureEvent::Tap { id, .. }
                | GestureEvent::Swipe { id, .. }
                | GestureEvent::LongPress { id, .. },
            ) if self.reorder.holding(id) => Some(GestureIntent::Tap {
                tag: reorderable_list::TAG,
                value: 0,
            }),
            _ => None,
        }
    }

    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                let hit = target.control(reorderable_list::TAG)?;
                let row =
                    reorderable_list::handle_at(hit.rect, LIST_ROWS, i32::from(x), i32::from(y))?;
                Some(GestureIntent::Press {
                    id,
                    tag: reorderable_list::TAG,
                    value: u16::from(row),
                    x,
                    y,
                })
            }
            InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) => {
                let (x, y) = (i32::from(x), i32::from(y));
                let hit = target.hit()?;
                let tag = hit.tag;
                let (tag, value) = match tag {
                    tree_view::TAG => tree_view::row_at(hit.rect, TREE_ROWS, x, y)
                        .map(|row| (tag, u16::from(row)))?,
                    timeline::TAG => timeline::row_at(hit.rect, ENTRY_ROWS, x, y)
                        .map(|row| (tag, u16::from(row)))?,
                    heatmap::TAG => heatmap::cell_at(hit.rect, x, y).map(|cell| (tag, cell))?,
                    _ => return None,
                };
                Some(GestureIntent::Tap { tag, value })
            }
            _ => None,
        }
    }
}

impl super::LocalPage for RecordsPage {
    fn scrolling(&self) -> bool {
        self.scroll.moving()
    }

    fn stop_scrolling(&mut self, id: u8) {
        self.scroll.stop(id);
    }
    fn bind(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let target = Target::new(layout, &op.event);
        if let Some(intent) = gesture::sample(
            &[self as &dyn GestureSource],
            op,
            &target,
            Some(&self.scroll),
        ) {
            self.handle(intent);
        }
        None
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        if let Some(list) = layout.rect(reorderable_list::TAG) {
            self.reorder.measure(list);
        }
    }

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
    }

    fn publish(&self, out: &mut PageSnapshot) {
        out.records = self.snapshot();
    }

    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        declare(snapshot, ui);
    }

    fn descriptor() -> Descriptor {
        Descriptor::new(Self::view)
            .with_repaint_ms(REPAINT_MS)
            .with_repaints(Repaint::PageOrOverlay)
            .with_scroll()
    }

    fn on_hide(&mut self) {
        self.scroll.reset();
        self.reorder.close();
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.records;
    let theme = *Theme::of(snapshot.theme);
    page::body(ui, |ui| {
        page::title(ui, Msg::RecordsTitle.bytes(lang));
        page::scroller(ui, w.area, |ui| {
            page::caption(ui, Msg::CapTree.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(tree_view::height(TREE_ROWS))
                    .tag(tree_view::TAG),
                move |canvas, rect, screen| {
                    let rows: [TreeRow<'_>; TREE_ROWS] = core::array::from_fn(|index| TreeRow {
                        depth: TREE_DEPTH[index],
                        label: TREE_LABEL[index].bytes(lang),
                        open: TREE_OPEN[index],
                        leaf: TREE_LEAF[index],
                    });
                    TreeView {
                        rows: &rows,
                        selected: w.tree,
                    }
                    .draw(canvas, rect, Theme::of(screen.theme));
                },
            );
            page::caption(ui, Msg::CapTimeline.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(timeline::height(ENTRY_ROWS))
                    .tag(timeline::TAG),
                move |canvas, rect, screen| {
                    let entries: [TimelineEntry<'_>; ENTRY_ROWS] =
                        core::array::from_fn(|index| TimelineEntry {
                            time: TIMES[index],
                            text: ENTRY_LABEL[index].bytes(lang),
                            lit: w.entry == Some(index as u8),
                        });
                    Timeline { entries: &entries }.draw(canvas, rect, Theme::of(screen.theme));
                },
            );
            page::caption(ui, Msg::CapHeatmap.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(heatmap::WIDTH)
                    .height(heatmap::HEIGHT)
                    .tag(heatmap::TAG),
                move |canvas, rect, screen| {
                    heatmap::draw(
                        canvas,
                        rect,
                        Heatmap {
                            seed: w.seed,
                            picked: w.cell,
                            less: Msg::Less.bytes(lang),
                            more: Msg::More.bytes(lang),
                        },
                        Theme::of(screen.theme),
                    );
                },
            );
            page::caption(ui, Msg::CapReorder.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(reorderable_list::height(LIST_ROWS))
                    .tag(reorderable_list::TAG),
                move |canvas, rect, screen| {
                    let rows: [reorderable_list::Row<'_>; LIST_ROWS] =
                        core::array::from_fn(|index| {
                            let original = usize::from(w.order[index]).min(LIST_ROWS - 1);
                            reorderable_list::Row {
                                label: LIST_LABEL[original].bytes(lang),
                                detail: LIST_DETAIL[original].bytes(lang),
                            }
                        });
                    ReorderableList {
                        rows: &rows,
                        lifted: w.lifted,
                        target: w.target,
                    }
                    .draw(canvas, rect, Theme::of(screen.theme));
                },
            );
        });
    });
}
