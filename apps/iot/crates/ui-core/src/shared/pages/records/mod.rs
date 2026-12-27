//! The records-widget page: a tree, a timeline, a year heatmap and a list whose rows move by
//! their handle. Each mark is one canvas slot whose draw and hit test share one geometry.

pub use crate::ui::Children;

pub use crate::shared::i18n::Msg;
pub use crate::shared::intent::BusinessIntent;
pub use crate::shared::model::DeviceState;
pub use crate::shared::page::{Caption, Scaffold};
pub use crate::shared::snapshot::{PageContext, PageSnapshot, RecordsSnapshot};
pub use crate::shared::ui::interaction::controller::Controller;
pub use crate::shared::ui::widgets::{
    Heatmap, ReorderState, ReorderableList, Timeline, TimelineEntry, TreeRow, TreeView, heatmap,
    reorderable_list, timeline, tree_view,
};

pub use crate::shared::pages::layer::{LocalPage, ScrollPage, Service};

pub const TREE_ROWS: usize = 6;
pub const ENTRY_ROWS: usize = 4;
pub const LIST_ROWS: usize = 5;

/// One sample tree row: the shape the tree draws, its branch and the word it names.
#[derive(Clone, Copy)]
pub struct TreeDemo {
    pub depth: u8,
    pub parent: Option<u8>,
    pub leaf: bool,
    pub label: Msg,
}

pub const TREE: [TreeDemo; TREE_ROWS] = [
    TreeDemo {
        depth: 0,
        parent: None,
        leaf: false,
        label: Msg::Name,
    },
    TreeDemo {
        depth: 1,
        parent: Some(0),
        leaf: true,
        label: Msg::Mail,
    },
    TreeDemo {
        depth: 1,
        parent: Some(0),
        leaf: true,
        label: Msg::Save,
    },
    TreeDemo {
        depth: 0,
        parent: None,
        leaf: false,
        label: Msg::Details,
    },
    TreeDemo {
        depth: 1,
        parent: Some(3),
        leaf: true,
        label: Msg::Value,
    },
    TreeDemo {
        depth: 1,
        parent: Some(3),
        leaf: true,
        label: Msg::BodyCopy,
    },
];

pub const fn open_at(open: u8, index: usize) -> bool {
    (open >> index) & 1 != 0
}

/// A row shows when every ancestor branch is open; the sample tree is one level deep.
pub const fn shown(open: u8, index: usize) -> bool {
    match TREE[index].parent {
        None => true,
        Some(parent) => open_at(open, parent as usize),
    }
}

pub const fn visible_count(open: u8) -> usize {
    let mut count = 0;
    let mut index = 0;
    while index < TREE_ROWS {
        if shown(open, index) {
            count += 1;
        }
        index += 1;
    }
    count
}

pub const fn original_of(open: u8, visible: usize) -> Option<usize> {
    let mut seen = 0;
    let mut index = 0;
    while index < TREE_ROWS {
        if shown(open, index) {
            if seen == visible {
                return Some(index);
            }
            seen += 1;
        }
        index += 1;
    }
    None
}

pub const fn visible_of(open: u8, original: usize) -> Option<usize> {
    if !shown(open, original) {
        return None;
    }
    let mut seen = 0;
    let mut index = 0;
    while index < original {
        if shown(open, index) {
            seen += 1;
        }
        index += 1;
    }
    Some(seen)
}

/// One sample timeline entry: the time it prints and the word beside it.
#[derive(Clone, Copy)]
pub struct EntryDemo {
    pub time: &'static [u8],
    pub label: Msg,
}

pub const ENTRIES: [EntryDemo; ENTRY_ROWS] = [
    EntryDemo {
        time: b"09:00",
        label: Msg::Name,
    },
    EntryDemo {
        time: b"10:30",
        label: Msg::Mail,
    },
    EntryDemo {
        time: b"12:15",
        label: Msg::Save,
    },
    EntryDemo {
        time: b"18:40",
        label: Msg::Details,
    },
];

pub const LIST_LABEL: [Msg; LIST_ROWS] =
    [Msg::Name, Msg::Mail, Msg::Save, Msg::Details, Msg::Value];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordsBody {
    pub reorder: ReorderState<LIST_ROWS>,
    pub view: RecordsSnapshot,
}

pub type RecordsPage = ScrollPage<RecordsBody, 1>;

impl RecordsBody {
    pub fn snapshot(&self) -> RecordsSnapshot {
        RecordsSnapshot {
            order: self.reorder.order(),
            lifted: self.reorder.lifted(),
            target: self.reorder.target(),
            ..self.view
        }
    }
}

impl Service for RecordsBody {}

impl LocalPage for RecordsBody {
    fn controllers(&mut self) -> impl Controller + '_ {
        &mut self.reorder
    }

    fn on_action(&mut self, tag: u16, value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        match tag {
            tree_view::TAG if usize::from(value) < visible_count(self.view.open) => {
                if let Some(index) = original_of(self.view.open, usize::from(value)) {
                    if !TREE[index].leaf {
                        self.view.open ^= 1u8 << index;
                    }
                    self.view.tree = Some(index as u8);
                }
            }
            timeline::TAG if usize::from(value) < ENTRY_ROWS => {
                self.view.entry = Some(value as u8);
            }
            heatmap::TAG if value < heatmap::CELLS => self.view.cell = Some(value),
            _ => {}
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.records = self.snapshot();
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let w = snapshot.pages.records;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let mut rows = [TreeRow {
            depth: 0,
            label: b"",
            open: false,
            leaf: true,
        }; TREE_ROWS];
        let mut slot = 0;
        for (index, demo) in TREE.iter().enumerate() {
            if !shown(w.open, index) {
                continue;
            }
            rows[slot] = TreeRow {
                depth: demo.depth,
                label: t(demo.label),
                open: !demo.leaf && open_at(w.open, index),
                leaf: demo.leaf,
            };
            slot += 1;
        }
        let visible = visible_count(w.open);
        let selected = w
            .tree
            .and_then(|tree| visible_of(w.open, usize::from(tree)))
            .and_then(|row| u8::try_from(row).ok());
        let entries: [TimelineEntry<'_>; ENTRY_ROWS] = core::array::from_fn(|index| {
            let demo = ENTRIES[index];
            TimelineEntry {
                time: demo.time,
                text: t(demo.label),
                lit: w.entry == Some(index as u8),
            }
        });
        let reorder_rows: [reorderable_list::Row<'_>; LIST_ROWS] = core::array::from_fn(|index| {
            let original = usize::from(w.order[index]).min(LIST_ROWS - 1);
            reorderable_list::Row {
                label: t(LIST_LABEL[original]),
                detail: t(Msg::Detail),
            }
        });
        Scaffold::new(
            t(Msg::RecordsTitle),
            snapshot.pages.scroll.first(),
            (
                Caption::new(t(Msg::CapTree)),
                TreeView::new(rows).count(visible).selected(selected).fill(),
                Caption::new(t(Msg::CapTimeline)),
                Timeline::new(entries).fill(),
                Caption::new(t(Msg::CapHeatmap)),
                Heatmap::new(w.seed, t(Msg::Less), t(Msg::More)).picked(w.cell),
                Caption::new(t(Msg::CapReorder)),
                ReorderableList::new(reorder_rows)
                    .lifted(w.lifted)
                    .target(w.target)
                    .fill(),
            ),
        )
    }
}
