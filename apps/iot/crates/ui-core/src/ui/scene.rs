//! Device scene IR shared by semantic projection and the generic browser renderer.
//!
//! Nodes carry stable keys and ids, text stays runs with glyph resource references, and any
//! unsupported or expensive leaf can fall back to a device-rasterised bitmap resource.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::Rect;

pub const SCENE_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResourceHash(pub u32);

impl ResourceHash {
    pub fn of(bytes: &[u8]) -> Self {
        let mut hash = 0x811c_9dc5u32;
        for byte in bytes {
            hash ^= u32::from(*byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
        Self(hash)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Font,
    GlyphAtlas,
    Image,
    Bitmap,
}

/// One hash-addressed resource advertised in the scene; bytes ride a separate cache lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resource {
    pub hash: ResourceHash,
    pub kind: ResourceKind,
    pub len: u32,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SceneNodeId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SceneKey(pub u64);

impl SceneKey {
    pub const fn of(tag: u16, index: u16) -> Self {
        Self((tag as u64) << 32 | index as u64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphRef {
    pub atlas: ResourceHash,
    pub glyph: u16,
    pub x: i16,
    pub y: i16,
    pub advance: u8,
}

/// Text is never flattened to pixels: the run and its glyph references stay inspectable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRun {
    pub bytes: Vec<u8>,
    pub font: ResourceHash,
    pub color: u32,
    pub size_px: u16,
    pub glyphs: Vec<GlyphRef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawOp {
    FillRect { rect: Rect, color: u32 },
    StrokeRect { rect: Rect, color: u32, width: u8 },
    Clip { rect: Rect },
    ResetClip,
    Image { rect: Rect, resource: ResourceHash },
    Text { rect: Rect, run: TextRun },
}

/// A device-rasterised bitmap leaf used when the browser cannot or should not draw the node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitmapFallback {
    pub resource: ResourceHash,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneNodeKind {
    Group { children: Vec<SceneNodeId> },
    DisplayList { ops: Vec<DrawOp> },
    Text { run: TextRun },
    Image { resource: ResourceHash },
    Bitmap(BitmapFallback),
}

impl SceneNodeKind {
    fn tag(&self) -> u8 {
        match self {
            Self::Group { .. } => 0,
            Self::DisplayList { .. } => 1,
            Self::Text { .. } => 2,
            Self::Image { .. } => 3,
            Self::Bitmap(_) => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneNode {
    pub id: SceneNodeId,
    pub key: SceneKey,
    pub rect: Rect,
    pub kind: SceneNodeKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    pub version: u16,
    nodes: Vec<Option<SceneNode>>,
    roots: Vec<SceneNodeId>,
    resources: Vec<Resource>,
    next_id: u32,
}

impl Scene {
    pub const fn new() -> Self {
        Self {
            version: SCENE_VERSION,
            nodes: Vec::new(),
            roots: Vec::new(),
            resources: Vec::new(),
            next_id: 1,
        }
    }

    pub fn nodes(&self) -> impl Iterator<Item = &SceneNode> {
        self.nodes.iter().flatten()
    }

    pub fn node(&self, id: SceneNodeId) -> Option<&SceneNode> {
        self.nodes
            .get(id.0.checked_sub(1)? as usize)
            .and_then(Option::as_ref)
    }

    pub fn roots(&self) -> &[SceneNodeId] {
        &self.roots
    }

    pub fn resources(&self) -> &[Resource] {
        &self.resources
    }

    /// Registers a resource by hash; a duplicate hash is a cache hit and changes nothing.
    pub fn intern_resource(&mut self, resource: Resource) -> bool {
        if self
            .resources
            .iter()
            .any(|known| known.hash == resource.hash)
        {
            return false;
        }
        self.resources.push(resource);
        true
    }

    pub fn has_resource(&self, hash: ResourceHash) -> bool {
        self.resources.iter().any(|resource| resource.hash == hash)
    }

    /// Incremental difference against an older scene. A different version or root set asks
    /// for a full baseline; otherwise only changed, added or removed nodes travel.
    pub fn diff(&self, previous: &Scene) -> ScenePatch {
        if self.version != previous.version || self.roots != previous.roots {
            return ScenePatch {
                full: true,
                nodes: self.nodes.iter().flatten().cloned().collect(),
                removed: previous
                    .nodes
                    .iter()
                    .flatten()
                    .map(|node| node.id)
                    .collect(),
                resources: self.resources.clone(),
            };
        }
        let mut nodes = Vec::new();
        let mut removed = Vec::new();
        for node in self.nodes.iter().flatten() {
            if previous.node(node.id) != Some(node) {
                nodes.push(node.clone());
            }
        }
        for node in previous.nodes.iter().flatten() {
            if self.node(node.id).is_none() {
                removed.push(node.id);
            }
        }
        let resources = self
            .resources
            .iter()
            .filter(|resource| !previous.has_resource(resource.hash))
            .copied()
            .collect();
        ScenePatch {
            full: false,
            nodes,
            removed,
            resources,
        }
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    /// Applies one decoded patch, keeping node ids stable and retaining resources already seen.
    pub fn apply_patch(&mut self, patch: &ScenePatch) {
        if patch.full {
            self.nodes.clear();
            self.roots.clear();
        }
        for id in &patch.removed {
            if let Some(slot) = self.nodes.get_mut((id.0 as usize).saturating_sub(1)) {
                *slot = None;
            }
        }
        for node in &patch.nodes {
            let index = (node.id.0 as usize).saturating_sub(1);
            if self.nodes.len() <= index {
                self.nodes.resize(index + 1, None);
            }
            self.nodes[index] = Some(node.clone());
            self.next_id = self.next_id.max(node.id.0.wrapping_add(1));
        }
        for resource in &patch.resources {
            self.intern_resource(*resource);
        }
        let mut children = BTreeMap::new();
        for node in self.nodes.iter().flatten() {
            if let SceneNodeKind::Group { children: list } = &node.kind {
                children.insert(node.id, list.clone());
            }
        }
        self.roots.clear();
        let mut referenced = Vec::new();
        for list in children.values() {
            referenced.extend_from_slice(list);
        }
        for node in self.nodes.iter().flatten() {
            if !referenced.contains(&node.id) {
                self.roots.push(node.id);
            }
        }
    }
}

/// One incremental update: upserted nodes, removed ids and any new resources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenePatch {
    pub full: bool,
    pub nodes: Vec<SceneNode>,
    pub removed: Vec<SceneNodeId>,
    pub resources: Vec<Resource>,
}

impl ScenePatch {
    pub fn is_empty(&self) -> bool {
        !self.full && self.nodes.is_empty() && self.removed.is_empty() && self.resources.is_empty()
    }

    /// Splits the patch into at most `max_nodes` node chunks, keeping the full flag on the
    /// first chunk and resources with it.
    pub fn chunks(&self, max_nodes: usize) -> Vec<ScenePatch> {
        let limit = max_nodes.max(1);
        if self.nodes.len() <= limit {
            return alloc::vec![self.clone()];
        }
        let mut chunks = Vec::new();
        let mut rest = &self.nodes[..];
        let mut first = true;
        while !rest.is_empty() {
            let take = rest.len().min(limit);
            chunks.push(ScenePatch {
                full: first && self.full,
                nodes: rest[..take].to_vec(),
                removed: if first {
                    self.removed.clone()
                } else {
                    Vec::new()
                },
                resources: if first {
                    self.resources.clone()
                } else {
                    Vec::new()
                },
            });
            rest = &rest[take..];
            first = false;
        }
        chunks
    }
}

/// Builds a fresh scene while reusing node ids of matching keys from the previous one.
pub struct SceneBuilder<'a> {
    scene: Scene,
    previous_by_key: BTreeMap<SceneKey, SceneNodeId>,
    parents: Vec<SceneNodeId>,
    previous: Option<&'a Scene>,
}

impl<'a> SceneBuilder<'a> {
    pub fn new(previous: Option<&'a Scene>) -> Self {
        let mut previous_by_key = BTreeMap::new();
        if let Some(previous) = previous {
            for node in previous.nodes() {
                previous_by_key.insert(node.key, node.id);
            }
        }
        let mut scene = Scene::new();
        if let Some(previous) = previous {
            scene.next_id = previous
                .nodes()
                .map(|node| node.id.0)
                .max()
                .unwrap_or(0)
                .wrapping_add(1);
        }
        Self {
            scene,
            previous_by_key,
            parents: Vec::new(),
            previous,
        }
    }

    pub fn node(&mut self, key: SceneKey, rect: Rect, kind: SceneNodeKind) -> SceneNodeId {
        let previous = self.previous_by_key.get(&key).copied().filter(|id| {
            self.previous
                .and_then(|scene| scene.node(*id))
                .is_some_and(|node| node.kind.tag() == kind.tag())
        });
        let id = match previous {
            Some(id) => id,
            None => {
                let id = SceneNodeId(self.scene.next_id);
                self.scene.next_id = self.scene.next_id.wrapping_add(1);
                id
            }
        };
        let index = (id.0 - 1) as usize;
        if self.scene.nodes.len() <= index {
            self.scene.nodes.resize(index + 1, None);
        }
        let node = SceneNode {
            id,
            key,
            rect,
            kind,
        };
        self.scene.nodes[index] = Some(node);
        if let Some(parent) = self.parents.last().copied() {
            if let Some(Some(parent_node)) = self.scene.nodes.get_mut((parent.0 - 1) as usize)
                && let SceneNodeKind::Group { children } = &mut parent_node.kind
            {
                children.push(id);
            }
        } else if !self.scene.roots.contains(&id) {
            self.scene.roots.push(id);
        }
        id
    }

    pub fn open(&mut self, key: SceneKey, rect: Rect) -> SceneNodeId {
        let id = self.node(
            key,
            rect,
            SceneNodeKind::Group {
                children: Vec::new(),
            },
        );
        self.parents.push(id);
        id
    }

    pub fn close(&mut self) {
        self.parents.pop();
    }

    pub fn intern_resource(&mut self, resource: Resource) -> bool {
        self.scene.intern_resource(resource)
    }

    pub fn finish(&mut self) -> Scene {
        core::mem::take(&mut self.scene)
    }
}

impl ScenePatch {
    fn write_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn write_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn write_i32(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn write_rect(out: &mut Vec<u8>, rect: Rect) {
        Self::write_i32(out, rect.x);
        Self::write_i32(out, rect.y);
        Self::write_i32(out, rect.w);
        Self::write_i32(out, rect.h);
    }

    fn write_run(out: &mut Vec<u8>, run: &TextRun) {
        Self::write_u32(out, run.font.0);
        Self::write_u32(out, run.color);
        Self::write_u16(out, run.size_px);
        Self::write_u16(out, run.bytes.len() as u16);
        out.extend_from_slice(&run.bytes);
        Self::write_u16(out, run.glyphs.len() as u16);
        for glyph in &run.glyphs {
            Self::write_u32(out, glyph.atlas.0);
            Self::write_u16(out, glyph.glyph);
            out.extend_from_slice(&glyph.x.to_le_bytes());
            out.extend_from_slice(&glyph.y.to_le_bytes());
            out.push(glyph.advance);
        }
    }

    /// Deterministic wire form for a patch: node upserts, removals and resources in one blob.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"VSC1");
        out.push(u8::from(self.full));
        Self::write_u16(&mut out, self.nodes.len() as u16);
        Self::write_u16(&mut out, self.removed.len() as u16);
        Self::write_u16(&mut out, self.resources.len() as u16);
        for node in &self.nodes {
            Self::write_u32(&mut out, node.id.0);
            out.extend_from_slice(&node.key.0.to_le_bytes());
            Self::write_rect(&mut out, node.rect);
            match &node.kind {
                SceneNodeKind::Group { children } => {
                    out.push(0);
                    Self::write_u16(&mut out, children.len() as u16);
                    for child in children {
                        Self::write_u32(&mut out, child.0);
                    }
                }
                SceneNodeKind::DisplayList { ops } => {
                    out.push(1);
                    Self::write_u16(&mut out, ops.len() as u16);
                    for op in ops {
                        match op {
                            DrawOp::FillRect { rect, color } => {
                                out.push(0);
                                Self::write_rect(&mut out, *rect);
                                Self::write_u32(&mut out, *color);
                            }
                            DrawOp::StrokeRect { rect, color, width } => {
                                out.push(1);
                                Self::write_rect(&mut out, *rect);
                                Self::write_u32(&mut out, *color);
                                out.push(*width);
                            }
                            DrawOp::Clip { rect } => {
                                out.push(2);
                                Self::write_rect(&mut out, *rect);
                            }
                            DrawOp::ResetClip => out.push(3),
                            DrawOp::Image { rect, resource } => {
                                out.push(4);
                                Self::write_rect(&mut out, *rect);
                                Self::write_u32(&mut out, resource.0);
                            }
                            DrawOp::Text { rect, run } => {
                                out.push(5);
                                Self::write_rect(&mut out, *rect);
                                Self::write_run(&mut out, run);
                            }
                        }
                    }
                }
                SceneNodeKind::Text { run } => {
                    out.push(2);
                    Self::write_run(&mut out, run);
                }
                SceneNodeKind::Image { resource } => {
                    out.push(3);
                    Self::write_u32(&mut out, resource.0);
                }
                SceneNodeKind::Bitmap(bitmap) => {
                    out.push(4);
                    Self::write_u32(&mut out, bitmap.resource.0);
                    Self::write_u16(&mut out, bitmap.width);
                    Self::write_u16(&mut out, bitmap.height);
                }
            }
        }
        for id in &self.removed {
            Self::write_u32(&mut out, id.0);
        }
        for resource in &self.resources {
            Self::write_u32(&mut out, resource.hash.0);
            out.push(match resource.kind {
                ResourceKind::Font => 0,
                ResourceKind::GlyphAtlas => 1,
                ResourceKind::Image => 2,
                ResourceKind::Bitmap => 3,
            });
            Self::write_u32(&mut out, resource.len);
            Self::write_u16(&mut out, resource.width);
            Self::write_u16(&mut out, resource.height);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut at = 0usize;
        let take = |at: &mut usize, len: usize| -> Option<&[u8]> {
            let end = at.checked_add(len)?;
            let slice = bytes.get(*at..end)?;
            *at = end;
            Some(slice)
        };
        let u8_at = |at: &mut usize| take(at, 1).map(|b| b[0]);
        let u16_at = |at: &mut usize| take(at, 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at =
            |at: &mut usize| take(at, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let i32_at =
            |at: &mut usize| take(at, 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let rect_at = |at: &mut usize| -> Option<Rect> {
            Some(Rect::new(
                i32_at(at)?,
                i32_at(at)?,
                i32_at(at)?,
                i32_at(at)?,
            ))
        };
        let run_at = |at: &mut usize| -> Option<TextRun> {
            let font = ResourceHash(u32_at(at)?);
            let color = u32_at(at)?;
            let size_px = u16_at(at)?;
            let len = usize::from(u16_at(at)?);
            let text = take(at, len)?.to_vec();
            let count = usize::from(u16_at(at)?);
            let mut glyphs = Vec::with_capacity(count);
            for _ in 0..count {
                let atlas = ResourceHash(u32_at(at)?);
                let glyph = u16_at(at)?;
                let x = i16::from_le_bytes([take(at, 1)?[0], take(at, 1)?[0]]);
                let y = i16::from_le_bytes([take(at, 1)?[0], take(at, 1)?[0]]);
                let advance = u8_at(at)?;
                glyphs.push(GlyphRef {
                    atlas,
                    glyph,
                    x,
                    y,
                    advance,
                });
            }
            Some(TextRun {
                bytes: text,
                font,
                color,
                size_px,
                glyphs,
            })
        };
        if take(&mut at, 4)? != b"VSC1" {
            return None;
        }
        let full = u8_at(&mut at)? != 0;
        let node_count = usize::from(u16_at(&mut at)?);
        let removed_count = usize::from(u16_at(&mut at)?);
        let resource_count = usize::from(u16_at(&mut at)?);
        let mut nodes = Vec::with_capacity(node_count);
        for _ in 0..node_count {
            let id = SceneNodeId(u32_at(&mut at)?);
            let mut key_bytes = [0u8; 8];
            key_bytes.copy_from_slice(take(&mut at, 8)?);
            let key = SceneKey(u64::from_le_bytes(key_bytes));
            let rect = rect_at(&mut at)?;
            let kind = match u8_at(&mut at)? {
                0 => {
                    let count = usize::from(u16_at(&mut at)?);
                    let mut children = Vec::with_capacity(count);
                    for _ in 0..count {
                        children.push(SceneNodeId(u32_at(&mut at)?));
                    }
                    SceneNodeKind::Group { children }
                }
                1 => {
                    let count = usize::from(u16_at(&mut at)?);
                    let mut ops = Vec::with_capacity(count);
                    for _ in 0..count {
                        ops.push(match u8_at(&mut at)? {
                            0 => DrawOp::FillRect {
                                rect: rect_at(&mut at)?,
                                color: u32_at(&mut at)?,
                            },
                            1 => DrawOp::StrokeRect {
                                rect: rect_at(&mut at)?,
                                color: u32_at(&mut at)?,
                                width: u8_at(&mut at)?,
                            },
                            2 => DrawOp::Clip {
                                rect: rect_at(&mut at)?,
                            },
                            3 => DrawOp::ResetClip,
                            4 => DrawOp::Image {
                                rect: rect_at(&mut at)?,
                                resource: ResourceHash(u32_at(&mut at)?),
                            },
                            5 => {
                                let rect = rect_at(&mut at)?;
                                let run = run_at(&mut at)?;
                                DrawOp::Text { rect, run }
                            }
                            _ => return None,
                        });
                    }
                    SceneNodeKind::DisplayList { ops }
                }
                2 => SceneNodeKind::Text {
                    run: run_at(&mut at)?,
                },
                3 => SceneNodeKind::Image {
                    resource: ResourceHash(u32_at(&mut at)?),
                },
                4 => SceneNodeKind::Bitmap(BitmapFallback {
                    resource: ResourceHash(u32_at(&mut at)?),
                    width: u16_at(&mut at)?,
                    height: u16_at(&mut at)?,
                }),
                _ => return None,
            };
            nodes.push(SceneNode {
                id,
                key,
                rect,
                kind,
            });
        }
        let mut removed = Vec::with_capacity(removed_count);
        for _ in 0..removed_count {
            removed.push(SceneNodeId(u32_at(&mut at)?));
        }
        let mut resources = Vec::with_capacity(resource_count);
        for _ in 0..resource_count {
            let hash = ResourceHash(u32_at(&mut at)?);
            let kind = match u8_at(&mut at)? {
                0 => ResourceKind::Font,
                1 => ResourceKind::GlyphAtlas,
                2 => ResourceKind::Image,
                3 => ResourceKind::Bitmap,
                _ => return None,
            };
            resources.push(Resource {
                hash,
                kind,
                len: u32_at(&mut at)?,
                width: u16_at(&mut at)?,
                height: u16_at(&mut at)?,
            });
        }
        (at == bytes.len()).then_some(Self {
            full,
            nodes,
            removed,
            resources,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash_of(text: &[u8]) -> ResourceHash {
        ResourceHash::of(text)
    }

    #[test]
    fn rebuild_reuses_stable_ids_and_diff_contains_only_changes() {
        let font = hash_of(b"font");
        let text_run = |text: &[u8]| TextRun {
            bytes: text.to_vec(),
            font,
            color: 0xffff_ffff,
            size_px: 12,
            glyphs: alloc::vec![GlyphRef {
                atlas: font,
                glyph: 1,
                x: 0,
                y: 0,
                advance: 6,
            }],
        };
        let mut first = SceneBuilder::new(None);
        let root = first.open(SceneKey::of(1, 0), Rect::new(0, 0, 320, 228));
        let a = first.node(
            SceneKey::of(2, 0),
            Rect::new(4, 4, 50, 12),
            SceneNodeKind::Text {
                run: text_run(b"one"),
            },
        );
        let b = first.node(
            SceneKey::of(2, 1),
            Rect::new(4, 20, 50, 12),
            SceneNodeKind::Bitmap(BitmapFallback {
                resource: hash_of(b"bitmap"),
                width: 50,
                height: 12,
            }),
        );
        first.close();
        let scene = first.finish();
        assert_eq!(scene.roots(), &[root]);
        assert_eq!(scene.node(a).unwrap().id, a);
        assert_eq!(scene.node(b).unwrap().id, b);

        let mut second = SceneBuilder::new(Some(&scene));
        let _root = second.open(SceneKey::of(1, 0), Rect::new(0, 0, 320, 228));
        let a2 = second.node(
            SceneKey::of(2, 0),
            Rect::new(4, 4, 50, 12),
            SceneNodeKind::Text {
                run: text_run(b"two"),
            },
        );
        let b2 = second.node(
            SceneKey::of(2, 1),
            Rect::new(4, 20, 50, 12),
            SceneNodeKind::Bitmap(BitmapFallback {
                resource: hash_of(b"bitmap"),
                width: 50,
                height: 12,
            }),
        );
        second.close();
        let next = second.finish();
        assert_eq!(a2, a);
        assert_eq!(b2, b);
        let patch = next.diff(&scene);
        assert!(!patch.full);
        assert_eq!(patch.nodes.len(), 1);
        assert_eq!(patch.nodes[0].id, a);
        assert!(patch.removed.is_empty());

        let chunks = ScenePatch {
            full: false,
            nodes: alloc::vec![patch.nodes[0].clone(); 5],
            removed: Vec::new(),
            resources: Vec::new(),
        }
        .chunks(2);
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| chunk.nodes.len())
                .collect::<Vec<_>>(),
            alloc::vec![2, 2, 1]
        );
    }

    #[test]
    fn resources_are_hash_addressed_and_deduplicated() {
        let mut scene = Scene::new();
        let resource = Resource {
            hash: ResourceHash::of(b"image"),
            kind: ResourceKind::Image,
            len: 1024,
            width: 32,
            height: 16,
        };
        assert!(scene.intern_resource(resource));
        assert!(!scene.intern_resource(resource));
        assert!(scene.has_resource(resource.hash));
    }

    #[test]
    fn a_changed_version_or_roots_requests_a_full_baseline() {
        let mut first = SceneBuilder::new(None);
        first.open(SceneKey::of(1, 0), Rect::new(0, 0, 10, 10));
        first.close();
        let before = first.finish();
        let mut second = SceneBuilder::new(Some(&before));
        second.open(SceneKey::of(1, 1), Rect::new(0, 0, 10, 10));
        second.close();
        let after = second.finish();
        assert!(after.diff(&before).full);
    }

    #[test]
    fn a_patch_round_trips_through_the_wire_codec() {
        let patch = ScenePatch {
            full: true,
            nodes: alloc::vec![
                SceneNode {
                    id: SceneNodeId(4),
                    key: SceneKey::of(2, 9),
                    rect: Rect::new(1, 2, 30, 40),
                    kind: SceneNodeKind::DisplayList {
                        ops: alloc::vec![
                            DrawOp::FillRect {
                                rect: Rect::new(1, 2, 30, 40),
                                color: 0xff00_00ff
                            },
                            DrawOp::StrokeRect {
                                rect: Rect::new(2, 3, 20, 10),
                                color: 0x1122_3344,
                                width: 2
                            },
                            DrawOp::Clip {
                                rect: Rect::new(1, 2, 30, 40)
                            },
                            DrawOp::ResetClip,
                            DrawOp::Image {
                                rect: Rect::new(1, 2, 30, 40),
                                resource: ResourceHash(7)
                            },
                        ],
                    },
                },
                SceneNode {
                    id: SceneNodeId(5),
                    key: SceneKey::of(3, 1),
                    rect: Rect::new(4, 5, 60, 12),
                    kind: SceneNodeKind::Text {
                        run: TextRun {
                            bytes: b"hi".to_vec(),
                            font: ResourceHash(3),
                            color: 0xffff_ffff,
                            size_px: 12,
                            glyphs: alloc::vec![GlyphRef {
                                atlas: ResourceHash(4),
                                glyph: 7,
                                x: 0,
                                y: 0,
                                advance: 6
                            }],
                        },
                    },
                },
                SceneNode {
                    id: SceneNodeId(6),
                    key: SceneKey::of(4, 0),
                    rect: Rect::new(0, 0, 10, 10),
                    kind: SceneNodeKind::Bitmap(BitmapFallback {
                        resource: ResourceHash(9),
                        width: 10,
                        height: 10
                    }),
                },
            ],
            removed: alloc::vec![SceneNodeId(1)],
            resources: alloc::vec![Resource {
                hash: ResourceHash(3),
                kind: ResourceKind::Font,
                len: 120,
                width: 0,
                height: 0
            }],
        };
        let bytes = patch.encode();
        assert_eq!(&bytes[..4], b"VSC1");
        assert_eq!(ScenePatch::decode(&bytes), Some(patch));
        assert_eq!(ScenePatch::decode(&bytes[..bytes.len() - 1]), None);
        assert_eq!(ScenePatch::decode(b"bad"), None);
    }
}
