//! A page under construction: the tree, the runs it points into, and the leaves it paints.

use core::hash::{Hash, Hasher};

use super::canvas::Canvas;
use super::color::{Color, ColorId};
use super::geometry::Rect;
use super::layout::Span;
use super::layout::{
    BoxConstraints, Fnv, FramePrint, Layout, NodeId, NodeInfo, NodeKind, PAINTS, RunStyle,
    ScrollId, ScrollInfo, Source, Style, Tree, UNKNOWN_PAINT,
};
use super::paint::{self, Paint};
use super::screen::PaintScreen;
use super::semantic::{MAX_SEMANTIC_MARKS, SemanticKind, SemanticMark};
use super::topology::{Presentation, Viewport};
use super::widget::Widget;
use crate::surface::{DamageRect, FrameDamage};

/// Bytes of run a single declaration may hold. Enough for a full debug page and two screens of
/// keys.
pub const TEXT_BYTES: usize = 2048;

/// Spans one declaration may recolour.
const SPANS: usize = 8;

pub struct Ui<'a, 's> {
    canvas: Option<&'s mut Canvas<'a>>,
    screen: PaintScreen,
    tree: Tree,
    painters: [Option<alloc::boxed::Box<dyn Paint + 's>>; PAINTS],
    paint_count: u8,
    text: [u8; TEXT_BYTES],
    used: usize,
    spans: [Span; SPANS],
    span_count: u8,
    current: NodeId,
    /// The tag that has focus this frame; `0` is none. Painting asks, the framework decides.
    focus: u16,
    focus_pin: Option<u16>,
    width: usize,
    height: usize,
    content_width: usize,
    viewport: Viewport,
    marks: [SemanticMark; MAX_SEMANTIC_MARKS],
    mark_nodes: [u16; MAX_SEMANTIC_MARKS],
    mark_count: u8,
}

/// A closure as a [`Paint`]: the page hands its drawing in where it declares the leaf.
struct FnPaint<F>(F);

impl<F> Paint for FnPaint<F>
where
    F: for<'c> Fn(&mut Canvas<'c>, Rect, PaintScreen),
{
    fn paint(&self, canvas: &mut Canvas<'_>, rect: Rect, screen: PaintScreen) {
        (self.0)(canvas, rect, screen);
    }
}

impl<'a, 's> Ui<'a, 's> {
    pub fn new(canvas: &'s mut Canvas<'a>, screen: PaintScreen) -> Self {
        let (width, height) = (canvas.width(), canvas.height());
        Self::with_size(Some(canvas), screen, width, height)
    }

    /// A page drawn in the first `height` rows of the surface: the footer below them stays the
    /// panel's own.
    pub fn new_with_height(canvas: &'s mut Canvas<'a>, screen: PaintScreen, height: usize) -> Self {
        let width = canvas.width();
        Self::with_size(Some(canvas), screen, width, height)
    }

    /// [`Self::new_with_height`] on the heap: the tree is a node array the painter's frame
    /// cannot spare (`@/records/iot/hardware-constraints.md`).
    pub fn boxed_with_height(
        canvas: &'s mut Canvas<'a>,
        screen: PaintScreen,
        height: usize,
    ) -> alloc::boxed::Box<Self> {
        let width = canvas.width();
        Self::boxed_with(Some(canvas), screen, width, height)
    }

    /// [`Self::headless`] on the heap, for the same reason: a page measured at boot must not
    /// put its node array on the stack that measures it.
    pub fn boxed_headless(
        width: usize,
        height: usize,
        screen: PaintScreen,
    ) -> alloc::boxed::Box<Self> {
        Self::boxed_with(None, screen, width, height)
    }

    /// A page laid out for one screen's presentation, reading its dynamic viewport from
    /// [`Self::viewport`].
    pub fn new_with_presentation(
        canvas: &'s mut Canvas<'a>,
        screen: PaintScreen,
        presentation: Presentation,
    ) -> Self {
        let (width, height) = (
            presentation.viewport().width,
            presentation.viewport().height,
        );
        Self::with_viewport(Some(canvas), screen, width, height, presentation.viewport())
    }

    /// [`Self::new_with_presentation`] without a canvas, for a hit test or measurement.
    pub fn headless_with_presentation(
        screen: PaintScreen,
        presentation: Presentation,
    ) -> Ui<'static, 's> {
        let viewport = presentation.viewport();
        Ui::<'static, 's>::with_viewport(None, screen, viewport.width, viewport.height, viewport)
    }

    /// [`Self::new_with_presentation`] on the heap, for the paint path's large tree.
    pub fn boxed_with_presentation(
        canvas: &'s mut Canvas<'a>,
        screen: PaintScreen,
        presentation: Presentation,
    ) -> alloc::boxed::Box<Self> {
        let viewport = presentation.viewport();
        Self::boxed_with_viewport(
            Some(canvas),
            screen,
            viewport.width,
            viewport.height,
            viewport,
        )
    }

    /// [`Self::headless_with_presentation`] on the heap.
    pub fn boxed_headless_with_presentation(
        screen: PaintScreen,
        presentation: Presentation,
    ) -> alloc::boxed::Box<Self> {
        let viewport = presentation.viewport();
        Self::boxed_with_viewport(None, screen, viewport.width, viewport.height, viewport)
    }

    fn boxed_with(
        canvas: Option<&'s mut Canvas<'a>>,
        screen: PaintScreen,
        width: usize,
        height: usize,
    ) -> alloc::boxed::Box<Self> {
        Self::boxed_with_viewport(
            canvas,
            screen,
            width,
            height,
            Viewport::new(width, height, 0),
        )
    }

    fn boxed_with_viewport(
        canvas: Option<&'s mut Canvas<'a>>,
        screen: PaintScreen,
        width: usize,
        height: usize,
        viewport: Viewport,
    ) -> alloc::boxed::Box<Self> {
        use core::ptr::addr_of_mut;
        let mut slot: alloc::boxed::Box<core::mem::MaybeUninit<Self>> =
            alloc::boxed::Box::new_uninit();
        let ui = slot.as_mut_ptr();
        // SAFETY: `ui` is a fresh allocation of `Self`'s layout; every field is written once,
        // the tree is finished in place, and nothing is read before `assume_init`.
        unsafe {
            addr_of_mut!((*ui).canvas).write(canvas);
            addr_of_mut!((*ui).screen).write(screen);
            Tree::init_in_place(addr_of_mut!((*ui).tree));
            addr_of_mut!((*ui).painters).write(core::array::from_fn(|_| None));
            addr_of_mut!((*ui).paint_count).write(0);
            core::ptr::write_bytes(addr_of_mut!((*ui).text).cast::<u8>(), 0, TEXT_BYTES);
            addr_of_mut!((*ui).used).write(0);
            let spans = addr_of_mut!((*ui).spans).cast::<Span>();
            for index in 0..SPANS {
                spans.add(index).write(Span::default());
            }
            addr_of_mut!((*ui).span_count).write(0);
            addr_of_mut!((*ui).focus).write(0);
            addr_of_mut!((*ui).focus_pin).write(None);
            addr_of_mut!((*ui).width).write(width);
            addr_of_mut!((*ui).height).write(height);
            addr_of_mut!((*ui).content_width).write(width);
            addr_of_mut!((*ui).viewport).write(viewport);
            let marks = addr_of_mut!((*ui).marks).cast::<SemanticMark>();
            for index in 0..MAX_SEMANTIC_MARKS {
                marks
                    .add(index)
                    .write(SemanticMark::new(SemanticKind::Group));
            }
            core::ptr::write_bytes(
                addr_of_mut!((*ui).mark_nodes).cast::<u8>(),
                0xFF,
                MAX_SEMANTIC_MARKS * core::mem::size_of::<u16>(),
            );
            addr_of_mut!((*ui).mark_count).write(0);
            let root = (*addr_of_mut!((*ui).tree)).push(
                Style::new().size(width as i16, height as i16).stretch(),
                NodeKind::Box,
                NodeId::NONE,
            );
            addr_of_mut!((*ui).current).write(root);
            slot.assume_init()
        }
    }

    /// A page laid out but not drawn: the hit test's half of the same declaration.
    pub fn headless(width: usize, height: usize, screen: PaintScreen) -> Ui<'static, 's> {
        Ui::<'static, 's>::with_size(None, screen, width, height)
    }

    fn with_size(
        canvas: Option<&'s mut Canvas<'a>>,
        screen: PaintScreen,
        width: usize,
        height: usize,
    ) -> Self {
        Self::with_viewport(
            canvas,
            screen,
            width,
            height,
            Viewport::new(width, height, 0),
        )
    }

    fn with_viewport(
        canvas: Option<&'s mut Canvas<'a>>,
        screen: PaintScreen,
        width: usize,
        height: usize,
        viewport: Viewport,
    ) -> Self {
        let mut tree = Tree::new();
        let root = tree.push(
            Style::new().size(width as i16, height as i16).stretch(),
            NodeKind::Box,
            NodeId::NONE,
        );
        Self {
            canvas,
            screen,
            tree,
            painters: core::array::from_fn(|_| None),
            paint_count: 0,
            text: [0; TEXT_BYTES],
            used: 0,
            spans: [Span::default(); SPANS],
            span_count: 0,
            current: root,
            focus: 0,
            focus_pin: None,
            width,
            height,
            content_width: width,
            viewport,
            marks: [SemanticMark::new(SemanticKind::Group); MAX_SEMANTIC_MARKS],
            mark_nodes: [u16::MAX; MAX_SEMANTIC_MARKS],
            mark_count: 0,
        }
    }

    /// Names the one tag that has focus this frame; `0` clears it. A widget whose tag matches
    /// paints itself focused instead of carrying a private flag.
    pub fn focus(&mut self, tag: u16) {
        if self.focus_pin.is_none() {
            self.focus = tag;
        }
    }

    /// Pins the frame's focus for a projection that overrides local page focus, so page views
    /// calling `focus` cannot clear it before the tree is built.
    pub fn pin_focus(&mut self, tag: u16) {
        self.focus_pin = Some(tag);
        self.focus = tag;
    }

    pub fn is_focused(&self, tag: u16) -> bool {
        tag != 0 && self.focus == tag
    }

    pub fn screen(&self) -> PaintScreen {
        self.screen
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Width available to page widgets after the page margins and scroll gutter. Set by the
    /// host surface from the current viewport, so widgets without an explicit width follow it.
    pub fn content_width(&self) -> usize {
        self.content_width
    }

    pub fn set_content_width(&mut self, width: usize) {
        self.content_width = width;
    }

    /// The tag that has focus this frame, `0` when none.
    pub fn focused_tag(&self) -> u16 {
        self.focus
    }

    /// The dynamic dimensions this frame is laid out for.
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// The surface the page is being drawn into, for the few marks a declaration cannot make.
    pub fn canvas(&self) -> Option<&Canvas<'a>> {
        self.canvas.as_deref()
    }

    pub fn into_canvas(self) -> Option<&'s mut Canvas<'a>> {
        self.canvas
    }

    pub fn node(&mut self, style: Style) -> NodeId {
        self.tree.push(style, NodeKind::Box, self.current)
    }

    /// Adjusts the root style of a node already declared, before layout runs.
    pub fn update_style(&mut self, id: NodeId, update: impl FnOnce(&mut Style)) {
        self.tree.update_style(id, update);
    }

    /// Attaches the semantic meaning a widget's pixels imply; projection reads this instead of
    /// guessing a control's kind, value and interaction state from layout.
    pub fn mark_semantic(&mut self, id: NodeId, mark: SemanticMark) {
        if id.is_none() {
            return;
        }
        let node = id.0;
        for slot in 0..usize::from(self.mark_count) {
            if self.mark_nodes[slot] == node {
                self.marks[slot] = mark;
                return;
            }
        }
        let slot = usize::from(self.mark_count);
        if slot < MAX_SEMANTIC_MARKS {
            self.mark_nodes[slot] = node;
            self.marks[slot] = mark;
            self.mark_count += 1;
        }
    }

    fn semantic_mark(&self, node: NodeId) -> Option<SemanticMark> {
        let node = node.0;
        for slot in 0..usize::from(self.mark_count) {
            if self.mark_nodes[slot] == node {
                return Some(self.marks[slot]);
            }
        }
        None
    }

    /// Declares `widget` and returns its root.
    pub fn add<W: Widget>(&mut self, widget: W) -> NodeId {
        widget.build(self)
    }

    pub fn open(&mut self, style: Style) -> NodeId {
        let id = self.node(style);
        self.current = id;
        id
    }

    pub fn close(&mut self) -> NodeId {
        let closed = self.current;
        if let Some(parent) = self.tree.parent(closed) {
            self.current = parent;
        }
        closed
    }

    pub fn column(&mut self, style: Style, body: impl FnOnce(&mut Self)) -> NodeId {
        let id = self.open(style.column());
        body(self);
        self.close();
        id
    }

    pub fn row(&mut self, style: Style, body: impl FnOnce(&mut Self)) -> NodeId {
        let id = self.open(style.row());
        body(self);
        self.close();
        id
    }

    pub fn stack(&mut self, style: Style, body: impl FnOnce(&mut Self)) -> NodeId {
        let id = self.open(style.stack());
        body(self);
        self.close();
        id
    }

    pub fn wrap(&mut self, style: Style, body: impl FnOnce(&mut Self)) -> NodeId {
        let id = self.open(style.wrap());
        body(self);
        self.close();
        id
    }

    pub fn scroll(&mut self, style: Style, body: impl FnOnce(&mut Self)) -> NodeId {
        let id = self.open(style.scrolling());
        body(self);
        self.close();
        id
    }

    /// Declares a run of text; the bytes are copied so a formatted buffer can be reused at once.
    pub fn text(&mut self, run: &[u8], style: Style) -> NodeId {
        let room = TEXT_BYTES - self.used;
        debug_assert!(
            run.len() <= room,
            "the declaration ran out of text: {} B for {room} B of room",
            run.len()
        );
        let mut len = run.len().min(room);
        if len < run.len() {
            len = core::str::from_utf8(&run[..len])
                .map(|_| len)
                .unwrap_or_else(|error| error.valid_up_to());
        }
        let start = self.used;
        self.text[start..start + len].copy_from_slice(&run[..len]);
        self.used += len;
        self.tree.push(
            style,
            NodeKind::Text {
                start: start as u16,
                len: len as u16,
            },
            self.current,
        )
    }

    /// Declares a leaf the page paints itself: a sweep, a dial, a band. The closure is the
    /// leaf's own pixels; without a state it is repainted whenever the snapshot moved.
    pub fn custom<F>(&mut self, style: Style, paint: F) -> NodeId
    where
        F: for<'c> Fn(&mut Canvas<'c>, Rect, PaintScreen) + 's,
    {
        self.custom_state(style, UNKNOWN_PAINT, paint)
    }

    /// [`Self::custom`] with a fingerprint of what the leaf draws: an unchanged state and style
    /// leave its pixels alone, so `state` must cover every input of the drawing.
    pub fn custom_state<F>(&mut self, style: Style, state: u32, paint: F) -> NodeId
    where
        F: for<'c> Fn(&mut Canvas<'c>, Rect, PaintScreen) + 's,
    {
        let slot = self.paint_count;
        if usize::from(slot) >= PAINTS {
            debug_assert!(false, "the page wants a painter the panel does not hold");
            return self.node(style);
        }
        self.paint_count += 1;
        self.painters[usize::from(slot)] = Some(alloc::boxed::Box::new(FnPaint(paint)));
        self.tree
            .push(style, NodeKind::Paint { slot, state }, self.current)
    }

    /// The slot `color` is held in for this declaration, so a style can name it in one byte.
    pub fn color(&mut self, color: Color) -> ColorId {
        self.tree.intern(color)
    }

    /// Recolours bytes `start..start + len` of the run `node` was declared with. A span is
    /// paint only: the line it sits on is still the one the node's own metrics broke.
    pub fn span(&mut self, node: NodeId, start: usize, len: usize, style: RunStyle) {
        let Some(base) = self.tree.text_start(node) else {
            debug_assert!(false, "a span needs a run of text");
            return;
        };
        let Some(slot) = self.spans.get_mut(usize::from(self.span_count)) else {
            debug_assert!(false, "the declaration ran out of spans");
            return;
        };
        *slot = Span {
            start: base + start as u16,
            end: base + (start + len) as u16,
            style,
        };
        self.span_count += 1;
    }

    pub fn rect(&self, id: NodeId) -> Rect {
        self.tree.rect(id)
    }

    /// How many nodes the declaration holds.
    pub fn node_count(&self) -> usize {
        self.tree.len()
    }

    /// How many bytes of text the declaration copied, against [`TEXT_BYTES`].
    pub fn text_bytes(&self) -> usize {
        self.used
    }

    /// Every node's rectangle, in declaration order.
    pub fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        self.tree.rects()
    }

    /// Every tagged node's tag and rectangle, in declaration order.
    pub fn tags(&self) -> impl Iterator<Item = (u16, Rect)> + '_ {
        self.tree.tags()
    }

    /// The rectangles of the declared runs, in declaration order.
    pub fn text_rects(&self) -> impl Iterator<Item = Rect> + '_ {
        self.tree.text_rects()
    }

    /// The frame's rectangles, kept for the hit test that runs before the next one.
    pub fn geometry(&self) -> Layout {
        let mut layout = Layout::EMPTY;
        self.geometry_into(&mut layout);
        layout
    }

    /// Writes the geometry into a caller-owned layout, avoiding a stack-sized return on the
    /// paint path.
    pub fn geometry_into(&self, layout: &mut Layout) {
        self.tree.geometry_into(layout);
        layout.set_viewport(self.viewport);
    }

    /// Where the scroll box named `area` sits and how far it can travel, as last laid out.
    pub fn scroll_info(&self, area: ScrollId) -> Option<ScrollInfo> {
        self.tree.scroll_info(area)
    }

    /// Whether the box at `id` is inside a clipping ancestor.
    pub fn clipped(&self, id: NodeId) -> bool {
        self.tree.info(id).clipped
    }

    /// The topmost tagged box under a panel point: the same answer `Layout::at` gives the next
    /// input, clipping included.
    pub fn tag_at(&self, x: i32, y: i32) -> Option<u16> {
        self.geometry().at(x, y)
    }

    /// Projects this declaration's laid-out tree into the scene IR, reusing stable ids by
    /// declaration path from `previous`. Text stays runs with glyph references; custom leaves
    /// become device-rasterised bitmap fallbacks.
    pub fn project_scene(
        &self,
        previous: Option<&crate::ui::scene::Scene>,
    ) -> crate::ui::scene::Scene {
        use super::font::{Chars, Face};
        use crate::ui::scene::{
            BitmapFallback, GlyphRef, Resource, ResourceHash, ResourceKind, SceneBuilder, SceneKey,
            SceneNodeKind, TextRun,
        };
        let palette = self.tree.palette();
        let mut builder = SceneBuilder::new(previous);
        let len = self.tree.len();
        let mut paths = alloc::vec![0u32; len];
        let mut children = alloc::vec![0u16; len + 1];
        let mut open: alloc::vec::Vec<usize> = alloc::vec::Vec::new();
        for index in 0..len {
            let id = NodeId(index as u16);
            let parent = self.tree.parent(id).map(|parent| parent.0 as usize);
            while open.last().is_some_and(|open| Some(*open) != parent) {
                open.pop();
                builder.close();
            }
            let parent_key = parent
                .and_then(|parent| paths.get(parent).copied())
                .unwrap_or(0);
            let slot = parent.map_or(0, |parent| parent + 1);
            let ordinal = children[slot];
            children[slot] = ordinal.saturating_add(1);
            let path = parent_key
                .wrapping_mul(0x9e37_79b9)
                .wrapping_add(u32::from(ordinal))
                .wrapping_add(1);
            paths[index] = path;
            let key = SceneKey(u64::from(path));
            let info = self.tree.info(id);
            let rect = info.rect;
            match info.kind {
                NodeKind::Box => {
                    builder.open(key, rect);
                    open.push(index);
                }
                NodeKind::Text { start, len } => {
                    let bytes = self.text[usize::from(start)..usize::from(start + len)].to_vec();
                    let size_px = if info.style.font_size == 0 {
                        super::font::Metrics::ROOT as u16
                    } else {
                        u16::from(info.style.font_size)
                    };
                    let mut font_key = alloc::vec::Vec::new();
                    font_key.extend_from_slice(b"ui12:");
                    font_key.extend_from_slice(&size_px.to_le_bytes());
                    let font = ResourceHash::of(&font_key);
                    let atlas = ResourceHash::of(&font.0.to_le_bytes());
                    builder.intern_resource(Resource {
                        hash: font,
                        kind: ResourceKind::Font,
                        len: 0,
                        width: 0,
                        height: 0,
                    });
                    builder.intern_resource(Resource {
                        hash: atlas,
                        kind: ResourceKind::GlyphAtlas,
                        len: 0,
                        width: 0,
                        height: 0,
                    });
                    let face = Face::new();
                    let scale = super::font::Metrics::at(size_px).scale();
                    let mut glyphs = alloc::vec::Vec::new();
                    let mut pen: i32 = 0;
                    for ch in Chars::new(&bytes) {
                        let glyph = face.glyph(ch);
                        let advance = glyph.advance.saturating_mul(scale);
                        glyphs.push(GlyphRef {
                            atlas,
                            glyph: (ch as u32 & 0xffff) as u16,
                            x: pen.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
                            y: (glyph.top.saturating_mul(scale as isize))
                                .clamp(i16::MIN as isize, i16::MAX as isize)
                                as i16,
                            advance: advance.min(usize::from(u8::MAX)) as u8,
                        });
                        pen += advance as i32;
                    }
                    let color = palette
                        .get(info.style.color)
                        .map_or(0xffff_ffff, |color| color.0);
                    builder.node(
                        key,
                        rect,
                        SceneNodeKind::Text {
                            run: TextRun {
                                bytes,
                                font,
                                color,
                                size_px,
                                glyphs,
                            },
                        },
                    );
                }
                NodeKind::Paint { slot, state } => {
                    let width = rect.w.max(0).min(i32::from(u16::MAX)) as u16;
                    let height = rect.h.max(0).min(i32::from(u16::MAX)) as u16;
                    let mut seed = alloc::vec::Vec::new();
                    seed.push(slot);
                    seed.extend_from_slice(&state.to_le_bytes());
                    seed.extend_from_slice(&width.to_le_bytes());
                    seed.extend_from_slice(&height.to_le_bytes());
                    let resource = ResourceHash::of(&seed);
                    builder.intern_resource(Resource {
                        hash: resource,
                        kind: ResourceKind::Bitmap,
                        len: u32::from(width) * u32::from(height) * 2,
                        width,
                        height,
                    });
                    builder.node(
                        key,
                        rect,
                        SceneNodeKind::Bitmap(BitmapFallback {
                            resource,
                            width,
                            height,
                        }),
                    );
                }
            }
        }
        while !open.is_empty() {
            open.pop();
            builder.close();
        }
        builder.finish()
    }

    /// Projects the laid-out tree into the versioned semantic control tree: device-pixel
    /// rectangles, control roles/tags, focus and text content.
    pub fn project_semantic(&self) -> crate::ui::semantic::SemanticTree {
        use crate::ui::semantic::{SEMANTIC_VERSION, SemanticNode, SemanticRole, SemanticTree};
        let len = self.tree.len();
        let mut paths = alloc::vec![0u64; len];
        let mut children = alloc::vec![0u16; len + 1];
        let mut labels: alloc::vec::Vec<alloc::vec::Vec<u8>> =
            alloc::vec![alloc::vec::Vec::new(); len];
        for (index, label) in labels.iter_mut().enumerate() {
            let id = NodeId(index as u16);
            let info = self.tree.info(id);
            if let NodeKind::Text { start, len: run } = info.kind {
                *label = self.text[usize::from(start)..usize::from(start + run)].to_vec();
            }
        }
        // Children are pushed after parents, so walking backwards folds every subtree's text
        // into its ancestors; repeated labels are collapsed to keep nested controls readable.
        for index in (1..len).rev() {
            let id = NodeId(index as u16);
            if let Some(parent) = self.tree.parent(id) {
                let child = labels[index].clone();
                append_unique_label(&mut labels[usize::from(parent.0)], &child);
            }
        }
        let mut nodes = alloc::vec::Vec::new();
        for index in 0..len {
            let id = NodeId(index as u16);
            let parent = self.tree.parent(id).map(|parent| parent.0 as usize);
            let parent_key = parent
                .and_then(|parent| paths.get(parent).copied())
                .unwrap_or(0);
            let slot = parent.map_or(0, |parent| parent + 1);
            let ordinal = children[slot];
            children[slot] = ordinal.saturating_add(1);
            let path = parent_key
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                .wrapping_add(u64::from(ordinal))
                .wrapping_add(1);
            paths[index] = path;
            let info = self.tree.info(id);
            let style = info.style;
            let mark = self.semantic_mark(id);
            let role = match info.kind {
                NodeKind::Text { .. } => SemanticRole::Text,
                NodeKind::Paint { .. } => SemanticRole::Custom,
                NodeKind::Box if style.tag != 0 || style.is_focusable() => SemanticRole::Control,
                NodeKind::Box => SemanticRole::Group,
            };
            let kind = mark.map_or_else(
                || match role {
                    SemanticRole::Text => SemanticKind::Text,
                    SemanticRole::Custom => SemanticKind::Custom,
                    SemanticRole::Control => SemanticKind::Button,
                    SemanticRole::Group => SemanticKind::Group,
                },
                |mark| mark.kind,
            );
            let role = if kind.is_control() {
                SemanticRole::Control
            } else {
                role
            };
            let text = labels[index].clone();
            let mut value = alloc::vec::Vec::new();
            if kind.accepts_text() {
                value = text.clone();
            } else if kind.accepts_value() && kind != SemanticKind::Select {
                // Numeric state lives in `number`; leave the label slot for text.
            }
            let disabled = style.is_disabled() || mark.is_some_and(|mark| mark.is_disabled());
            let selected = mark.is_some_and(|mark| mark.is_selected());
            let pressed = mark.is_some_and(|mark| mark.is_pressed());
            nodes.push(SemanticNode {
                key: path,
                parent: parent.map(|parent| paths[parent]),
                rect: info.rect,
                clip: if info.clipped { info.clip } else { info.rect },
                role,
                kind,
                tag: style.tag,
                focusable: style.is_focusable() || kind.is_control(),
                disabled,
                focused: style.tag != 0 && style.tag == self.focus,
                selected,
                pressed,
                clipped: info.clipped,
                text,
                value,
                number: mark.map_or(0, |mark| mark.value_of()),
            });
        }
        let viewport = self.viewport();
        SemanticTree {
            version: SEMANTIC_VERSION,
            width: viewport.width as u16,
            height: viewport.height as u16,
            focus: self.focus,
            nodes,
        }
    }

    /// Lays the declaration out and draws it, when there is a canvas to draw into.
    pub fn paint(&mut self, constraints: BoxConstraints) {
        self.layout(constraints);
        self.draw_all();
    }

    /// Lays the declaration out, records its fingerprints in `next`, and draws only what `source` still
    /// needs. `extra` is pixels the caller draws outside the tree (the debug badge), repainted with every
    /// partial frame. Answers the rectangle set the canvas was narrowed to.
    pub fn paint_measured(
        &mut self,
        constraints: BoxConstraints,
        next: &mut FramePrint,
        source: Source<'_>,
        extra: FrameDamage,
    ) -> FrameDamage {
        self.layout(constraints);
        self.record(next);
        let mut damage = match source {
            Source::Full => FrameDamage::FULL,
            Source::Window(window) => window,
            Source::Diff { prev, moved } => prev.map_or(FrameDamage::FULL, |prev| {
                self.damage_since(prev, next, moved)
            }),
        };
        if damage.is_full() || extra.is_full() {
            damage = FrameDamage::FULL;
        } else {
            for rect in extra.rects() {
                damage.add(*rect);
            }
        }
        // A partial frame starts from the ground: page text is the ground turned over, so a
        // band drawn twice would toggle. The caller filled the frame for `Source::Full`.
        if !matches!(source, Source::Full)
            && let Some(canvas) = self.canvas.as_deref_mut()
        {
            canvas.clear(damage);
            canvas.set_damage(damage);
        }
        self.draw_all();
        damage
    }

    fn draw_all(&mut self) {
        if self.canvas.is_none() {
            return;
        }
        if let Some(probe) = self.screen.probe {
            probe();
        }
        let damage = self
            .canvas
            .as_deref()
            .and_then(|canvas| canvas.damage())
            .unwrap_or(FrameDamage::FULL);
        let mut covers = 0u128;
        for index in 0..self.tree.len() {
            if self.tree.info(NodeId(index as u16)).style.covers() {
                covers |= 1u128 << index;
            }
        }
        for index in 0..self.tree.len() {
            let info = self.tree.info(NodeId(index as u16));
            if self
                .canvas
                .as_deref()
                .is_some_and(|canvas| !canvas.touches(info.rect))
            {
                continue;
            }
            if self.covered(index, info.rect, damage, covers) {
                continue;
            }
            self.draw(info);
        }
    }

    /// Whether every damaged pixel this node could draw is inside a later node that paints its
    /// whole rectangle: the cover redraws them, so this node's are hidden.
    fn covered(&self, index: usize, rect: Rect, damage: FrameDamage, covers: u128) -> bool {
        if damage.is_full() {
            return false;
        }
        let later = u32::try_from(index + 1)
            .ok()
            .and_then(|shift| u128::MAX.checked_shl(shift))
            .map_or(0, |mask| covers & mask);
        damage
            .rects()
            .iter()
            .filter(|area| {
                i32::from(area.x) < rect.right()
                    && i32::from(area.right()) > rect.x
                    && i32::from(area.y) < rect.bottom()
                    && i32::from(area.bottom()) > rect.y
            })
            .all(|area| {
                let mut rest = later;
                while rest != 0 {
                    let at = rest.trailing_zeros() as usize;
                    rest &= rest - 1;
                    let cover = self.tree.info(NodeId(at as u16)).rect;
                    if cover.x <= i32::from(area.x)
                        && cover.y <= i32::from(area.y)
                        && cover.right() >= i32::from(area.right())
                        && cover.bottom() >= i32::from(area.bottom())
                    {
                        return true;
                    }
                }
                false
            })
    }

    /// Hashes the tree's shape and every node's content into `next`.
    fn record(&self, next: &mut FramePrint) {
        let mut structure = 0x811C_9DC5 ^ self.tree.len() as u32;
        next.len = self.tree.len() as u16;
        for (index, slot) in next.content.iter_mut().enumerate().take(self.tree.len()) {
            let info = self.tree.info(NodeId(index as u16));
            let kind = match info.kind {
                NodeKind::Box => 0,
                NodeKind::Text { .. } => 1,
                NodeKind::Paint { slot, .. } => 2 + u32::from(slot),
            };
            structure = mix(structure, kind);
            for value in [info.rect.x, info.rect.y, info.rect.w, info.rect.h] {
                structure = mix(structure, value as u32);
            }
            for value in [info.clip.x, info.clip.y, info.clip.w, info.clip.h] {
                structure = mix(structure, value as u32);
            }
            structure = mix(structure, u32::from(info.clipped));
            *slot = self.content(&info);
        }
        next.structure = structure;
    }

    fn content(&self, info: &NodeInfo) -> u32 {
        let mut hasher = Fnv::seed(info.style.fingerprint());
        match info.kind {
            NodeKind::Box => {}
            NodeKind::Text { start, len } => {
                hasher.write(&self.text[usize::from(start)..usize::from(start + len)]);
                let end = start + len;
                for span in &self.spans[..usize::from(self.span_count)] {
                    if span.end > start && span.start < end {
                        span.start.hash(&mut hasher);
                        span.end.hash(&mut hasher);
                        span.style.fingerprint().hash(&mut hasher);
                    }
                }
            }
            NodeKind::Paint { slot, state } => {
                slot.hash(&mut hasher);
                state.hash(&mut hasher);
            }
        }
        hasher.finish() as u32
    }

    /// The pixels `prev` and `next` disagree on. A different shape cannot be patched, so it is
    /// the whole frame.
    fn damage_since(&self, prev: &FramePrint, next: &FramePrint, moved: bool) -> FrameDamage {
        if prev.structure != next.structure || prev.len != next.len {
            return FrameDamage::FULL;
        }
        let mut damage = FrameDamage::NONE;
        for index in 0..self.tree.len() {
            let info = self.tree.info(NodeId(index as u16));
            let unknown = moved
                && matches!(info.kind, NodeKind::Paint { state, .. } if state == UNKNOWN_PAINT);
            if prev.content[index] != next.content[index] || unknown {
                // `clip` only means something for a node inside a scroll box; an unclipped
                // node's clip is the empty default.
                let rect = if info.clipped {
                    info.rect.intersect(info.clip)
                } else {
                    info.rect
                };
                self.mark_damage(&mut damage, rect);
            }
        }
        damage
    }

    fn mark_damage(&self, damage: &mut FrameDamage, rect: Rect) {
        let (x0, y0) = (
            rect.x.clamp(0, self.width as i32),
            rect.y.clamp(0, self.height as i32),
        );
        let (x1, y1) = (
            rect.right().clamp(0, self.width as i32),
            rect.bottom().clamp(0, self.height as i32),
        );
        if x1 > x0 && y1 > y0 {
            damage.add(DamageRect::new(
                x0 as u16,
                y0 as u16,
                (x1 - x0) as u16,
                (y1 - y0) as u16,
            ));
        }
    }

    /// Lays the declaration out without drawing: the same rectangles a hit test reads.
    pub fn layout(&mut self, constraints: BoxConstraints) {
        self.tree.set_probe(self.screen.probe);
        self.tree.layout(constraints, &self.text[..self.used]);
    }

    fn draw(&mut self, info: NodeInfo) {
        if let Some(probe) = self.screen.probe {
            probe();
        }
        let Self {
            canvas,
            text,
            used,
            tree,
            painters,
            screen,
            spans,
            span_count,
            ..
        } = self;
        let Some(canvas) = canvas.as_deref_mut() else {
            return;
        };
        let palette = tree.palette();
        let mut call = |slot: u8, canvas: &mut Canvas<'_>, rect: Rect| {
            if let Some(painter) = painters[usize::from(slot)].as_ref() {
                painter.paint(canvas, rect, *screen);
            }
        };
        paint::node(
            canvas,
            info,
            &text[..*used],
            &palette,
            &spans[..usize::from(*span_count)],
            &mut call,
        );
    }
}

/// One step of the 32-bit FNV-1a every fingerprint uses. The value is folded whole rather than
/// byte-wise: the structure walk runs once per node per frame.
fn mix(seed: u32, value: u32) -> u32 {
    (seed ^ value).wrapping_mul(0x0100_0193)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgb;
    use crate::light;
    use crate::ui::layout::PX;
    use crate::ui::{DecorationStyle, FontWeight, Length, Overflow, TextAlign};

    /// A ceiling on the declaration's own size, not on a stack: `Panel::declare` boxes it. The
    /// Attitude page's 33 reading rows are the fullest tree.
    #[test]
    fn a_declaration_fits_the_stack_the_panel_core_was_given() {
        let bytes = core::mem::size_of::<Ui<'static, 'static>>();
        assert!(bytes <= 24 * 1024, "a declaration is {bytes} B");
    }

    #[test]
    fn a_scroll_box_clips_the_lines_below_it() {
        const W: usize = 100;
        const H: usize = 100;
        let mut frame = [0u8; W * H * 2];
        let mut canvas = Canvas::new(&mut frame, W, H, None);
        let mut ui = Ui::new(&mut canvas, PaintScreen::default());
        ui.scroll(Style::new().height(40), |ui| {
            for _ in 0..8 {
                ui.text(b"WWWWWWWW", Style::new().nowrap());
            }
        });
        ui.paint(BoxConstraints::tight(100 * PX, 100 * PX));
        let canvas = ui.into_canvas().expect("a canvas was handed in");
        let frame = canvas.frame();
        let drawn = |x: usize, y: usize| {
            let at = (y * W + x) * 2;
            frame[at] != 0 || frame[at + 1] != 0
        };
        assert!((0..40).any(|y| (0..W).any(|x| drawn(x, y))), "in the box");
        assert!(
            !(41..H).any(|y| (0..W).any(|x| drawn(x, y))),
            "below the box is empty"
        );
    }

    #[test]
    fn a_run_wider_than_its_box_is_cut_and_can_be_marked() {
        const W: usize = 80;
        const H: usize = 20;
        let drawn = |overflow: Overflow| -> usize {
            let mut frame = [0u8; W * H * 2];
            let mut canvas = Canvas::new(&mut frame, W, H, None);
            let mut ui = Ui::new(&mut canvas, PaintScreen::default());
            ui.column(Style::new().width(30), |ui| {
                ui.text(b"WWWWWWWW", Style::new().nowrap().overflow(overflow));
            });
            ui.paint(BoxConstraints::tight(80 * PX, 20 * PX));
            let frame = ui.into_canvas().expect("a canvas was handed in").frame();
            (0..W * H)
                .filter(|at| frame[at * 2] != 0 || frame[at * 2 + 1] != 0)
                .count()
        };
        let clip = drawn(Overflow::Clip);
        assert!(clip > 0, "the cut run still draws");
        assert!(
            drawn(Overflow::Ellipsis) < clip,
            "the mark is drawn, but one glyph less of the run is"
        );
    }

    #[test]
    fn a_marked_run_keeps_its_alignment() {
        const W: usize = 40;
        const H: usize = 12;
        let first = |align: TextAlign| -> usize {
            let mut frame = [0u8; W * H * 2];
            let mut canvas = Canvas::new(&mut frame, W, H, None);
            let mut ui = Ui::new(&mut canvas, PaintScreen::default());
            ui.column(Style::new().width(32), |ui| {
                ui.text(
                    b"WWWWWWWW",
                    Style::new().nowrap().ellipsis().text_align(align),
                );
            });
            ui.paint(BoxConstraints::tight(40 * PX, 12 * PX));
            let frame = ui.into_canvas().expect("a canvas was handed in").frame();
            (0..W)
                .find(|x| {
                    (0..H).any(|y| frame[(y * W + x) * 2] != 0 || frame[(y * W + x) * 2 + 1] != 0)
                })
                .expect("the run draws")
        };
        let start = first(TextAlign::Start);
        assert_eq!(
            first(TextAlign::Center) - start,
            1,
            "two pixels of slack, one either side"
        );
        assert_eq!(first(TextAlign::End) - start, 2);
    }

    #[test]
    fn a_text_node_lays_its_own_paper() {
        const W: usize = 40;
        const H: usize = 20;
        let mut frame = [0u8; W * H * 2];
        let mut canvas = Canvas::new(&mut frame, W, H, None);
        let mut ui = Ui::new(&mut canvas, PaintScreen::default());
        let paper = ui.color(Color::rgb(0xFF, 0xFF, 0xFF));
        ui.text(
            b"X",
            Style::new()
                .width(24)
                .height(16)
                .radius(4)
                .background(paper)
                .text_align(TextAlign::Center),
        );
        ui.paint(BoxConstraints::tight(40 * PX, 20 * PX));
        let frame = ui.into_canvas().expect("a canvas was handed in").frame();
        let pixel = |x: usize, y: usize| {
            u16::from_be_bytes([frame[(y * W + x) * 2], frame[(y * W + x) * 2 + 1]])
        };
        assert_eq!(pixel(0, 0), 0, "the rounded corner is cut away");
        assert_eq!(pixel(12, 8), 0xFFFF, "the paper covers the box");
        assert!(
            (0..W).any(|x| (0..H).any(|y| pixel(x, y) == 0)),
            "the run is still drawn over the paper"
        );
    }

    #[test]
    fn a_nowrap_run_honours_centre_and_end() {
        const W: usize = 40;
        const H: usize = 24;
        let left_of = |align: TextAlign| {
            let mut frame = [0u8; W * H * 2];
            let mut canvas = Canvas::new(&mut frame, W, H, None);
            let mut ui = Ui::new(&mut canvas, PaintScreen::default());
            ui.text(
                b"V",
                Style::new().width(24).height(24).nowrap().text_align(align),
            );
            ui.paint(BoxConstraints::tight(40 * PX, 24 * PX));
            let frame = ui.into_canvas().expect("a canvas was handed in").frame();
            (0..W)
                .find(|&x| {
                    (0..H).any(|y| frame[(y * W + x) * 2] != 0 || frame[(y * W + x) * 2 + 1] != 0)
                })
                .expect("the run left a mark")
        };
        assert_eq!(left_of(TextAlign::Start), 0);
        assert!(left_of(TextAlign::Center) > 4, "the run sits in the middle");
        assert!(
            left_of(TextAlign::End) > left_of(TextAlign::Center),
            "the run ends at the box's right edge"
        );
    }

    #[test]
    fn nowrap_text_paints_only_inside_its_box() {
        const W: usize = 100;
        const H: usize = 24;
        let mut frame = [0u8; W * H * 2];
        let mut canvas = Canvas::new(&mut frame, W, H, None);
        let mut ui = Ui::new(&mut canvas, PaintScreen::default());
        ui.text(b"WWWWWWWWWW", Style::new().width(30).nowrap());
        ui.paint(BoxConstraints::tight(100 * PX, 24 * PX));
        let canvas = ui.into_canvas().expect("a canvas was handed in");
        let frame = canvas.frame();
        let drawn = |x: usize, y: usize| {
            let at = (y * W + x) * 2;
            frame[at] != 0 || frame[at + 1] != 0
        };
        assert!(
            (0..30).any(|x| (0..12).any(|y| drawn(x, y))),
            "the box is drawn"
        );
        assert!(
            !(30..W).any(|x| (0..12).any(|y| drawn(x, y))),
            "nothing leaves the box"
        );
    }

    #[test]
    fn a_descender_reaches_the_bottom_of_its_line_box() {
        const W: usize = 64;
        const H: usize = 60;
        let mut frame = [0u8; W * H * 2];
        let mut canvas = Canvas::new(&mut frame, W, H, None);
        let mut ui = Ui::new(&mut canvas, PaintScreen::default());
        // `g` reaches below the baseline; the 24 px line box is the face's ascent plus descent.
        ui.text(
            b"g",
            Style::new().nowrap().height(24).font_size(Length::Px(24)),
        );
        ui.paint(BoxConstraints::tight(64 * PX, 60 * PX));
        let canvas = ui.into_canvas().expect("a canvas was handed in");
        let frame = canvas.frame();
        let drawn = |x: usize, y: usize| {
            let at = (y * W + x) * 2;
            frame[at] != 0 || frame[at + 1] != 0
        };
        assert!(
            (20..24).any(|y| (0..W).any(|x| drawn(x, y))),
            "the descender fills its own line box"
        );
    }

    #[test]
    fn a_run_naming_a_colour_is_painted_in_it() {
        const W: usize = 40;
        const H: usize = 24;
        let mut frame = [0u8; W * H * 2];
        let mut canvas = Canvas::new(&mut frame, W, H, None);
        let mut ui = Ui::new(&mut canvas, PaintScreen::default());
        let red = ui.color(Color::rgb(0xFF, 0, 0));
        ui.text(b"X", Style::new().nowrap().color(red));
        ui.paint(BoxConstraints::tight(40 * PX, 24 * PX));
        let canvas = ui.into_canvas().expect("a canvas was handed in");
        let frame = canvas.frame();
        let red = light::rgb565(Rgb(0xFF, 0, 0)).to_be_bytes();
        assert!(
            frame.as_chunks::<2>().0.contains(&red),
            "the run is in the declared colour"
        );
    }

    const W: usize = 48;
    const H: usize = 24;

    fn raster(run: &[u8], style: Style, spans: &[(usize, usize, RunStyle)]) -> alloc::vec::Vec<u8> {
        let mut frame = alloc::vec![0u8; W * H * 2];
        {
            let mut canvas = Canvas::new(&mut frame, W, H, None);
            let mut ui = Ui::new(&mut canvas, PaintScreen::default());
            let red = ui.color(Color::rgb(0xF0, 0x20, 0x20));
            let id = ui.text(run, style.nowrap());
            for (start, len, span) in spans {
                let span = if span.color.0 == 0 {
                    span.color(red)
                } else {
                    *span
                };
                ui.span(id, *start, *len, span);
            }
            ui.paint(BoxConstraints::tight(48 * PX, 24 * PX));
        }
        frame
    }

    fn count(frame: &[u8]) -> usize {
        frame
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pixel| pixel.iter().any(|byte| *byte != 0))
            .count()
    }

    fn row_count(frame: &[u8], row: usize) -> usize {
        (0..W)
            .filter(|&x| {
                let at = (row * W + x) * 2;
                frame[at] != 0 || frame[at + 1] != 0
            })
            .count()
    }

    #[test]
    fn a_span_recolours_only_its_own_bytes() {
        let frame = raster(b"AB", Style::new(), &[(0, 1, RunStyle::default())]);
        let red = light::rgb565(Rgb(0xF0, 0x20, 0x20)).to_be_bytes();
        let red_in = |from: usize, to: usize| {
            (from..to).any(|x| {
                (0..H).any(|y| {
                    let at = (y * W + x) * 2;
                    frame[at..at + 2] == red
                })
            })
        };
        assert!(red_in(0, 6), "the first glyph takes the span's colour");
        assert!(!red_in(7, 13), "the next keeps the inverted ground");
    }

    #[test]
    fn a_heavy_weight_lays_down_more_coverage_and_a_taller_size_more_still() {
        let plain = count(&raster(b"HHHH", Style::new(), &[]));
        let bold = count(&raster(
            b"HHHH",
            Style::new().font_weight(FontWeight::Bold),
            &[],
        ));
        let large = count(&raster(
            b"HHHH",
            Style::new().font_size(Length::Px(24)),
            &[],
        ));
        assert!(bold > plain, "bold {bold} vs plain {plain}");
        assert!(large > bold, "24 px {large} vs bold {bold}");
    }

    #[test]
    fn an_underline_draws_a_rule_below_the_baseline() {
        let plain = row_count(&raster(b"HHHH", Style::new(), &[]), 11);
        let underlined = row_count(&raster(b"HHHH", Style::new().underline(), &[]), 11);
        assert_eq!(plain, 0);
        assert!(underlined >= 20, "the rule spans the run: {underlined} px");
    }

    /// One declaration of `build`, measured headless, and the damage it needs against
    /// `prev`.
    fn damage_of(
        prev: Option<&FramePrint>,
        moved: bool,
        build: impl FnOnce(&mut Ui<'_, '_>),
    ) -> (FramePrint, FrameDamage) {
        let mut print = FramePrint::new();
        let mut ui = Ui::headless(40, 30, PaintScreen::default());
        build(&mut ui);
        let damage = ui.paint_measured(
            BoxConstraints::tight(40 * PX, 30 * PX),
            &mut print,
            Source::Diff { prev, moved },
            FrameDamage::NONE,
        );
        (print, damage)
    }

    fn leaf(ui: &mut Ui<'_, '_>) {
        ui.custom(Style::new().width(10).height(10), |_, _, _| {});
    }

    #[test]
    fn an_unstated_custom_slot_repaints_when_the_snapshot_moves() {
        let (first, full) = damage_of(None, false, leaf);
        assert!(
            full.is_full(),
            "the first frame has nothing to compare with"
        );

        let (_, still) = damage_of(Some(&first), false, leaf);
        assert_eq!(still, FrameDamage::NONE, "a still snapshot leaves it alone");

        let (_, moved) = damage_of(Some(&first), true, leaf);
        assert_eq!(moved.rects(), &[DamageRect::new(0, 0, 10, 10)]);
    }

    #[test]
    fn a_stated_custom_slot_repaints_only_when_its_state_moves() {
        let state = |ui: &mut Ui<'_, '_>, state: u32| {
            ui.custom_state(Style::new().width(10).height(10), state, |_, _, _| {});
        };
        let (first, _) = damage_of(None, false, |ui| state(ui, 1));
        let (_, same) = damage_of(Some(&first), true, |ui| state(ui, 1));
        assert_eq!(same, FrameDamage::NONE, "the picture did not move");
        let (_, moved) = damage_of(Some(&first), false, |ui| state(ui, 2));
        assert_eq!(moved.rects(), &[DamageRect::new(0, 0, 10, 10)]);
    }

    #[test]
    fn a_different_tree_cannot_be_patched() {
        let (first, _) = damage_of(None, false, leaf);
        let (_, grown) = damage_of(Some(&first), false, |ui| {
            leaf(ui);
            ui.custom(Style::new().width(5).height(5), |_, _, _| {});
        });
        assert!(grown.is_full(), "one more node moves the pixels under it");
    }

    #[test]
    fn a_run_that_changes_its_bytes_repaints_its_rectangle() {
        let run = |ui: &mut Ui<'_, '_>, text: &'static [u8]| {
            ui.text(text, Style::new().width(20).height(10).nowrap());
        };
        let (first, _) = damage_of(None, false, |ui| run(ui, b"AB"));
        let (_, changed) = damage_of(Some(&first), false, |ui| run(ui, b"AC"));
        assert_eq!(changed.rects(), &[DamageRect::new(0, 0, 20, 10)]);
    }

    #[test]
    fn a_leaf_that_moves_the_layout_is_a_whole_frame() {
        let styled = |ui: &mut Ui<'_, '_>, width: i16| {
            ui.custom(Style::new().width(width).height(10), |_, _, _| {});
        };
        let (first, _) = damage_of(None, false, |ui| styled(ui, 10));
        let (_, resized) = damage_of(Some(&first), false, |ui| styled(ui, 12));
        assert!(
            resized.is_full(),
            "a leaf that grew moves the boxes after it"
        );
    }

    #[test]
    fn every_decoration_style_marks_the_line() {
        for style in [
            DecorationStyle::Solid,
            DecorationStyle::Double,
            DecorationStyle::Dotted,
            DecorationStyle::Dashed,
            DecorationStyle::Wavy,
        ] {
            let frame = raster(
                b"HHHH",
                Style::new().underline().decoration_style(style),
                &[],
            );
            assert!(
                row_count(&frame, 11) + row_count(&frame, 12) > 0,
                "{style:?}"
            );
        }
    }

    #[test]
    fn a_ui_projects_to_stable_scene_nodes_with_text_runs_and_bitmap_fallback() {
        let declaration = |ui: &mut Ui<'_, '_>, value: &[u8]| {
            ui.column(Style::new().width(100).height(40), |ui| {
                ui.text(value, Style::new().width(80).height(12).nowrap());
                ui.custom(Style::new().width(20).height(10), |_, _, _| {});
            });
        };
        let make = |value: &[u8], previous: Option<&crate::ui::scene::Scene>| {
            let mut ui = Ui::headless(100, 40, PaintScreen::default());
            declaration(&mut ui, value);
            ui.layout(BoxConstraints::tight(100 * PX, 40 * PX));
            ui.project_scene(previous)
        };
        let first = make(b"one", None);
        assert_eq!(
            first.nodes().count(),
            4,
            "implicit root, page group, text run, bitmap leaf"
        );
        let text = first
            .nodes()
            .find_map(|node| match &node.kind {
                crate::ui::scene::SceneNodeKind::Text { run } => Some(run),
                _ => None,
            })
            .expect("text run");
        assert_eq!(text.bytes, b"one");
        assert_eq!(text.glyphs.len(), 3);
        assert!(first.has_resource(text.font));
        assert!(
            first
                .nodes()
                .any(|node| matches!(node.kind, crate::ui::scene::SceneNodeKind::Bitmap(_)))
        );
        let ids: alloc::vec::Vec<_> = first.nodes().map(|node| node.id).collect();
        let same = make(b"one", Some(&first));
        assert!(same.diff(&first).is_empty());
        assert_eq!(
            same.nodes()
                .map(|node| node.id)
                .collect::<alloc::vec::Vec<_>>(),
            ids
        );
        let changed = make(b"two", Some(&first));
        let patch = changed.diff(&first);
        assert!(!patch.full);
        assert_eq!(patch.nodes.len(), 1, "only the text node moved");
    }

    #[test]
    fn a_ui_projects_a_semantic_tree_with_device_geometry_and_focus() {
        let mut ui = Ui::headless(120, 80, PaintScreen::default());
        ui.column(Style::new().width(120).height(80), |ui| {
            ui.text(b"lamp", Style::new().width(80).height(12).nowrap());
            ui.custom(
                Style::new().width(40).height(20).tag(7).focusable(),
                |_, _, _| {},
            );
        });
        ui.layout(BoxConstraints::tight(120 * PX, 80 * PX));
        ui.focus(7);
        let tree = ui.project_semantic();
        assert_eq!(tree.version, crate::ui::SEMANTIC_VERSION);
        assert_eq!((tree.width, tree.height), (120, 80));
        assert_eq!(tree.focus, 7);
        let control = tree.controls().next().expect("tagged control");
        assert_eq!(control.tag, 7);
        assert!(control.focusable && control.focused);
        assert!(control.rect.w > 0 && control.rect.h > 0, "{control:?}");
        let text = tree
            .nodes
            .iter()
            .find(|node| matches!(node.role, crate::ui::SemanticRole::Text))
            .expect("text node");
        assert_eq!(text.text, b"lamp");
        assert!(tree.node(control.key).is_some());
        assert_eq!(tree.node(control.key).unwrap().parent, text.parent);
    }

    #[test]
    fn semantic_projection_marks_controls_aggregates_labels_and_keeps_clip() {
        let mut ui = Ui::headless(120, 100, PaintScreen::default());
        ui.scroll(Style::new().width(120).height(60), |ui| {
            let button = ui.column(
                Style::new().width(100).height(20).tag(3).focusable(),
                |ui| {
                    ui.text(b"Save", Style::new().nowrap());
                },
            );
            ui.mark_semantic(
                button,
                crate::ui::SemanticMark::new(crate::ui::SemanticKind::Button)
                    .selected(true)
                    .pressed(true),
            );
            let check = ui.column(Style::new().width(100).height(20).tag(4), |ui| {
                ui.text(b"Same", Style::new().nowrap());
                ui.text(b"Same", Style::new().nowrap());
            });
            ui.mark_semantic(
                check,
                crate::ui::SemanticMark::new(crate::ui::SemanticKind::Checkbox)
                    .value(1)
                    .disabled(true),
            );
        });
        ui.layout(BoxConstraints::tight(120 * PX, 100 * PX));
        ui.focus(3);
        let tree = ui.project_semantic();
        let button = tree.by_tag(3).expect("button");
        assert_eq!(button.kind, crate::ui::SemanticKind::Button);
        assert!(button.focused && button.selected && button.pressed);
        assert_eq!(button.text, b"Save");
        let check = tree.by_tag(4).expect("checkbox");
        assert_eq!(check.kind, crate::ui::SemanticKind::Checkbox);
        assert!(check.disabled);
        assert_eq!(check.number, 1);
        assert_eq!(
            check.text, b"Same",
            "repeated descendant text is deduplicated"
        );
        let clipped = tree
            .nodes
            .iter()
            .filter(|node| node.clipped)
            .collect::<alloc::vec::Vec<_>>();
        assert!(!clipped.is_empty(), "scroll children report clipping");
        assert!(
            clipped
                .iter()
                .all(|node| node.clip.x >= 0 && node.clip.y >= 0),
            "clip stays in device pixels"
        );
    }
}

fn append_unique_label(target: &mut alloc::vec::Vec<u8>, child: &[u8]) {
    if child.is_empty() {
        return;
    }
    if target.is_empty() {
        target.extend_from_slice(child);
        return;
    }
    if target == child || target.windows(child.len()).any(|window| window == child) {
        return;
    }
    target.push(b' ');
    target.extend_from_slice(child);
}
