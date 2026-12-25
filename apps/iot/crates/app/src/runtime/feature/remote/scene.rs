//! Shape 4 (`remote-scene`, `/ws/scene`): stable scene ids, incremental patches, chunked
//! transport, hash-addressed resources, capability negotiation and hybrid bitmap fallback.
//!
//! One device-side scene is projected per update. Views negotiate capabilities; incompatible
//! views receive a device-bitmap fallback variant encoded once for that class. Each view has
//! its own bounded single-in-flight chunk stream and ACK window.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;

use iot_core::remote::{FrameKind, Generations};
use iot_core::ui::Rect;
use iot_core::ui::scene::{
    BitmapFallback, Resource, ResourceHash, ResourceKind, Scene, SceneNode, SceneNodeKind,
    ScenePatch,
};

use super::ScenePixels;

use super::wire::{CAP_BITMAP_FALLBACK, CAP_GLYPH_REF, CAP_SCENE, negotiate};

/// Nodes per encoded scene chunk.
pub const SCENE_CHUNK_NODES: usize = 16;
/// Scene size above which capable views may use the bitmap fallback class.
pub const SCENE_HEAVY_NODES: usize = 96;
/// Consecutive frames needing fallback before a capable view switches (avoids frame flapping).
pub const FALLBACK_HYSTERESIS: u8 = 2;
/// Consecutive frames a restored view must sustain before returning to full vector rendering.
pub const RECOVER_HYSTERESIS: u8 = 4;
/// Upper bound on cached device-pre-rasterised bitmap bytes per screen.
pub const MAX_SCENE_RESOURCE_BYTES: usize = 512 * 1024;

/// What the device advertises for `/ws/scene`.
pub const DEVICE_CAPS: u32 = CAP_SCENE | CAP_GLYPH_REF | CAP_BITMAP_FALLBACK;

/// One encoded chunk waiting for its view-specific sequence number and header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneChunk {
    pub kind: FrameKind,
    pub payload: Arc<Vec<u8>>,
}

type Update = Arc<Vec<Arc<SceneChunk>>>;
pub type SceneSend = (u32, u16, Arc<SceneChunk>);

#[derive(Default)]
struct ResourceCache {
    seen: BTreeSet<ResourceHash>,
    bytes: BTreeMap<ResourceHash, (Arc<Vec<u8>>, u64)>,
    total: usize,
    clock: u64,
}

impl ResourceCache {
    fn contains(&self, hash: ResourceHash) -> bool {
        self.seen.contains(&hash)
    }

    fn insert_seen(&mut self, hash: ResourceHash) {
        self.seen.insert(hash);
    }

    fn bytes(&self, hash: ResourceHash) -> Option<Arc<Vec<u8>>> {
        self.bytes.get(&hash).map(|(bytes, _)| Arc::clone(bytes))
    }

    /// Stores pixel bytes for a bitmap resource, evicting oldest entries above the budget.
    fn store_bytes(&mut self, hash: ResourceHash, bytes: Vec<u8>) {
        if self.bytes.contains_key(&hash) {
            return;
        }
        let len = bytes.len();
        self.clock = self.clock.wrapping_add(1);
        self.bytes.insert(hash, (Arc::new(bytes), self.clock));
        self.total = self.total.saturating_add(len);
        while self.total > MAX_SCENE_RESOURCE_BYTES && self.bytes.len() > 1 {
            let Some(oldest) = self
                .bytes
                .iter()
                .min_by_key(|(_, (_, age))| *age)
                .map(|(hash, _)| *hash)
            else {
                break;
            };
            if let Some((bytes, _)) = self.bytes.remove(&oldest) {
                self.total = self.total.saturating_sub(bytes.len());
            }
        }
    }

    fn ensure_bitmap(
        &mut self,
        hash: ResourceHash,
        rect: Rect,
        width: u16,
        height: u16,
        pixels: Option<ScenePixels<'_>>,
    ) {
        if self.bytes.contains_key(&hash) {
            return;
        }
        let Some(pixels) = pixels else {
            return;
        };
        let Some(bytes) = crop_bitmap(&pixels, rect, width, height) else {
            return;
        };
        self.store_bytes(hash, bytes);
    }
}

fn crop_bitmap(source: &ScenePixels<'_>, rect: Rect, width: u16, height: u16) -> Option<Vec<u8>> {
    let w = usize::from(width);
    let h = usize::from(height);
    let stride = source.width.checked_mul(2)?;
    if source.width == 0
        || source.height == 0
        || source.pixels.len() < stride.checked_mul(source.height)?
    {
        return None;
    }
    let mut out = alloc::vec![0u8; w.checked_mul(h)?.checked_mul(2)?];
    let left = i64::from(rect.x).max(0);
    let top = i64::from(rect.y).max(0);
    let right = (i64::from(rect.x) + i64::from(rect.w)).min(source.width as i64);
    let bottom = (i64::from(rect.y) + i64::from(rect.h)).min(source.height as i64);
    if right <= left || bottom <= top {
        return Some(out);
    }
    let dst_col = usize::try_from(left - i64::from(rect.x)).ok()?;
    let dst_row_start = usize::try_from(top - i64::from(rect.y)).ok()?;
    let cols = usize::try_from(right - left)
        .ok()?
        .min(w.saturating_sub(dst_col));
    let rows = usize::try_from(bottom - top)
        .ok()?
        .min(h.saturating_sub(dst_row_start));
    if cols == 0 || rows == 0 {
        return Some(out);
    }
    let copy_bytes = cols * 2;
    let src_x = usize::try_from(left).ok()? * 2;
    let dst_x = dst_col * 2;
    let out_stride = w * 2;
    for row in 0..rows {
        let sy = usize::try_from(top).ok()? + row;
        let src = sy.checked_mul(stride)?.checked_add(src_x)?;
        let dst = (dst_row_start + row)
            .checked_mul(out_stride)?
            .checked_add(dst_x)?;
        out.get_mut(dst..dst + copy_bytes)?
            .copy_from_slice(source.pixels.get(src..src + copy_bytes)?);
    }
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Full,
    Fallback,
}

struct SceneView {
    id: u32,
    caps: u32,
    class: Class,
    pending_class: Option<Class>,
    streak: u8,
    need_baseline: bool,
    active: Option<Update>,
    chunk: usize,
    inflight: Option<u16>,
    pending: Option<Update>,
    next_seq: u16,
    acked: u32,
    superseded: u32,
    timed_out: u32,
    chunks_sent: u32,
    delivered_resources: BTreeSet<ResourceHash>,
}

impl SceneView {
    fn new(id: u32, caps: u32) -> Self {
        let class = if supports_full(caps) {
            Class::Full
        } else {
            Class::Fallback
        };
        Self {
            id,
            caps,
            class,
            pending_class: None,
            streak: 0,
            need_baseline: true,
            active: None,
            chunk: 0,
            inflight: None,
            pending: None,
            next_seq: 1,
            acked: 0,
            superseded: 0,
            timed_out: 0,
            chunks_sent: 0,
            delivered_resources: BTreeSet::new(),
        }
    }

    fn next_seq(&mut self) -> u16 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        seq
    }

    fn reset_stream(&mut self) {
        self.active = None;
        self.chunk = 0;
        self.inflight = None;
        self.pending = None;
    }

    fn queue_update(&mut self, update: Update, out: &mut Vec<SceneSend>) {
        if self.inflight.is_some() {
            if self.pending.replace(update).is_some() {
                self.superseded += 1;
            }
            return;
        }
        if self.active.is_some() {
            if self.pending.replace(update).is_some() {
                self.superseded += 1;
            }
            return;
        }
        self.active = Some(update);
        self.chunk = 0;
        self.send_current_chunk(out);
    }

    fn send_current_chunk(&mut self, out: &mut Vec<SceneSend>) {
        if self.inflight.is_some() {
            return;
        }
        let chunk = self
            .active
            .as_ref()
            .and_then(|active| active.get(self.chunk))
            .cloned();
        let Some(chunk) = chunk else {
            self.active = None;
            self.chunk = 0;
            if let Some(pending) = self.pending.take() {
                self.active = Some(pending);
                self.chunk = 0;
                self.send_current_chunk(out);
            }
            return;
        };
        let seq = self.next_seq();
        self.inflight = Some(seq);
        self.chunks_sent += 1;
        if chunk.kind == FrameKind::Resource
            && let Some(prefix) = chunk.payload.get(..4)
        {
            self.delivered_resources
                .insert(ResourceHash(u32::from_le_bytes([
                    prefix[0], prefix[1], prefix[2], prefix[3],
                ])));
        }
        out.push((self.id, seq, chunk));
    }

    fn ack(&mut self, seq: u16, out: &mut Vec<SceneSend>) -> bool {
        if self.inflight != Some(seq) {
            return false;
        }
        self.inflight = None;
        self.acked += 1;
        self.chunk += 1;
        let finished = self
            .active
            .as_ref()
            .is_some_and(|active| self.chunk >= active.len());
        if finished {
            self.active = None;
            self.chunk = 0;
            if let Some(pending) = self.pending.take() {
                self.active = Some(pending);
                self.chunk = 0;
            }
        }
        self.send_current_chunk(out);
        true
    }

    fn timeout(&mut self, seq: u16, out: &mut Vec<SceneSend>) -> bool {
        if self.inflight != Some(seq) {
            return false;
        }
        self.inflight = None;
        self.timed_out += 1;
        // Retransmit the same chunk under a fresh sequence; the peer never ACKed the old one.
        self.send_current_chunk(out);
        true
    }
}

fn supports_full(caps: u32) -> bool {
    caps & CAP_SCENE != 0 && caps & CAP_GLYPH_REF != 0
}

fn full_patch(scene: &Scene) -> ScenePatch {
    ScenePatch {
        full: true,
        nodes: scene.nodes().cloned().collect(),
        removed: Vec::new(),
        resources: scene.resources().to_vec(),
    }
}

fn fallback_patch(
    patch: &ScenePatch,
    pixels: Option<ScenePixels<'_>>,
    cache: &mut ResourceCache,
) -> ScenePatch {
    let mut out = ScenePatch {
        full: patch.full,
        nodes: Vec::with_capacity(patch.nodes.len()),
        removed: patch.removed.clone(),
        resources: Vec::new(),
    };
    for node in &patch.nodes {
        let kind = match &node.kind {
            SceneNodeKind::Group { children } => SceneNodeKind::Group {
                children: children.clone(),
            },
            SceneNodeKind::Bitmap(bitmap) => SceneNodeKind::Bitmap(*bitmap),
            SceneNodeKind::Image { resource } => SceneNodeKind::Image {
                resource: *resource,
            },
            SceneNodeKind::Text { run } => {
                let mut seed = alloc::vec::Vec::with_capacity(run.bytes.len() + 40);
                seed.extend_from_slice(b"bitmap-text:");
                seed.extend_from_slice(&node.key.0.to_le_bytes());
                seed.extend_from_slice(&run.font.0.to_le_bytes());
                seed.extend_from_slice(&run.color.to_le_bytes());
                seed.extend_from_slice(&run.bytes);
                append_rect(&mut seed, node.rect);
                bitmap_fallback(
                    &mut out.resources,
                    ResourceHash::of(&seed),
                    node,
                    pixels,
                    cache,
                )
            }
            SceneNodeKind::DisplayList { ops } => {
                let mut seed = alloc::vec::Vec::with_capacity(48 + ops.len() * 8);
                seed.extend_from_slice(b"bitmap-dlist:");
                seed.extend_from_slice(&node.key.0.to_le_bytes());
                append_rect(&mut seed, node.rect);
                seed.extend_from_slice(&(ops.len() as u32).to_le_bytes());
                for op in ops {
                    match op {
                        iot_core::ui::scene::DrawOp::FillRect { rect, color } => {
                            append_rect(&mut seed, *rect);
                            seed.extend_from_slice(&color.to_le_bytes());
                        }
                        iot_core::ui::scene::DrawOp::StrokeRect { rect, color, width } => {
                            append_rect(&mut seed, *rect);
                            seed.extend_from_slice(&color.to_le_bytes());
                            seed.push(*width);
                        }
                        iot_core::ui::scene::DrawOp::Clip { rect } => {
                            append_rect(&mut seed, *rect);
                        }
                        iot_core::ui::scene::DrawOp::ResetClip => {}
                        iot_core::ui::scene::DrawOp::Image { rect, resource } => {
                            append_rect(&mut seed, *rect);
                            seed.extend_from_slice(&resource.0.to_le_bytes());
                        }
                        iot_core::ui::scene::DrawOp::Text { rect, run } => {
                            append_rect(&mut seed, *rect);
                            seed.extend_from_slice(&run.font.0.to_le_bytes());
                            seed.extend_from_slice(&run.color.to_le_bytes());
                            seed.extend_from_slice(&run.bytes);
                        }
                    }
                }
                bitmap_fallback(
                    &mut out.resources,
                    ResourceHash::of(&seed),
                    node,
                    pixels,
                    cache,
                )
            }
        };
        out.nodes.push(SceneNode {
            id: node.id,
            key: node.key,
            rect: node.rect,
            kind,
        });
    }
    for resource in &patch.resources {
        if matches!(resource.kind, ResourceKind::Bitmap | ResourceKind::Image)
            && !out.resources.iter().any(|kept| kept.hash == resource.hash)
        {
            out.resources.push(*resource);
        }
    }
    out
}

fn append_rect(seed: &mut Vec<u8>, rect: Rect) {
    for value in [rect.x, rect.y, rect.w, rect.h] {
        seed.extend_from_slice(&value.to_le_bytes());
    }
}

fn bitmap_fallback(
    resources: &mut Vec<Resource>,
    hash: ResourceHash,
    node: &SceneNode,
    pixels: Option<ScenePixels<'_>>,
    cache: &mut ResourceCache,
) -> SceneNodeKind {
    let width = node.rect.w.max(1).min(i32::from(u16::MAX)) as u16;
    let height = node.rect.h.max(1).min(i32::from(u16::MAX)) as u16;
    if !resources.iter().any(|resource| resource.hash == hash) {
        resources.push(Resource {
            hash,
            kind: ResourceKind::Bitmap,
            len: u32::from(width) * u32::from(height) * 2,
            width,
            height,
        });
    }
    cache.ensure_bitmap(hash, node.rect, width, height, pixels);
    SceneNodeKind::Bitmap(BitmapFallback {
        resource: hash,
        width,
        height,
    })
}

fn encode_update(patch: &ScenePatch) -> Update {
    let chunks = patch
        .chunks(SCENE_CHUNK_NODES)
        .into_iter()
        .map(|chunk| {
            Arc::new(SceneChunk {
                kind: if chunk.full {
                    FrameKind::Baseline
                } else {
                    FrameKind::Patch
                },
                payload: Arc::new(chunk.encode()),
            })
        })
        .collect();
    Arc::new(chunks)
}

struct Prepared {
    base: Update,
    resources: Vec<Resource>,
    chunks: BTreeMap<ResourceHash, Arc<SceneChunk>>,
}

impl Prepared {
    fn new(patch: &ScenePatch, cache: &ResourceCache) -> Self {
        let base = encode_update(patch);
        let mut resources = Vec::new();
        let mut chunks = BTreeMap::new();
        for resource in &patch.resources {
            let Some(bytes) = cache.bytes(resource.hash) else {
                continue;
            };
            if chunks.contains_key(&resource.hash) {
                continue;
            }
            let mut payload = Vec::with_capacity(4 + bytes.len());
            payload.extend_from_slice(&resource.hash.0.to_le_bytes());
            payload.extend_from_slice(&bytes);
            chunks.insert(
                resource.hash,
                Arc::new(SceneChunk {
                    kind: FrameKind::Resource,
                    payload: Arc::new(payload),
                }),
            );
            resources.push(*resource);
        }
        Self {
            base,
            resources,
            chunks,
        }
    }

    fn update_for(&self, view: &SceneView) -> Update {
        let mut items: Vec<Arc<SceneChunk>> = Vec::new();
        let mut added = false;
        for resource in &self.resources {
            if view.delivered_resources.contains(&resource.hash) {
                continue;
            }
            let Some(chunk) = self.chunks.get(&resource.hash) else {
                continue;
            };
            if !added {
                items.extend(self.base.iter().cloned());
                added = true;
            }
            items.push(Arc::clone(chunk));
        }
        if added {
            Arc::new(items)
        } else {
            Arc::clone(&self.base)
        }
    }
}

/// One screen's scene channel: shared patch/resource encoding and per-view chunk streams.
pub struct SceneScreen {
    screen_id: u8,
    generations: Generations,
    views: Vec<SceneView>,
    last: Option<Scene>,
    cache: ResourceCache,
    cache_hits: u32,
    encoded: u32,
}

impl SceneScreen {
    pub fn new(screen_id: u8) -> Self {
        Self {
            screen_id,
            generations: Generations::new(screen_id, 1, 1, 1, 1),
            views: Vec::new(),
            last: None,
            cache: ResourceCache::default(),
            cache_hits: 0,
            encoded: 0,
        }
    }

    pub const fn screen_id(&self) -> u8 {
        self.screen_id
    }

    pub const fn generations(&self) -> Generations {
        self.generations
    }

    pub const fn cache_hits(&self) -> u32 {
        self.cache_hits
    }

    pub const fn encoded(&self) -> u32 {
        self.encoded
    }

    pub const fn cached_bytes(&self) -> usize {
        self.cache.total
    }

    pub fn views(&self) -> usize {
        self.views.len()
    }

    pub fn has_demand(&self) -> bool {
        !self.views.is_empty()
    }

    pub fn last(&self) -> Option<&Scene> {
        self.last.as_ref()
    }

    pub fn accepting_ack(&self, view: u32, seq: u16) -> bool {
        self.views
            .iter()
            .any(|candidate| candidate.id == view && candidate.inflight == Some(seq))
    }

    pub fn view_inflight(&self, view: u32) -> Option<u16> {
        self.views
            .iter()
            .find(|candidate| candidate.id == view)
            .and_then(|candidate| candidate.inflight)
    }

    /// Negotiates the intersection of device and client capabilities.
    pub fn add_view(&mut self, id: u32, client_caps: u32) -> bool {
        if self.views.iter().any(|view| view.id == id) {
            return false;
        }
        let caps = negotiate(DEVICE_CAPS, client_caps);
        self.views.push(SceneView::new(id, caps));
        true
    }

    pub fn remove_view(&mut self, id: u32) -> bool {
        let before = self.views.len();
        self.views.retain(|view| view.id != id);
        self.views.len() != before
    }

    /// Updates a view's accepted capabilities; class switching follows the hysteresis below.
    pub fn renegotiate(&mut self, view: u32, client_caps: u32) -> bool {
        let Some(view) = self.views.iter_mut().find(|candidate| candidate.id == view) else {
            return false;
        };
        view.caps = negotiate(DEVICE_CAPS, client_caps);
        view.streak = 0;
        true
    }

    pub fn view_acked(&self, view: u32) -> Option<u32> {
        self.views
            .iter()
            .find(|candidate| candidate.id == view)
            .map(|candidate| candidate.acked)
    }

    pub fn view_timed_out(&self, view: u32) -> Option<u32> {
        self.views
            .iter()
            .find(|candidate| candidate.id == view)
            .map(|candidate| candidate.timed_out)
    }

    pub fn view_superseded(&self, view: u32) -> Option<u32> {
        self.views
            .iter()
            .find(|candidate| candidate.id == view)
            .map(|candidate| candidate.superseded)
    }

    pub fn cached_resources(&self) -> usize {
        self.cache.seen.len()
    }

    /// Updates from one projected scene without pixel bytes (metadata-only callers/tests).
    pub fn update(&mut self, scene: &Scene, generations: Generations) -> Vec<SceneSend> {
        self.update_with_frame(scene, generations, None)
    }

    /// Computes one incremental update (shared across views), queues full baselines for new or
    /// resized views, and advances each view's chunk stream. Generation changes invalidate all
    /// incremental state so affected screens start from a complete baseline.
    pub fn update_with_frame(
        &mut self,
        scene: &Scene,
        generations: Generations,
        pixels: Option<ScenePixels<'_>>,
    ) -> Vec<SceneSend> {
        let viewport_changed = generations.screen_id != self.screen_id
            || generations.topology_gen != self.generations.topology_gen
            || generations.viewport_gen != self.generations.viewport_gen
            || generations.layout_gen != self.generations.layout_gen;
        let epoch_changed = generations.state_epoch != self.generations.state_epoch;
        self.generations = generations;
        if viewport_changed {
            for view in &mut self.views {
                view.reset_stream();
                view.need_baseline = true;
            }
        }
        let heavy = scene.nodes().count() > SCENE_HEAVY_NODES;
        for view in &mut self.views {
            let desired = if supports_full(view.caps) && !heavy {
                Class::Full
            } else {
                Class::Fallback
            };
            if desired == view.class {
                view.pending_class = None;
                view.streak = 0;
                continue;
            }
            if view.pending_class == Some(desired) {
                view.streak = view.streak.saturating_add(1);
            } else {
                view.pending_class = Some(desired);
                view.streak = 1;
            }
            let threshold = if view.class == Class::Full {
                FALLBACK_HYSTERESIS
            } else {
                RECOVER_HYSTERESIS
            };
            if view.streak >= threshold {
                view.class = desired;
                view.pending_class = None;
                view.streak = 0;
                view.reset_stream();
                view.need_baseline = true;
            }
        }
        for node in scene.nodes() {
            if let SceneNodeKind::Bitmap(bitmap) = &node.kind {
                self.cache.ensure_bitmap(
                    bitmap.resource,
                    node.rect,
                    bitmap.width,
                    bitmap.height,
                    pixels,
                );
            }
        }
        let prev = if viewport_changed {
            None
        } else {
            self.last.as_ref()
        };
        let mut patch = match prev {
            Some(prev) => scene.diff(prev),
            None => full_patch(scene),
        };
        if epoch_changed && patch.is_empty() {
            // An action can move the projection epoch without changing the scene; resync so
            // clients stop presenting the stale header on their next pointer.
            for view in &mut self.views {
                view.need_baseline = true;
            }
        }
        if !patch.full {
            let mut kept = Vec::with_capacity(patch.resources.len());
            for resource in patch.resources.drain(..) {
                if self.cache.contains(resource.hash) {
                    self.cache_hits += 1;
                } else {
                    kept.push(resource);
                }
            }
            patch.resources = kept;
        }
        for resource in scene.resources() {
            self.cache.insert_seen(resource.hash);
        }
        let mut any_incremental_full = false;
        let mut any_incremental_fallback = false;
        let mut any_baseline_full = false;
        let mut any_baseline_fallback = false;
        for view in &self.views {
            match (view.need_baseline, view.class) {
                (true, Class::Full) => any_baseline_full = true,
                (true, Class::Fallback) => any_baseline_fallback = true,
                (false, Class::Full) => any_incremental_full = true,
                (false, Class::Fallback) => any_incremental_fallback = true,
            }
        }
        let incremental_full = (!patch.is_empty() && any_incremental_full).then(|| {
            self.encoded += 1;
            Prepared::new(&patch, &self.cache)
        });
        let incremental_fallback = (!patch.is_empty() && any_incremental_fallback).then(|| {
            let fallback = fallback_patch(&patch, pixels, &mut self.cache);
            self.encoded += 1;
            Prepared::new(&fallback, &self.cache)
        });
        let baseline_full = any_baseline_full.then(|| {
            self.encoded += 1;
            Prepared::new(&full_patch(scene), &self.cache)
        });
        let baseline_fallback = any_baseline_fallback.then(|| {
            let fallback = fallback_patch(&full_patch(scene), pixels, &mut self.cache);
            self.encoded += 1;
            Prepared::new(&fallback, &self.cache)
        });
        let mut out = Vec::new();
        for view in &mut self.views {
            let prepared = if view.need_baseline {
                view.need_baseline = false;
                view.reset_stream();
                match view.class {
                    Class::Full => baseline_full.as_ref(),
                    Class::Fallback => baseline_fallback.as_ref(),
                }
            } else {
                match view.class {
                    Class::Full => incremental_full.as_ref(),
                    Class::Fallback => incremental_fallback.as_ref(),
                }
            };
            if let Some(prepared) = prepared {
                let update = prepared.update_for(view);
                view.queue_update(update, &mut out);
            }
        }
        self.last = Some(scene.clone());
        out
    }

    /// Accepts the ACK for `seq` on one view and emits the next chunk if one is ready.
    pub fn ack(&mut self, view: u32, seq: u16) -> Vec<SceneSend> {
        let mut out = Vec::new();
        if let Some(view) = self.views.iter_mut().find(|candidate| candidate.id == view) {
            view.ack(seq, &mut out);
        }
        out
    }

    /// Retransmits the timed-out chunk under a fresh sequence for that view only.
    pub fn timeout(&mut self, view: u32, seq: u16) -> Vec<SceneSend> {
        let mut out = Vec::new();
        if let Some(view) = self.views.iter_mut().find(|candidate| candidate.id == view) {
            view.timeout(seq, &mut out);
        }
        out
    }

    pub fn detach(&mut self, view: u32) -> bool {
        self.remove_view(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::ui::{BoxConstraints, PaintScreen, Style, Ui};

    fn scene(label: &[u8]) -> Scene {
        scene_with(label, 20)
    }

    fn scene_with(label: &[u8], custom_width: i16) -> Scene {
        let mut ui = Ui::headless(100, 40, PaintScreen::default());
        ui.column(Style::new().width(100).height(40), |ui| {
            ui.text(label, Style::new().width(80).height(12).nowrap());
            ui.custom(Style::new().width(custom_width).height(10), |_, _, _| {});
        });
        ui.layout(BoxConstraints::tight(
            100 * iot_core::ui::PX,
            40 * iot_core::ui::PX,
        ));
        ui.project_scene(None)
    }

    fn gens(epoch: u32) -> Generations {
        Generations::new(0, 1, 1, 1, epoch)
    }

    fn payload(send: &SceneSend) -> ScenePatch {
        ScenePatch::decode(&send.2.payload).expect("decodable chunk")
    }

    #[test]
    fn a_new_view_receives_a_full_baseline_and_increments_only_then() {
        let first = scene(b"one");
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, DEVICE_CAPS));
        let sent = screen.update(&first, gens(1));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, 1);
        assert_eq!(sent[0].1, 1);
        assert_eq!(sent[0].2.kind, FrameKind::Baseline);
        let patch = payload(&sent[0]);
        assert!(patch.full);
        assert_eq!(patch.nodes.len(), first.nodes().count());
        assert_eq!(screen.ack(1, 1), Vec::new());
        assert_eq!(screen.view_acked(1), Some(1));
        let second = scene(b"two");
        let sent = screen.update(&second, gens(2));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].2.kind, FrameKind::Patch);
        let patch = payload(&sent[0]);
        assert!(!patch.full);
        assert_eq!(patch.nodes.len(), 1, "only the changed text node travels");
        assert_eq!(screen.ack(1, 999), Vec::new());
    }

    #[test]
    fn a_large_scene_is_chunked_and_chunks_wait_for_each_ack() {
        let mut builder = iot_core::ui::SceneBuilder::new(None);
        for index in 0..40u16 {
            builder.node(
                iot_core::ui::SceneKey::of(1, index),
                iot_core::ui::Rect::new(0, i32::from(index), 10, 10),
                SceneNodeKind::Text {
                    run: iot_core::ui::TextRun {
                        bytes: b"x".to_vec(),
                        font: ResourceHash(1),
                        color: 0,
                        size_px: 12,
                        glyphs: Vec::new(),
                    },
                },
            );
        }
        let mut scene = builder.finish();
        scene.intern_resource(Resource {
            hash: ResourceHash(1),
            kind: ResourceKind::Font,
            len: 10,
            width: 1,
            height: 1,
        });
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(7, DEVICE_CAPS));
        let sent = screen.update(&scene, gens(1));
        assert_eq!(sent.len(), 1, "one in-flight chunk at a time");
        let first_patch = payload(&sent[0]);
        assert_eq!(first_patch.nodes.len(), SCENE_CHUNK_NODES);
        assert!(first_patch.full);
        let next = screen.ack(7, sent[0].1);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].1, 2);
        assert_eq!(payload(&next[0]).nodes.len(), SCENE_CHUNK_NODES);
        assert!(!payload(&next[0]).full);
        let mut last = next;
        let mut chunks = 1;
        while last[0].2.kind == FrameKind::Patch && chunks < 10 {
            let next = screen.ack(7, last[0].1);
            chunks += 1;
            if next.is_empty() {
                break;
            }
            last = next;
        }
        assert_eq!(chunks, 3, "40 nodes split into 16 + 16 + 8");
        assert!(screen.ack(7, last[0].1).is_empty(), "stream drained");
    }

    #[test]
    fn latest_wins_while_a_chunk_is_in_flight_and_timeout_resends_it() {
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, DEVICE_CAPS));
        let first = screen.update(&scene(b"a"), gens(1));
        assert_eq!(first.len(), 1);
        let second = screen.update(&scene(b"b"), gens(2));
        assert!(
            second.is_empty(),
            "view 1 is still waiting on its first ACK"
        );
        let third = screen.update(&scene(b"c"), gens(3));
        assert!(third.is_empty());
        assert_eq!(screen.view_superseded(1), Some(1), "b replaced by c");
        let resent = screen.timeout(1, first[0].1);
        assert_eq!(resent.len(), 1);
        assert_eq!(resent[0].1, 2, "fresh sequence for retransmission");
        assert!(
            screen.timeout(1, first[0].1).is_empty(),
            "stale timeout ignored"
        );
        assert_eq!(screen.view_timed_out(1), Some(1));
        let drained = screen.ack(1, resent[0].1);
        assert_eq!(drained.len(), 1, "pending update starts after ack");
        let patch = payload(&drained[0]);
        let text = patch
            .nodes
            .iter()
            .find_map(|node| match &node.kind {
                SceneNodeKind::Text { run } => Some(run.bytes.clone()),
                _ => None,
            })
            .expect("text");
        assert_eq!(text, b"c", "latest frame survived");
    }

    #[test]
    fn a_resize_generation_forces_a_full_baseline_for_affected_views() {
        let first = scene(b"a");
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, DEVICE_CAPS));
        let sent = screen.update(&first, gens(1));
        let _ = screen.ack(1, sent[0].1);
        let resized = Generations::new(0, 1, 2, 2, 1);
        let sent = screen.update(&first, resized);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].2.kind, FrameKind::Baseline);
        assert!(payload(&sent[0]).full);
        assert_eq!(screen.generations(), resized);
    }

    #[test]
    fn an_epoch_change_without_a_scene_delta_resends_a_baseline() {
        let first = scene(b"a");
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, DEVICE_CAPS));
        let sent = screen.update(&first, gens(1));
        let _ = screen.ack(1, sent[0].1);
        assert!(screen.update(&first, gens(1)).is_empty());
        let epoch = screen.update(&first, gens(2));
        assert_eq!(epoch.len(), 1);
        assert_eq!(epoch[0].2.kind, FrameKind::Baseline);
        assert!(payload(&epoch[0]).full);
        assert_eq!(screen.generations(), gens(2));
    }

    #[test]
    fn resources_are_cached_by_hash_across_updates() {
        let first = scene(b"one");
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, DEVICE_CAPS));
        let sent = screen.update(&first, gens(1));
        let _ = screen.ack(1, sent[0].1);
        assert!(screen.cached_resources() > 0);
        let second = scene_with(b"two", 30);
        let sent = screen.update(&second, gens(2));
        let _ = screen.ack(1, sent[0].1);
        let back = screen.update(&first, gens(3));
        let patch = payload(&back[0]);
        assert!(!patch.nodes.is_empty());
        assert!(
            screen.cache_hits() > 0,
            "reused font resource came from the hash cache"
        );
    }

    fn run(
        screen: &mut SceneScreen,
        scene: &Scene,
        generations: Generations,
    ) -> (bool, Vec<ScenePatch>) {
        let mut queue = screen.update(scene, generations);
        let mut baseline = false;
        let mut patches = Vec::new();
        while let Some(send) = queue.first().cloned() {
            let patch = payload(&send);
            if send.2.kind == FrameKind::Baseline && patch.full {
                baseline = true;
            }
            patches.push(patch);
            queue = screen.ack(1, send.1);
        }
        (baseline, patches)
    }

    fn has_bitmap(patches: &[ScenePatch]) -> bool {
        patches.iter().any(|patch| {
            patch
                .nodes
                .iter()
                .any(|node| matches!(node.kind, SceneNodeKind::Bitmap(_)))
        })
    }

    fn has_text(patches: &[ScenePatch]) -> bool {
        patches.iter().any(|patch| {
            patch
                .nodes
                .iter()
                .any(|node| matches!(node.kind, SceneNodeKind::Text { .. }))
        })
    }

    fn test_pixels(width: usize, height: usize) -> Vec<u8> {
        let mut out = alloc::vec![0u8; width * height * 2];
        for y in 0..height {
            for x in 0..width {
                let value = ((x * 37 + y * 17) & 0xffff) as u16;
                let at = (y * width + x) * 2;
                out[at..at + 2].copy_from_slice(&value.to_be_bytes());
            }
        }
        out
    }

    fn expected_crop(
        pixels: &[u8],
        width: usize,
        rect: Rect,
        out_w: usize,
        out_h: usize,
    ) -> Vec<u8> {
        let mut out = alloc::vec![0u8; out_w * out_h * 2];
        for y in 0..out_h {
            for x in 0..out_w {
                let sx = rect.x + x as i32;
                let sy = rect.y + y as i32;
                if sx < 0 || sy < 0 {
                    continue;
                }
                let sx = sx as usize;
                let sy = sy as usize;
                let src = (sy * width + sx) * 2;
                let dst = (y * out_w + x) * 2;
                out[dst..dst + 2].copy_from_slice(&pixels[src..src + 2]);
            }
        }
        out
    }

    #[test]
    fn bitmap_leaves_carry_cropped_rgb565_and_travel_as_resource_frames() {
        let pixels = test_pixels(10, 8);
        let hash = ResourceHash::of(b"paint-leaf");
        let rect = Rect::new(3, 2, 4, 3);
        let mut builder = iot_core::ui::SceneBuilder::new(None);
        builder.node(
            iot_core::ui::SceneKey::of(1, 0),
            rect,
            SceneNodeKind::Bitmap(BitmapFallback {
                resource: hash,
                width: 4,
                height: 3,
            }),
        );
        let mut scene = builder.finish();
        scene.intern_resource(Resource {
            hash,
            kind: ResourceKind::Bitmap,
            len: 4 * 3 * 2,
            width: 4,
            height: 3,
        });
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, DEVICE_CAPS));
        let sent = screen.update_with_frame(
            &scene,
            gens(1),
            Some(ScenePixels {
                pixels: &pixels,
                width: 10,
                height: 8,
            }),
        );
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].2.kind, FrameKind::Baseline);
        let next = screen.ack(1, sent[0].1);
        assert_eq!(next.len(), 1, "resource bytes follow the baseline metadata");
        let resource = &next[0].2;
        assert_eq!(resource.kind, FrameKind::Resource);
        assert_eq!(&resource.payload[..4], &hash.0.to_le_bytes());
        let expected = expected_crop(&pixels, 10, rect, 4, 3);
        assert_eq!(&resource.payload[4..], &expected[..]);
        assert_eq!(screen.cached_bytes(), expected.len());
        // Timeout retransmits the resource frame with a fresh sequence.
        let resent = screen.timeout(1, next[0].1);
        assert_eq!(resent.len(), 1);
        assert_eq!(resent[0].2.kind, FrameKind::Resource);
        assert_ne!(resent[0].1, next[0].1);
        let drained = screen.ack(1, resent[0].1);
        assert!(drained.is_empty());
        // Another view receives the same cached bytes under its own sequence.
        assert!(screen.add_view(2, DEVICE_CAPS));
        let baseline = screen.update_with_frame(&scene, gens(1), None);
        assert_eq!(baseline.len(), 1);
        assert_eq!(baseline[0].0, 2);
        let resource2 = screen.ack(2, baseline[0].1);
        assert_eq!(resource2.len(), 1);
        assert_eq!(resource2[0].2.kind, FrameKind::Resource);
        assert_eq!(resource2[0].2.payload, resource.payload);
    }

    #[test]
    fn fallback_text_leaves_are_cropped_into_device_bitmaps() {
        let pixels = test_pixels(24, 16);
        let run = iot_core::ui::TextRun {
            bytes: b"hi".to_vec(),
            font: ResourceHash(1),
            color: 0xffff_ffff,
            size_px: 12,
            glyphs: Vec::new(),
        };
        let rect = Rect::new(2, 1, 12, 6);
        let mut builder = iot_core::ui::SceneBuilder::new(None);
        builder.node(
            iot_core::ui::SceneKey::of(2, 0),
            rect,
            SceneNodeKind::Text { run },
        );
        let mut scene = builder.finish();
        scene.intern_resource(Resource {
            hash: ResourceHash(1),
            kind: ResourceKind::Font,
            len: 0,
            width: 0,
            height: 0,
        });
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, CAP_SCENE | CAP_BITMAP_FALLBACK));
        let sent = screen.update_with_frame(
            &scene,
            gens(1),
            Some(ScenePixels {
                pixels: &pixels,
                width: 24,
                height: 16,
            }),
        );
        let baseline = payload(&sent[0]);
        let bitmap = baseline
            .nodes
            .iter()
            .find_map(|node| match &node.kind {
                SceneNodeKind::Bitmap(bitmap) => Some(*bitmap),
                _ => None,
            })
            .expect("fallback text became a bitmap leaf");
        assert_eq!((bitmap.width, bitmap.height), (12, 6));
        assert!(
            baseline
                .resources
                .iter()
                .all(|resource| resource.kind != ResourceKind::Font),
            "fallback stream drops glyph resources"
        );
        let resource = screen
            .ack(1, sent[0].1)
            .into_iter()
            .next()
            .expect("bitmap bytes follow");
        assert_eq!(resource.2.kind, FrameKind::Resource);
        assert_eq!(&resource.2.payload[..4], &bitmap.resource.0.to_le_bytes());
        let expected = expected_crop(&pixels, 24, rect, 12, 6);
        assert_eq!(&resource.2.payload[4..], &expected[..]);
    }

    #[test]
    fn resource_cache_evicts_oldest_bytes_above_its_budget() {
        let mut cache = ResourceCache::default();
        let chunk = alloc::vec![0xab; 128 * 1024];
        for index in 1..=6u32 {
            cache.store_bytes(ResourceHash(index), chunk.clone());
        }
        assert!(cache.total <= MAX_SCENE_RESOURCE_BYTES);
        assert!(
            cache.bytes(ResourceHash(1)).is_none(),
            "oldest evicted first"
        );
        assert!(cache.bytes(ResourceHash(6)).is_some(), "newest kept");
    }

    #[test]
    fn unsupported_clients_receive_bitmap_fallback_and_hysteresis_avoids_flapping() {
        let first = scene(b"one");
        let mut screen = SceneScreen::new(0);
        assert!(screen.add_view(1, CAP_SCENE | CAP_BITMAP_FALLBACK));
        let (baseline, patches) = run(&mut screen, &first, gens(1));
        assert!(baseline);
        assert!(
            has_bitmap(&patches),
            "without glyph support text becomes a bitmap leaf"
        );
        assert!(
            patches
                .iter()
                .flat_map(|patch| &patch.resources)
                .all(|resource| !matches!(resource.kind, ResourceKind::Font))
        );
        assert!(screen.renegotiate(1, DEVICE_CAPS));
        // A view returning from fallback must sustain the longer recovery threshold (4).
        for (index, label) in [b"two".as_slice(), b"three", b"four"].iter().enumerate() {
            let (baseline, patches) = run(&mut screen, &scene(label), gens(2 + index as u32));
            assert!(!baseline, "recovery frame {index} stays in fallback");
            assert!(has_bitmap(&patches));
        }
        let (baseline, patches) = run(&mut screen, &scene(b"five"), gens(5));
        assert!(baseline, "fourth recovery frame switches to full");
        assert!(has_text(&patches), "restored baseline carries glyph runs");
        // Losing glyph support switches back after the shorter fallback threshold (2).
        assert!(screen.renegotiate(1, CAP_SCENE | CAP_BITMAP_FALLBACK));
        let (baseline, patches) = run(&mut screen, &scene(b"six"), gens(6));
        assert!(!baseline);
        assert!(has_text(&patches));
        let (baseline, patches) = run(&mut screen, &scene(b"seven"), gens(7));
        assert!(baseline);
        assert!(has_bitmap(&patches));
        // And recovering again still waits the full four frames.
        assert!(screen.renegotiate(1, DEVICE_CAPS));
        for (index, label) in [b"eight".as_slice(), b"nine", b"ten"].iter().enumerate() {
            let (baseline, patches) = run(&mut screen, &scene(label), gens(8 + index as u32));
            assert!(!baseline);
            assert!(has_bitmap(&patches));
        }
        let (baseline, patches) = run(&mut screen, &scene(b"eleven"), gens(11));
        assert!(baseline);
        assert!(has_text(&patches));
    }
}
