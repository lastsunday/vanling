//! The feed demo: pull to refresh, release at the end to load more, and slide a row left to
//! delete it. The data is a stub: the component under test owns the edges.

#[cfg(test)]
mod tests;

use iot_core::ui::panel::PANEL_COLUMNS;
use iot_core::ui::{Layout, Style, Ui};

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, InputIntent};
use crate::shared::model::DeviceState;
use crate::shared::page;
use crate::shared::snapshot::{
    FrameSnapshot, ListSnapshot, PageSnapshot, ScrollAreaViewData, ScrollFrame,
};
use crate::shared::surface::{finish, headless};
use crate::shared::ui::feed::{self, Edge, Host, Row, Source};
use crate::shared::ui::scroll::{REPAINT_MS, ScrollConfig};
use crate::shared::ui::theme::Theme;

use super::{PageDescriptor, Repaint};

const FEED_TAG: u16 = 1;
const TOTAL: u16 = 34;
const PAGE: u16 = 8;

const SCROLL: ScrollConfig = ScrollConfig {
    bounce: true,
    bar: false,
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

impl Source for Demo {
    fn len(&self) -> u16 {
        Demo::len(self)
    }

    fn row(&self, index: u16) -> Row<'_> {
        let source = self.source(index).unwrap_or(0);
        let step = usize::from(source);
        Row {
            title: TITLES[step % TITLES.len()],
            detail: DETAILS[step % DETAILS.len()],
            mark: MARKS[step % MARKS.len()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPage {
    feed: Host,
    demo: Demo,
}

impl Default for ListPage {
    fn default() -> Self {
        let mut ui = headless();
        declare(&FrameSnapshot::default(), &mut ui);
        finish(&mut ui);
        let rect = ui.geometry().rect(FEED_TAG).unwrap_or_default();
        let demo = Demo::default();
        let mut feed = Host::default();
        feed.measure(rect, SCROLL);
        feed.set_rows(demo.len());
        Self { feed, demo }
    }
}

impl ListPage {
    /// The page's answer to one component event: the stub data, then the host's own record.
    fn answer(&mut self, event: feed::Event) {
        match event {
            feed::Event::Select(_) => {}
            feed::Event::Delete(row) => {
                if self.demo.remove(row) {
                    self.feed.removed(self.demo.len());
                }
            }
            feed::Event::Edge(Edge::Refresh) => {
                self.demo.loaded = PAGE.min(TOTAL);
                self.demo.removed = 0;
                self.feed.reloaded(self.demo.len());
            }
            feed::Event::Edge(Edge::More) => {
                self.demo.loaded = (self.demo.loaded + PAGE).min(TOTAL);
                self.feed.loaded(self.demo.len(), self.demo.loaded >= TOTAL);
            }
        }
    }
}

impl super::Service for ListPage {}

impl super::LocalPage for ListPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        _layout: &Layout,
    ) -> Option<BusinessIntent> {
        if let Some(event) = self.feed.consume(op) {
            self.answer(event);
        }
        None
    }

    /// The list's painted box: no header, no thumb, just the region the rows scroll in.
    fn frame(&self) -> ScrollFrame {
        ScrollFrame::new(
            &[ScrollAreaViewData::of(self.feed.area(), false)],
            self.feed.moving(),
        )
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.list = ListSnapshot {
            feed: self.feed.view(),
            loaded: self.demo.loaded,
            removed: self.demo.removed,
        };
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
        if let Some(event) = self.feed.tick(step_ms) {
            self.answer(event);
        }
    }

    fn on_leave(&mut self) {
        self.feed.reset();
    }
}

fn declare(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
    let lang = snapshot.lang;
    let w = snapshot.pages.list;
    let offset = snapshot.pages.scroll.first().offset;
    page::body(ui, |ui| {
        page::title(ui, Msg::ListTitle.bytes(lang));
        ui.custom(
            Style::new()
                .grow(1)
                .basis(0)
                .stretch()
                .width(PANEL_COLUMNS as i16 - page::MARGIN)
                .tag(FEED_TAG),
            move |canvas, rect, screen| {
                let rows = Demo {
                    loaded: w.loaded,
                    removed: w.removed,
                };
                let words = feed::Words {
                    refresh: Msg::Refresh.bytes(lang),
                    load: Msg::Loading.bytes(lang),
                    end: Msg::Ended.bytes(lang),
                    failed: Msg::Failed.bytes(lang),
                    empty: Msg::Empty.bytes(lang),
                    delete: Msg::Delete.bytes(lang),
                };
                feed::draw(
                    &w.feed,
                    &rows,
                    offset,
                    &words,
                    canvas,
                    rect,
                    Theme::of(screen.theme),
                );
            },
        );
    });
}
