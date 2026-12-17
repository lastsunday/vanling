//! A search box: a mark, the query, and the border a focused field takes.

use iot_core::ui::font::Face;
use iot_core::ui::{NodeId, Style, Ui, Widget};

use crate::shared::ui::foundation::role;
use crate::shared::ui::foundation::selection::Selection;
use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::{CORNER, Theme};
use crate::shared::ui::widgets::field::{caret_of, handles_of, run};

/// The gap between the mark and the query.
const GAP: i16 = 4;

/// Where the query starts inside the box: the mark's advance and the gap. The field that reads
/// presses hands the same lead to its text, so a tap lands on the glyph under the finger.
pub fn lead() -> i16 {
    Face::new().advance('?') as i16 + GAP
}

#[derive(Clone, Copy, Debug)]
pub struct SearchField<'a> {
    value: &'a [u8],
    placeholder: &'a [u8],
    selection: Option<Selection>,
    caret: Option<usize>,
    width: i16,
    tag: u16,
    theme: Option<&'a Theme>,
}

impl<'a> SearchField<'a> {
    pub const fn new(value: &'a [u8], placeholder: &'a [u8]) -> Self {
        Self {
            value,
            placeholder,
            selection: None,
            caret: None,
            width: 0,
            tag: 0,
            theme: None,
        }
    }

    pub const fn width(mut self, width: i16) -> Self {
        self.width = width;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }

    pub const fn selection(mut self, selection: Option<Selection>) -> Self {
        self.selection = selection;
        self
    }

    /// The byte offset the caret sits at; drawn only without a selection.
    pub const fn caret(mut self, offset: usize) -> Self {
        self.caret = Some(offset);
        self
    }

    pub const fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl Widget for SearchField<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let focused = ui.is_focused(self.tag);
        let state = State::NONE.then(State::FOCUSED, focused);
        let mut box_style = theme.field(ui, state).tag(self.tag).radius(CORNER);
        if self.tag != 0 {
            box_style = box_style.focusable();
        }
        if focused {
            box_style = box_style.interact(role::TEXT, 0, 0);
        }
        if self.width > 0 {
            box_style = box_style.width(self.width);
        }
        let fg = theme.label(ui, state);
        let muted = ui.color(theme.muted);
        let bg = ui.color(theme.selection);
        let text = if self.value.is_empty() {
            self.placeholder
        } else {
            self.value
        };
        let selecting = self.selection.is_some();
        let accent = ui.color(theme.accent);
        let base = lead();
        let handles = (focused && selecting)
            .then(|| self.selection.map(|sel| (sel.start(), sel.end())))
            .flatten();
        ui.row(box_style.middle().gap(GAP), |ui| {
            ui.text(b"?", Style::new().nowrap().color(muted));
            ui.row(Style::new().nowrap(), |ui| {
                run(ui, text, self.selection, fg, bg);
                if focused
                    && !selecting
                    && let Some(at) = self.caret
                {
                    caret_of(ui, self.value, at, fg);
                }
            });
            if let Some((start, end)) = handles {
                handles_of(ui, text, start, end, base, accent);
            }
        })
    }
}
