//! The records-widget page: a tree, a timeline, a year heatmap and a list whose rows move by
//! their handle. Each mark is one canvas slot whose draw and hit test share one geometry.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, Rect, Style, Ui};

use crate::shared::gesture::GestureLayers;
use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GestureIntent, InputIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::page::{self, CONTENT_W};
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, RecordsSnapshot};
use crate::shared::ui::target::Target;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{
    Heatmap, ReorderableList, Timeline, TimelineEntry, TreeRow, TreeView, heatmap,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordsPage {
    scroll: Scroller,
    /// The finger holding a reorder handle.
    drag: Option<u8>,
    /// The list's box, measured by the framework: a dragged row is read off it in `apply`.
    list: Option<Rect>,
    values: RecordsSnapshot,
}

impl Default for RecordsPage {
    fn default() -> Self {
        Self {
            scroll: Scroller::measured(<Self as super::LocalPage>::view),
            drag: None,
            list: None,
            values: RecordsSnapshot::default(),
        }
    }
}

impl RecordsPage {
    fn snapshot(&self) -> RecordsSnapshot {
        let mut view = self.values;
        view.area = self.scroll.view();
        view.moving = self.scroll.moving();
        view
    }

    fn target_at(&self, y: u16) -> u8 {
        let Some(list) = self.list else {
            return 0;
        };
        let row = (i32::from(y) - list.y) / i32::from(reorderable_list::ROW_H);
        row.clamp(0, LIST_ROWS as i32 - 1) as u8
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

    fn finish_reorder(&mut self) {
        if let (Some(from), Some(to)) = (self.values.lifted, self.values.target) {
            let from = usize::from(from).min(LIST_ROWS - 1);
            let to = usize::from(to).min(LIST_ROWS - 1);
            if from < to {
                self.values.order[from..=to].rotate_left(1);
            } else if to < from {
                self.values.order[to..=from].rotate_right(1);
            }
        }
        self.drag = None;
        self.values.lifted = None;
        self.values.target = None;
    }
}

impl super::Service for RecordsPage {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        _state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Gesture { intent, .. } = intent else {
            return (None, Effects::default());
        };
        match *intent {
            GestureIntent::Tap { tag, value } => {
                if self.drag.is_some() {
                    self.finish_reorder();
                } else {
                    self.tap_tag(tag, value);
                }
            }
            GestureIntent::Press { id, tag, value, .. } if tag == reorderable_list::TAG => {
                let row = u8::try_from(value).unwrap_or(0).min(LIST_ROWS as u8 - 1);
                self.drag = Some(id);
                self.values.lifted = Some(row);
                self.values.target = Some(row);
            }
            GestureIntent::Drag { id, y, .. } if self.drag == Some(id) => {
                self.values.target = Some(self.target_at(y));
            }
            _ => {}
        }
        self.scroll.apply(*intent);
        (None, Effects::default())
    }
}

impl GestureLayers for RecordsPage {
    fn captured(&self, id: u8) -> bool {
        self.drag == Some(id)
    }

    fn held_bind(&self, op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        match op.event {
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms })
                if self.drag == Some(id) =>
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
            ) if self.drag == Some(id) => Some(GestureIntent::Tap {
                tag: reorderable_list::TAG,
                value: 0,
            }),
            _ => None,
        }
    }

    fn fresh_bind(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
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
            InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) if !self.scroll.dragging() => {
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
    fn bind(
        &self,
        op: &InputIntent,
        state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        GestureLayers::route(
            self,
            op,
            &Target::new(layout, &op.event),
            state.page().code(),
            Some(&self.scroll),
        )
    }

    fn remeasure(&mut self, layout: &Layout) {
        self.scroll.remeasure(layout);
        self.list = layout.rect(reorderable_list::TAG);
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
        self.drag = None;
        self.values.lifted = None;
        self.values.target = None;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{LocalPage, Service};
    use crate::shared::i18n::Lang;
    use crate::shared::route::PageId;
    use crate::shared::surface::{finish, headless};
    use alloc::vec::Vec;
    use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
    use iot_core::ui::{Layout, PX};

    fn layout(page: &RecordsPage) -> Layout {
        crate::services::layout_of(page, PageId::Records)
    }

    fn tap(page: &mut RecordsPage, tag: u16, value: u16) {
        let mut state = DeviceState::default();
        let intent = BusinessIntent::Gesture {
            wire: PageId::Records.code(),
            intent: GestureIntent::Tap { tag, value },
        };
        page.remeasure(&layout(page));
        page.apply(&intent, &mut state);
    }

    fn send(page: &mut RecordsPage, event: GestureEvent) {
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(event),
        };
        let mut state = DeviceState::default();
        let layout = layout(page);
        if let Some(bound) = page.bind(&op, &state, &layout) {
            page.remeasure(&layout);
            page.apply(&bound, &mut state);
        }
    }

    #[test]
    fn the_whole_page_fits_one_declaration() {
        for lang in Lang::ALL {
            let mut ui = headless();
            RecordsPage::view(
                &FrameSnapshot {
                    lang: *lang,
                    ..FrameSnapshot::default()
                },
                &mut ui,
            );
            assert!(
                ui.node_count() <= iot_core::ui::MAX_NODES,
                "{lang:?}: {} nodes",
                ui.node_count()
            );
            assert!(
                ui.text_bytes() <= 2048,
                "{lang:?}: {} bytes",
                ui.text_bytes()
            );
            finish(&mut ui);
            for rect in ui.rects() {
                assert!(
                    rect.x >= 0
                        && rect.y >= 0
                        && rect.x + rect.w <= PANEL_COLUMNS as i32 * PX
                        && rect.y + rect.h <= CONTENT_BOTTOM as i32 * PX,
                    "{lang:?}: {rect:?} leaves the panel"
                );
            }
        }
    }

    #[test]
    fn every_mark_is_drawn_once() {
        let page = RecordsPage::default();
        let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
        assert_eq!(
            drawn,
            [
                tree_view::TAG,
                timeline::TAG,
                heatmap::TAG,
                reorderable_list::TAG,
            ]
        );
    }

    #[test]
    fn a_tap_picks_the_tree_row_the_entry_and_the_cell() {
        let mut page = RecordsPage::default();
        tap(&mut page, tree_view::TAG, 3);
        assert_eq!(page.values.tree, Some(3));
        tap(&mut page, timeline::TAG, 2);
        assert_eq!(page.values.entry, Some(2));
        tap(&mut page, heatmap::TAG, 41);
        assert_eq!(page.values.cell, Some(41));
    }

    #[test]
    fn a_handle_drag_moves_a_row_both_ways() {
        let mut page = RecordsPage::default();
        let area = page.scroll.area();
        let list = layout(&page).rect(reorderable_list::TAG).expect("a list");
        let target = list.y + list.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let list = layout(&page).rect(reorderable_list::TAG).expect("a list");
        let handle_x = u16::try_from(list.right() - 4).unwrap();
        let row_y = |row: i32| {
            u16::try_from(list.y + row * i32::from(reorderable_list::ROW_H) + 4).unwrap()
        };
        send(
            &mut page,
            GestureEvent::Press {
                id: 0,
                x: handle_x,
                y: row_y(0),
            },
        );
        assert_eq!(page.values.lifted, Some(0));
        send(
            &mut page,
            GestureEvent::Drag {
                id: 0,
                x: handle_x,
                y: row_y(3),
                at_ms: 20,
            },
        );
        assert_eq!(page.values.target, Some(3));
        send(
            &mut page,
            GestureEvent::Tap {
                id: 0,
                x: handle_x,
                y: row_y(3),
                held_ms: 40,
                at_ms: 40,
            },
        );
        assert_eq!(page.values.order, [1, 2, 3, 0, 4], "row 0 moved down");
        assert_eq!(page.values.lifted, None);

        send(
            &mut page,
            GestureEvent::Press {
                id: 1,
                x: handle_x,
                y: row_y(4),
            },
        );
        send(
            &mut page,
            GestureEvent::Drag {
                id: 1,
                x: handle_x,
                y: row_y(1),
                at_ms: 20,
            },
        );
        send(
            &mut page,
            GestureEvent::Tap {
                id: 1,
                x: handle_x,
                y: row_y(1),
                held_ms: 40,
                at_ms: 40,
            },
        );
        assert_eq!(page.values.order, [1, 4, 2, 3, 0], "row 4 moved up");
    }

    #[test]
    fn a_drag_off_the_handle_still_scrolls() {
        let mut page = RecordsPage::default();
        let area = page.scroll.area();
        let x = u16::try_from(layout(&page).rect(reorderable_list::TAG).expect("a list").x + 8)
            .unwrap();
        let from = u16::try_from(area.rect.y + area.rect.h - 6).unwrap();
        send(&mut page, GestureEvent::Press { id: 0, x, y: from });
        send(
            &mut page,
            GestureEvent::Drag {
                id: 0,
                x,
                y: from - 30,
                at_ms: 20,
            },
        );
        assert!(page.scroll.area().offset > 0, "the label side scrolls");
        assert_eq!(page.values.lifted, None);
    }

    #[test]
    fn a_scroll_frame_moves_only_the_page() {
        let mut page = RecordsPage::default();
        let before = FrameSnapshot {
            page: PageId::Records,
            pages: PageSnapshot {
                records: page.snapshot(),
                ..PageSnapshot::default()
            },
            ..FrameSnapshot::default()
        };
        page.scroll.apply(GestureIntent::Scroll {
            area: 0,
            lines: 3,
            speed: 0,
        });
        let after = FrameSnapshot {
            page: PageId::Records,
            pages: PageSnapshot {
                records: page.snapshot(),
                ..PageSnapshot::default()
            },
            ..FrameSnapshot::default()
        };
        assert!(after.pages.records.area.offset > 0);
        let shift = crate::shared::scroll::shift(&before, &after).expect("a pure scroll");
        assert_eq!(shift.shifts()[0], after.pages.records.area.offset);
    }
}
