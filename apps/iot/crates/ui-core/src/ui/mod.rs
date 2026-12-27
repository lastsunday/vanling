//! Pixels, text, and the boxes a page declares: the panel's whole drawing surface.
//! A `view` builds the tree, lays it out once, then draws; the same declaration runs without a
//! canvas, which is how a hit test reuses the picture's rectangles.

pub mod canvas;
pub mod color;
pub mod font;
pub mod layout;
pub mod panel;
pub mod scene;
pub mod semantic;
pub mod text;
pub mod topology;
pub mod typeset;
pub mod widget;

mod declare;
mod geometry;
mod paint;
mod screen;

pub use canvas::Canvas;
pub use color::{Color, ColorId};
pub use declare::{TEXT_BYTES, Ui};
pub use geometry::Rect;
pub use layout::{
    Align, BoxConstraints, Decoration, DecorationStyle, Flow, FontWeight, FramePrint, Hit, Justify,
    Layout, Length, MAX_NODES, MAX_SCROLL_AREAS, MAX_TAGS, NodeId, Overflow, PAINTS, PX, RunStyle,
    ScrollId, ScrollInfo, Source, Style, TextAlign, hash_of,
};
pub use scene::{
    BitmapFallback, DrawOp, GlyphRef, Resource, ResourceHash, ResourceKind, SCENE_VERSION, Scene,
    SceneBuilder, SceneKey, SceneNode, SceneNodeId, SceneNodeKind, ScenePatch, TextRun,
};
pub use screen::{PaintScreen, ThemeId};
pub use semantic::{
    SEMANTIC_VERSION, SemanticKind, SemanticMark, SemanticNode, SemanticRole, SemanticTree,
};
pub use topology::{
    MAX_SCREENS, Presentation, Screen, ScreenId, ScreenKind, ScreenRect, Topology, Viewport,
};
pub use widget::{
    Children, Column, Each, Either, Node, Row, ScrollView, Spacer, Stack, Text, Widget, Wrap,
};
