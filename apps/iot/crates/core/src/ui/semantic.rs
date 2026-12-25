//! Versioned semantic projection of a laid-out declaration: controls, geometry and focus in
//! device pixels. The browser draws native widgets at these rectangles and never reflows them.

use alloc::vec::Vec;

use super::Rect;

pub const SEMANTIC_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticRole {
    Group,
    Text,
    Control,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticNode {
    /// Stable declaration-path key; ids survive rebuilds of the same declaration shape.
    pub key: u64,
    pub parent: Option<u64>,
    pub rect: Rect,
    pub role: SemanticRole,
    pub tag: u16,
    pub focusable: bool,
    pub disabled: bool,
    pub focused: bool,
    pub text: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticTree {
    pub version: u16,
    pub width: u16,
    pub height: u16,
    pub focus: u16,
    pub nodes: Vec<SemanticNode>,
}

impl SemanticTree {
    pub fn node(&self, key: u64) -> Option<&SemanticNode> {
        self.nodes.iter().find(|node| node.key == key)
    }

    pub fn controls(&self) -> impl Iterator<Item = &SemanticNode> {
        self.nodes
            .iter()
            .filter(|node| matches!(node.role, SemanticRole::Control | SemanticRole::Custom))
    }
}
