//! The records-widget page: a tree, a timeline, a year heatmap and a list whose rows move by
//! their handle. Each mark is one canvas slot whose draw and hit test share one geometry.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, ScrollId, Style, Ui};

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, GalleryIntent, InputIntent};
use crate::shared::model::{Command, DeviceState, Effects};
use crate::shared::page::{self, CONTENT_W};
use crate::shared::route::PageId;
use crate::shared::snapshot::{FrameSnapshot, PageSnapshot, RecordsSnapshot};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::scroll::ScrollConfig;
use crate::shared::ui::tag::Tag;
use crate::shared::ui::theme::Theme;
use crate::shared::ui::widgets::{
    Heatmap, ReorderableList, Timeline, TimelineEntry, TreeRow, TreeView, heatmap,
    reorderable_list, timeline, tree_view,
};

use super::gallery::{REPAINT_MS, Scroller};
use super::{Descriptor, Repaint};

const AREA: ScrollId = ScrollId::new(1);
/// The page's four marks; the row or cell inside one travels in the intent's `value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Tree = 100,
    Timeline = 110,
    Heatmap = 200,
    List = 600,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Tree, Self::Timeline, Self::Heatmap, Self::List];

    fn tag(self) -> u16 {
        self as u16
    }
}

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

const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: true,
    pull: 0,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordsPage {
    scroll: Scroller,
    /// The finger holding a reorder handle.
    drag: Option<u8>,
    values: RecordsSnapshot,
}

impl Default for RecordsPage {
    fn default() -> Self {
        let mut ui = headless();
        declare(&FrameSnapshot::default(), &mut ui);
        finish(&mut ui);
        let mut scroll = Scroller::default();
        scroll.measure(&ui, AREA, SCROLL);
        Self {
            scroll,
            drag: None,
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

    fn list_at(&self, layout: &Layout, x: i32, y: i32) -> Option<u8> {
        let area = self.scroll.area();
        if !area.rect.contains(x, y) {
            return None;
        }
        reorderable_list::handle_at(layout.rect(Action::List.tag())?, LIST_ROWS, x, y)
    }

    fn target_at(&self, y: u16, layout: &Layout) -> u8 {
        let Some(list) = layout.rect(Action::List.tag()) else {
            return 0;
        };
        let row = (i32::from(y) - list.y) / i32::from(reorderable_list::ROW_H);
        row.clamp(0, LIST_ROWS as i32 - 1) as u8
    }

    fn tap_tag(&mut self, tag: u16, value: u16) {
        match Action::from_tag(tag) {
            Some(Action::Tree) if usize::from(value) < TREE_ROWS => {
                self.values.tree = Some(value as u8);
            }
            Some(Action::Timeline) if usize::from(value) < ENTRY_ROWS => {
                self.values.entry = Some(value as u8);
            }
            Some(Action::Heatmap) if value < heatmap::CELLS => self.values.cell = Some(value),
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
        layout: &iot_core::ui::Layout,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Gallery { wire, intent } = intent else {
            return (None, Effects::default());
        };
        if *wire != PageId::Records.code() {
            return (None, Effects::default());
        }
        let mut handled = false;
        match *intent {
            GalleryIntent::Tap { tag, value } => {
                if self.drag.is_some() {
                    self.finish_reorder();
                    handled = true;
                } else {
                    self.tap_tag(tag, value);
                }
            }
            GalleryIntent::Press { id, tag, value, .. } if tag == Action::List.tag() => {
                let row = u8::try_from(value).unwrap_or(0).min(LIST_ROWS as u8 - 1);
                self.drag = Some(id);
                self.values.lifted = Some(row);
                self.values.target = Some(row);
                handled = true;
            }
            GalleryIntent::Drag { id, y, .. } if self.drag == Some(id) => {
                self.values.target = Some(self.target_at(y, layout));
                handled = true;
            }
            _ => {}
        }
        if !handled {
            self.scroll.apply(*intent);
        }
        (None, Effects::default())
    }
}

impl super::LocalPage for RecordsPage {
    fn bind(
        &self,
        op: &InputIntent,
        _state: &DeviceState,
        layout: &Layout,
    ) -> Option<BusinessIntent> {
        let gallery = |intent| {
            Some(BusinessIntent::Gallery {
                wire: PageId::Records.code(),
                intent,
            })
        };
        match op.event {
            InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
                if let Some(row) = self.list_at(layout, i32::from(x), i32::from(y)) {
                    return gallery(GalleryIntent::Press {
                        id,
                        tag: Action::List.tag(),
                        value: u16::from(row),
                        x,
                        y,
                    });
                }
            }
            InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms }) => {
                if self.drag == Some(id) {
                    return gallery(GalleryIntent::Drag { id, x, y, at_ms });
                }
            }
            InputEvent::Gesture(GestureEvent::Tap { id, .. })
            | InputEvent::Gesture(GestureEvent::Swipe { id, .. })
            | InputEvent::Gesture(GestureEvent::LongPress { id, .. })
                if self.drag == Some(id) =>
            {
                return gallery(GalleryIntent::Tap {
                    tag: Action::List.tag(),
                    value: 0,
                });
            }
            _ => {}
        }
        if let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event
            && !self.scroll.dragging()
        {
            let area = self.scroll.area();
            let (x, y) = (i32::from(x), i32::from(y));
            if area.rect.contains(x, y) {
                if let Some(tree) = layout.rect(Action::Tree.tag())
                    && let Some(row) = tree_view::row_at(tree, TREE_ROWS, x, y)
                {
                    return gallery(GalleryIntent::Tap {
                        tag: Action::Tree.tag(),
                        value: u16::from(row),
                    });
                }
                if let Some(timeline) = layout.rect(Action::Timeline.tag())
                    && let Some(row) = timeline::row_at(timeline, ENTRY_ROWS, x, y)
                {
                    return gallery(GalleryIntent::Tap {
                        tag: Action::Timeline.tag(),
                        value: u16::from(row),
                    });
                }
                if let Some(heatmap) = layout.rect(Action::Heatmap.tag())
                    && let Some(cell) = heatmap::cell_at(heatmap, x, y)
                {
                    return gallery(GalleryIntent::Tap {
                        tag: Action::Heatmap.tag(),
                        value: cell,
                    });
                }
            }
        }
        self.scroll.bind(op, PageId::Records.code(), layout)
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

    fn tick(&mut self, step_ms: u16) {
        self.scroll.tick(step_ms);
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
        page::scroller(ui, AREA, w.area, |ui| {
            page::caption(ui, Msg::CapTree.bytes(lang), &theme);
            ui.custom(
                Style::new()
                    .width(CONTENT_W)
                    .height(tree_view::height(TREE_ROWS))
                    .tag(Action::Tree.tag()),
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
                    .tag(Action::Timeline.tag()),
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
                    .tag(Action::Heatmap.tag()),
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
                    .tag(Action::List.tag()),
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
    use alloc::vec::Vec;
    use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
    use iot_core::ui::{Layout, PX};

    fn layout(page: &RecordsPage) -> Layout {
        crate::services::layout_of(page, PageId::Records)
    }

    fn tap(page: &mut RecordsPage, tag: u16, value: u16) {
        let mut state = DeviceState::default();
        let intent = BusinessIntent::Gallery {
            wire: PageId::Records.code(),
            intent: GalleryIntent::Tap { tag, value },
        };
        page.apply(&intent, &mut state, &layout(page));
    }

    fn send(page: &mut RecordsPage, event: GestureEvent) {
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(event),
        };
        let mut state = DeviceState::default();
        let layout = layout(page);
        if let Some(bound) = page.bind(&op, &state, &layout) {
            page.apply(&bound, &mut state, &layout);
        }
    }

    #[test]
    fn the_whole_gallery_fits_one_declaration() {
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
                Action::Tree.tag(),
                Action::Timeline.tag(),
                Action::Heatmap.tag(),
                Action::List.tag(),
            ]
        );
    }

    #[test]
    fn a_tap_picks_the_tree_row_the_entry_and_the_cell() {
        let mut page = RecordsPage::default();
        tap(&mut page, Action::Tree.tag(), 3);
        assert_eq!(page.values.tree, Some(3));
        tap(&mut page, Action::Timeline.tag(), 2);
        assert_eq!(page.values.entry, Some(2));
        tap(&mut page, Action::Heatmap.tag(), 41);
        assert_eq!(page.values.cell, Some(41));
    }

    #[test]
    fn a_handle_drag_moves_a_row_both_ways() {
        let mut page = RecordsPage::default();
        let area = page.scroll.area();
        let list = layout(&page).rect(Action::List.tag()).expect("a list");
        let target = list.y + list.h / 2 - (area.rect.y + area.rect.h / 2);
        page.scroll.park(i16::try_from(target.max(0)).unwrap_or(0));
        let list = layout(&page).rect(Action::List.tag()).expect("a list");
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
        let x =
            u16::try_from(layout(&page).rect(Action::List.tag()).expect("a list").x + 8).unwrap();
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
    fn a_scroll_frame_moves_only_the_gallery() {
        let mut page = RecordsPage::default();
        let before = FrameSnapshot {
            page: PageId::Records,
            pages: PageSnapshot {
                records: page.snapshot(),
                ..PageSnapshot::default()
            },
            ..FrameSnapshot::default()
        };
        page.scroll.apply(GalleryIntent::Scroll {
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
        let shift = crate::services::gallery::shift(&before, &after).expect("a pure scroll");
        assert_eq!(shift.shifts()[0], after.pages.records.area.offset);
    }
}
