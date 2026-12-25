//! The selection bar: what a field offers once a long press has selected its text.

use iot_core::ui::panel::TOUCH_MIN;
use iot_core::ui::{Color, NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::foundation::theme::{ButtonKind, Theme};
use crate::shared::ui::widgets::Button;

const GAP: i16 = 3;
const ROW: i16 = TOUCH_MIN as i16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum SelectionAction {
    Copy = 960,
    Cut,
    Paste,
    SelectAll,
    Cancel,
}

impl Tag for SelectionAction {
    const ALL: &'static [Self] = &[
        Self::Copy,
        Self::Cut,
        Self::Paste,
        Self::SelectAll,
        Self::Cancel,
    ];

    fn tag(self) -> u16 {
        self as u16
    }
}

/// The bar replaces the keyboard band while a selection is up. `copy` is whether the run holds
/// bytes to copy; `paste` whether the clipboard fits, the two buttons that can be unavailable.
#[derive(Clone, Copy, Debug)]
pub struct SelectionBar<'a> {
    labels: [&'a [u8]; 5],
    copy: bool,
    paste: bool,
    width: i16,
}

impl<'a> SelectionBar<'a> {
    pub const fn new(labels: [&'a [u8]; 5], copy: bool, paste: bool, width: i16) -> Self {
        Self {
            labels,
            copy,
            paste,
            width,
        }
    }
}

impl Widget for SelectionBar<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let paper = ui.color(Theme::of(ui.screen().theme).surface);
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let cell = (width - 2 * GAP) / 3;
        ui.column(
            Style::new()
                .absolute()
                .left(0)
                .bottom(0)
                .width(width)
                .height(2 * ROW + GAP)
                .gap(GAP)
                .background(paper),
            |ui| {
                row(
                    ui,
                    &self.labels[..3],
                    &SelectionAction::ALL[..3],
                    self.copy,
                    self.paste,
                    cell,
                );
                row(
                    ui,
                    &self.labels[3..],
                    &SelectionAction::ALL[3..],
                    self.copy,
                    self.paste,
                    cell,
                );
            },
        )
    }
}

fn row(
    ui: &mut Ui<'_, '_>,
    labels: &[&[u8]],
    actions: &[SelectionAction],
    copy: bool,
    paste: bool,
    cell: i16,
) {
    ui.row(Style::new().gap(GAP), |ui| {
        for (label, action) in labels.iter().zip(actions) {
            let off = match action {
                SelectionAction::Copy | SelectionAction::Cut => !copy,
                SelectionAction::Paste => !paste,
                _ => false,
            };
            let state = if off { State::DISABLED } else { State::NONE };
            let kind = match action {
                SelectionAction::Copy => ButtonKind::Filled,
                SelectionAction::Cancel => ButtonKind::Text,
                _ => ButtonKind::Outlined,
            };
            // A zero tag keeps a disabled button out of the hit test entirely: greyed text
            // that still answers a tap is worse than one that never appears.
            let tag = if off { 0 } else { action.tag() };
            ui.add(
                Button::new(label)
                    .kind(kind)
                    .width(cell)
                    .state(state)
                    .tag(tag),
            );
        }
    });
}

/// The two bars on a selection's ends. They are untagged absolute leaves that ride the
/// content, so the page places them from the same bytes it hit-tests.
#[derive(Clone, Copy, Debug)]
pub struct SelectionHandles {
    points: [(i16, i16); 2],
    height: i16,
    color: Color,
}

impl SelectionHandles {
    pub const fn new(points: [(i16, i16); 2], height: i16, color: Color) -> Self {
        Self {
            points,
            height,
            color,
        }
    }
}

impl Widget for SelectionHandles {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let color = ui.color(self.color);
        let mut last = NodeId::NONE;
        for (x, y) in self.points {
            last = ui.node(
                Style::new()
                    .absolute()
                    .left(x - 1)
                    .top(y)
                    .width(2)
                    .height(self.height)
                    .radius(1)
                    .background(color),
            );
        }
        last
    }
}

/// The three buttons a read-only selection offers: copy, select the whole block, or drop it.
/// It is pinned to the bottom of the block it selects in, over the last rows.
#[derive(Clone, Copy, Debug)]
pub struct CopyBar<'a> {
    labels: [&'a [u8]; 3],
    width: i16,
}

impl<'a> CopyBar<'a> {
    pub const fn new(labels: [&'a [u8]; 3], width: i16) -> Self {
        Self { labels, width }
    }
}

impl Widget for CopyBar<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let paper = ui.color(Theme::of(ui.screen().theme).surface);
        let width = if self.width > 0 {
            self.width
        } else {
            ui.content_width() as i16
        };
        let cell = (width - 2 * GAP) / 3;
        ui.row(
            Style::new()
                .absolute()
                .left(0)
                .bottom(0)
                .width(width)
                .height(ROW)
                .gap(GAP)
                .background(paper),
            |ui| {
                for (label, action) in self.labels.iter().zip([
                    SelectionAction::Copy,
                    SelectionAction::SelectAll,
                    SelectionAction::Cancel,
                ]) {
                    let kind = match action {
                        SelectionAction::Copy => ButtonKind::Filled,
                        SelectionAction::Cancel => ButtonKind::Text,
                        _ => ButtonKind::Outlined,
                    };
                    ui.add(Button::new(label).kind(kind).width(cell).tag(action.tag()));
                }
            },
        )
    }
}
