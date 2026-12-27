//! The leaves that need no page vocabulary.

use super::Widget;
use crate::ui::{NodeId, Style, Ui};

/// A run of glyphs. Borrows its bytes, or owns them when a formatter made them.
#[derive(Clone, Copy, Debug)]
pub struct Text<B: AsRef<[u8]> = &'static [u8]> {
    run: B,
    style: Style,
}

impl<B: AsRef<[u8]>> Text<B> {
    pub const fn new(run: B, style: Style) -> Self {
        Self { run, style }
    }
}

impl<B: AsRef<[u8]>> Widget for Text<B> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.text(self.run.as_ref(), self.style)
    }
}

/// A box with no content: a rule, an absolute layer, a flex gap.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    style: Style,
}

impl Node {
    pub const fn new(style: Style) -> Self {
        Self { style }
    }
}

impl Widget for Node {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.node(self.style)
    }
}

/// The flex gap: a child that grows to fill the space beside its siblings.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spacer;

impl Spacer {
    pub const fn new() -> Self {
        Self
    }
}

impl Widget for Spacer {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        ui.node(Style::new().grow(1))
    }
}
