//! The feed demo: pull to refresh, release at the end to load more, and slide a row left to
//! delete it. The data is a stub: the component under test owns the edges.

pub use crate::ui::{Children, Layout, PaintScreen, Style};

pub use crate::shared::i18n::Msg;
pub use crate::shared::intent::{BusinessIntent, InputIntent};
pub use crate::shared::model::{DeviceState, ScrollBarMode};
pub use crate::shared::page::{self, Body, Title};
pub use crate::shared::snapshot::{
    FrameSnapshot, ListSnapshot, PageContext, PageSnapshot, ScrollAreaViewData, ScrollFrame,
};
pub use crate::shared::surface::{finish, headless};
pub use crate::shared::ui::interaction::scroll::ScrollConfig;
pub use crate::shared::ui::widgets::Paint;
pub use crate::shared::ui::widgets::list::{self, Edge, ListEvent, ListRow, ListSource, ListState};

pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Service};

pub const FEED_TAG: u16 = 1;
pub const TOTAL: u16 = 34;
pub const PAGE: u16 = 8;

pub const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: ScrollBarMode::Off,
    pull: 44,
};

pub const TITLES: [&[u8]; 8] = [
    b"ALPHA", b"BRAVO", b"CHARLIE", b"DELTA", b"ECHO", b"FOXTROT", b"GOLF", b"HOTEL",
];
pub const DETAILS: [&[u8]; 4] = [
    b"TAP TO OPEN",
    b"HOLD TO MOVE",
    b"SWIPE TO DELETE",
    b"PINNED",
];
pub const MARKS: [char; 4] = ['#', '*', '+', '@'];

/// The stub data: generated rows, a loaded prefix, and the ones a swipe removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Demo {
    pub loaded: u16,
    pub removed: u64,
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
    pub fn present(&self, index: u16) -> bool {
        index < self.loaded && self.removed & (1u64 << index) == 0
    }

    /// The source index behind a visible row.
    pub fn source(&self, visible: u16) -> Option<u16> {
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

    pub fn remove(&mut self, visible: u16) -> bool {
        match self.source(visible) {
            Some(index) => {
                self.removed |= 1u64 << index;
                true
            }
            None => false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> u16 {
        (0..self.loaded)
            .filter(|index| self.present(*index))
            .count() as u16
    }
}

impl ListSource for Demo {
    fn len(&self) -> u16 {
        Demo::len(self)
    }

    fn row(&self, index: u16) -> ListRow<'_> {
        let source = self.source(index).unwrap_or(0);
        let step = usize::from(source);
        ListRow {
            title: TITLES[step % TITLES.len()],
            detail: DETAILS[step % DETAILS.len()],
            mark: MARKS[step % MARKS.len()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPage {
    pub list: ListState,
    pub demo: Demo,
}

impl Default for ListPage {
    fn default() -> Self {
        let snapshot = FrameSnapshot::default();
        let mut ui = headless();
        declare(&PageContext::new(&snapshot, PaintScreen::default())).build(&mut ui);
        finish(&mut ui);
        let rect = ui.geometry().rect(FEED_TAG).unwrap_or_default();
        let demo = Demo::default();
        let mut list = ListState::default();
        list.measure(rect, SCROLL);
        list.set_rows(demo.len());
        Self { list, demo }
    }
}

impl ListPage {
    /// The page's answer to one component event: the stub data, then the host's own record.
    pub fn answer(&mut self, event: ListEvent) {
        match event {
            ListEvent::Select(_) => {}
            ListEvent::Delete(row) => {
                if self.demo.remove(row) {
                    self.list.removed(self.demo.len());
                }
            }
            ListEvent::Edge(Edge::Refresh) => {
                self.demo.loaded = PAGE.min(TOTAL);
                self.demo.removed = 0;
                self.list.reloaded(self.demo.len());
            }
            ListEvent::Edge(Edge::More) => {
                self.demo.loaded = (self.demo.loaded + PAGE).min(TOTAL);
                self.list.loaded(self.demo.len(), self.demo.loaded >= TOTAL);
            }
        }
    }
}

impl Service for ListPage {}

impl LocalPage for ListPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        _layout: &Layout,
    ) -> Option<BusinessIntent> {
        if let Some(event) = self.list.consume(op) {
            self.answer(event);
        }
        None
    }

    /// The list's painted box: no header, no thumb, just the region the rows scroll in.
    fn frame(&self) -> ScrollFrame {
        ScrollFrame::new(
            &[ScrollAreaViewData::of(self.list.area(), 0)],
            self.list.moving(),
        )
        .with_bar(ScrollBarMode::Off, false)
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.list = ListSnapshot {
            view: self.list.view(),
            loaded: self.demo.loaded,
            removed: self.demo.removed,
        };
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view)
    }

    fn tick(&mut self, step_ms: u16) {
        if let Some(event) = self.list.tick(step_ms) {
            self.answer(event);
        }
    }

    fn on_leave(&mut self) {
        self.list.reset();
    }
}

pub fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let lang = snapshot.lang;
    let t = move |msg: Msg| msg.bytes(lang);
    let w = snapshot.pages.list;
    let offset = snapshot.pages.scroll.first().offset;
    let theme = page::theme(snapshot);
    Body((
        Title(t(Msg::ListTitle)),
        Paint::new(
            Style::new()
                .grow(1)
                .basis(0)
                .stretch()
                .width_len(page::FILL)
                .tag(FEED_TAG),
            move |canvas, rect, _screen| {
                let rows = Demo {
                    loaded: w.loaded,
                    removed: w.removed,
                };
                let words = list::ListWords {
                    refresh: t(Msg::Refresh),
                    load: t(Msg::Loading),
                    end: t(Msg::Ended),
                    failed: t(Msg::Failed),
                    empty: t(Msg::Empty),
                    delete: t(Msg::Delete),
                };
                list::draw(&w.view, &rows, offset, &words, canvas, rect, &theme);
            },
        ),
    ))
}
