//! One run of text that paints a block's selection. The page keeps the state and the hit
//! test; this only draws the run and tints the bytes the block has selected.

use iot_core::ui::{Color, NodeId, RunStyle, Style, Ui, Widget};

use crate::shared::ui::foundation::selection::Selection;
use crate::shared::ui::foundation::theme::Theme;

/// A run that paints its share of one block's selection. `base` is the run's byte offset in
/// the block, so each wrapped line highlights the part of the block's range it holds.
#[derive(Clone, Copy, Debug)]
pub struct SelectableText<'a> {
    run: &'a [u8],
    base: usize,
    style: Style,
    selection: Option<Selection>,
    lead: Option<(usize, Color)>,
}

impl<'a> SelectableText<'a> {
    pub const fn new(run: &'a [u8], base: usize, style: Style) -> Self {
        Self {
            run,
            base,
            style,
            selection: None,
            lead: None,
        }
    }

    pub const fn selection(mut self, selection: Option<Selection>) -> Self {
        self.selection = selection;
        self
    }

    /// The first `len` bytes get `color`, for a block that marks its opening run.
    pub const fn lead(mut self, len: usize, color: Color) -> Self {
        self.lead = Some((len, color));
        self
    }
}

impl Widget for SelectableText<'_> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = ui.text(self.run, self.style);
        if let Some((len, color)) = self.lead {
            let color = ui.color(color);
            let len = len.min(self.run.len());
            ui.span(
                id,
                0,
                len,
                RunStyle::default().color(color).decoration_color(color),
            );
        }
        if let Some((start, end)) = self.selection.map(Selection::range) {
            let (base, len) = (self.base, self.run.len());
            let lo = start.max(base);
            let hi = end.min(base + len);
            if lo < hi {
                let bg = ui.color(Theme::of(ui.screen().theme).selection);
                ui.span(id, lo - base, hi - lo, RunStyle::default().background(bg));
            }
        }
        id
    }
}
