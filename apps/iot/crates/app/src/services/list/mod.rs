//! The feed demo: pull to refresh, release at the end to load more, and slide a row left to
//! delete it. The data is a stub: the component under test owns the edges.

#[cfg(test)]
mod tests;

use iot_core::ui::panel::PANEL_COLUMNS;
use iot_core::ui::{Children, Layout, Screen, Style};

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::{DeviceState, ScrollBarMode};
use crate::shared::page::{self, Body, Title};
use crate::shared::snapshot::{
    FrameSnapshot, ListSnapshot, PageContext, PageSnapshot, ScrollAreaViewData, ScrollFrame,
};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::interaction::scroll::ScrollConfig;
use crate::shared::ui::widgets::Paint;
use crate::shared::ui::widgets::list::{self, Edge, ListEvent, ListRow, ListSource, ListState};

use super::{LocalPage, PageDescriptor, Service};

const FEED_TAG: u16 = 1;
const TOTAL: u16 = 34;
const PAGE: u16 = 8;

const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: ScrollBarMode::Off,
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
    list: ListState,
    demo: Demo,
}

impl Default for ListPage {
    fn default() -> Self {
        let snapshot = FrameSnapshot::default();
        let mut ui = headless();
        declare(&PageContext::new(&snapshot, Screen::default())).build(&mut ui);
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
    fn answer(&mut self, event: ListEvent) {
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

fn declare(ctx: &PageContext<'_>) -> impl Children {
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
                .width(PANEL_COLUMNS as i16 - page::MARGIN)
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
