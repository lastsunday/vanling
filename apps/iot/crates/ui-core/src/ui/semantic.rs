//! Versioned semantic projection of a laid-out declaration: controls, geometry, clipping,
//! labels/values and interaction state in device pixels. The browser draws native widgets at
//! these rectangles and never reflows them.

use alloc::vec::Vec;

use super::Rect;

pub const SEMANTIC_VERSION: u16 = 2;

/// Sparse side table budget: keeps `Ui` inside the panel-core stack ceiling.
pub const MAX_SEMANTIC_MARKS: usize = 48;

/// Explicit semantic annotation a widget attaches to its declared node; layout does not carry
/// interaction state, so the mark is the only place a widget reports what it means.
const MARK_SELECTED: u8 = 1;
const MARK_PRESSED: u8 = 2;
const MARK_DISABLED: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticMark {
    pub kind: SemanticKind,
    value: i32,
    flags: u8,
}

impl SemanticMark {
    pub const fn new(kind: SemanticKind) -> Self {
        Self {
            kind,
            value: 0,
            flags: 0,
        }
    }

    pub const fn value(mut self, value: i32) -> Self {
        self.value = value;
        self
    }

    pub const fn selected(mut self, selected: bool) -> Self {
        if selected {
            self.flags |= MARK_SELECTED;
        } else {
            self.flags &= !MARK_SELECTED;
        }
        self
    }

    pub const fn pressed(mut self, pressed: bool) -> Self {
        if pressed {
            self.flags |= MARK_PRESSED;
        } else {
            self.flags &= !MARK_PRESSED;
        }
        self
    }

    pub const fn disabled(mut self, disabled: bool) -> Self {
        if disabled {
            self.flags |= MARK_DISABLED;
        } else {
            self.flags &= !MARK_DISABLED;
        }
        self
    }

    pub const fn value_of(&self) -> i32 {
        self.value
    }

    pub const fn is_selected(&self) -> bool {
        self.flags & MARK_SELECTED != 0
    }

    pub const fn is_pressed(&self) -> bool {
        self.flags & MARK_PRESSED != 0
    }

    pub const fn is_disabled(&self) -> bool {
        self.flags & MARK_DISABLED != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticRole {
    Group,
    Text,
    Control,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SemanticKind {
    Group = 0,
    Text = 1,
    Button = 2,
    Switch = 3,
    Checkbox = 4,
    Radio = 5,
    Slider = 6,
    TextInput = 7,
    Select = 8,
    ToggleGroup = 9,
    Segmented = 10,
    Chip = 11,
    ListTile = 12,
    Custom = 13,
}

impl SemanticKind {
    pub const fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Group,
            1 => Self::Text,
            2 => Self::Button,
            3 => Self::Switch,
            4 => Self::Checkbox,
            5 => Self::Radio,
            6 => Self::Slider,
            7 => Self::TextInput,
            8 => Self::Select,
            9 => Self::ToggleGroup,
            10 => Self::Segmented,
            11 => Self::Chip,
            12 => Self::ListTile,
            13 => Self::Custom,
            _ => return None,
        })
    }

    pub const fn is_control(self) -> bool {
        matches!(
            self,
            Self::Button
                | Self::Switch
                | Self::Checkbox
                | Self::Radio
                | Self::Slider
                | Self::TextInput
                | Self::Select
                | Self::ToggleGroup
                | Self::Segmented
                | Self::Chip
                | Self::ListTile
        )
    }

    /// Whether this kind takes a text draft from the browser's IME.
    pub const fn accepts_text(self) -> bool {
        matches!(self, Self::TextInput | Self::Select)
    }

    /// Whether a numeric set-value operation is meaningful for this kind.
    pub const fn accepts_value(self) -> bool {
        matches!(
            self,
            Self::Switch
                | Self::Checkbox
                | Self::Radio
                | Self::Slider
                | Self::Select
                | Self::ToggleGroup
                | Self::Segmented
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticNode {
    /// Stable declaration-path key; ids survive rebuilds of the same declaration shape.
    pub key: u64,
    pub parent: Option<u64>,
    pub rect: Rect,
    pub clip: Rect,
    pub role: SemanticRole,
    pub kind: SemanticKind,
    pub tag: u16,
    pub focusable: bool,
    pub disabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub pressed: bool,
    pub clipped: bool,
    /// Accessible label: explicit text or deduplicated descendant text for controls.
    pub text: Vec<u8>,
    /// Current value bytes, for controls whose value is text (inputs, selects).
    pub value: Vec<u8>,
    /// Current numeric value, for sliders/toggles/selects.
    pub number: i32,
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

    pub fn by_tag(&self, tag: u16) -> Option<&SemanticNode> {
        (tag != 0)
            .then(|| self.nodes.iter().find(|node| node.tag == tag))
            .flatten()
    }

    pub fn controls(&self) -> impl Iterator<Item = &SemanticNode> {
        self.nodes
            .iter()
            .filter(|node| matches!(node.role, SemanticRole::Control | SemanticRole::Custom))
    }
}
