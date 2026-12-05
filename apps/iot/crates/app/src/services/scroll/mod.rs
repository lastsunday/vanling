//! The scroll-bar demo: one long region whose bar mode the page switches live.

#[cfg(test)]
mod tests;

use iot_core::ui::{Children, Each, Style, Text};

use crate::shared::i18n::Msg;
use crate::shared::intent::BusinessIntent;
use crate::shared::model::{DeviceState, ScrollBarMode};
use crate::shared::page::{Body, Caption, Scroller, Title};
use crate::shared::snapshot::{PageContext, PageSnapshot, ScrollDemoSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::widgets::Segmented;

use super::{LocalPage, Service};

/// One control on the page; the discriminant is the tag the strip draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Off = 1,
    Auto,
    On,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Off, Self::Auto, Self::On];

    fn tag(self) -> u16 {
        self as u16
    }
}

impl Action {
    const fn mode(self) -> ScrollBarMode {
        match self {
            Self::Off => ScrollBarMode::Off,
            Self::Auto => ScrollBarMode::Auto,
            Self::On => ScrollBarMode::On,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollDemoBody {
    mode: ScrollBarMode,
}

pub type ScrollDemoPage = crate::services::ScrollPage<ScrollDemoBody, 1>;

impl Service for ScrollDemoBody {}

impl LocalPage for ScrollDemoBody {
    fn scroll_bar(&self) -> Option<ScrollBarMode> {
        Some(self.mode)
    }

    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        if let Some(action) = Action::from_tag(tag) {
            self.mode = action.mode();
        }
        None
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.scroll_demo = ScrollDemoSnapshot { mode: self.mode };
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        declare(ctx)
    }
}

fn declare(ctx: &PageContext<'_>) -> impl Children {
    let snapshot = ctx.snapshot;
    let lang = snapshot.lang;
    let t = move |msg: Msg| msg.bytes(lang);
    let mode = snapshot.pages.scroll_demo.mode;
    Body((
        Title(t(Msg::ScrollTitle)),
        Segmented::new(
            [t(Msg::Off), t(Msg::Auto), t(Msg::On)],
            [Action::Off.tag(), Action::Auto.tag(), Action::On.tag()],
            mode.index(),
        ),
        Caption::new(t(Msg::ScrollHint)),
        Scroller::new(
            snapshot.pages.scroll.first(),
            Each::new(ROWS, |row: &'static [u8]| {
                Text::new(row, Style::new().nowrap())
            }),
        ),
    ))
}

const ROWS: [&[u8]; 20] = [
    b"ROW 01", b"ROW 02", b"ROW 03", b"ROW 04", b"ROW 05", b"ROW 06", b"ROW 07", b"ROW 08",
    b"ROW 09", b"ROW 10", b"ROW 11", b"ROW 12", b"ROW 13", b"ROW 14", b"ROW 15", b"ROW 16",
    b"ROW 17", b"ROW 18", b"ROW 19", b"ROW 20",
];
