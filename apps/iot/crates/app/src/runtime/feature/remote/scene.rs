//! Shape 4 (`/ws/scene`): shared snapshot baseline/delta chunks, real image
//! resources and per-view ACK windows.
//!
//! The device encodes the same [`FrameSnapshot`] the native renderer paints from; the browser
//! WASM module decodes it with the shared codec and rasterises it with the shared UI framework.
//! Each view has its own bounded single-in-flight chunk stream and ACK baseline.
#![cfg_attr(not(feature = "page-model"), allow(dead_code))]

use alloc::sync::Arc;
use alloc::vec::Vec;

use iot_core::remote::{FrameKind, Generations};

use super::ScenePixels;
use super::wire::{CAP_SCENE, CAP_SCENE_TILES};

/// Snapshot bytes per transport chunk.
pub const SCENE_CHUNK_BYTES: usize = 1024;
/// Resource bytes per transport chunk.
pub const SCENE_RESOURCE_CHUNK_BYTES: usize = 4096;
/// Snapshot chunk header: `[index u16][count u16]`.
pub const SNAPSHOT_CHUNK_HEADER_BYTES: usize = 4;
/// Resource chunk header: `[hash u32][kind u8][width u16][height u16][index u16][count u16]`.
pub const RESOURCE_CHUNK_HEADER_BYTES: usize = 13;
/// Tiled resource chunks append `[x u16][y u16][w u16][h u16]`.
pub const RESOURCE_TILE_HEADER_BYTES: usize = RESOURCE_CHUNK_HEADER_BYTES + 8;
/// Resource kind byte for packed full RGB565 image content.
pub const RESOURCE_KIND_RGB565: u8 = 2;
/// Resource kind byte for one bounded RGB565 tile patch.
/// Kind 3 stays reserved for the shared renderer's RGB888 fixture, so tiles use 4.
pub const RESOURCE_KIND_RGB565_TILE: u8 = 4;
/// Camera resource tile edge in pixels; one tile fits one resource chunk.
pub const RESOURCE_TILE_SIZE: u16 = 32;
/// The fixed resource slot a live camera frame occupies in the shared renderer.
pub const CAMERA_FRAME_RESOURCE: u32 = iot_core::drivers::camera::CAMERA_FRAME_RESOURCE;

/// What the device advertises for `/ws/scene`: the shared renderer plus bounded resource tiles.
pub const DEVICE_CAPS: u32 = CAP_SCENE | CAP_SCENE_TILES;

/// One outgoing frame body: a small stack header followed by a slice of shared bytes.
/// Snapshot chunks keep a range into the shared baseline instead of copying every chunk.
#[derive(Clone)]
pub struct Payload {
    source: Arc<Vec<u8>>,
    start: usize,
    end: usize,
    prefix: [u8; SNAPSHOT_CHUNK_HEADER_BYTES],
    prefix_len: u8,
}

impl Payload {
    pub fn whole(source: Arc<Vec<u8>>) -> Self {
        let end = source.len();
        Self {
            source,
            start: 0,
            end,
            prefix: [0; SNAPSHOT_CHUNK_HEADER_BYTES],
            prefix_len: 0,
        }
    }

    pub fn from_vec(bytes: Vec<u8>) -> Self {
        Self::whole(Arc::new(bytes))
    }

    fn snapshot(source: Arc<Vec<u8>>, start: usize, end: usize, index: u16, count: u16) -> Self {
        let mut prefix = [0u8; SNAPSHOT_CHUNK_HEADER_BYTES];
        prefix[..2].copy_from_slice(&index.to_le_bytes());
        prefix[2..].copy_from_slice(&count.to_le_bytes());
        Self {
            source,
            start,
            end,
            prefix,
            prefix_len: SNAPSHOT_CHUNK_HEADER_BYTES as u8,
        }
    }

    pub fn len(&self) -> usize {
        usize::from(self.prefix_len) + (self.end - self.start)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn prefix(&self) -> &[u8] {
        &self.prefix[..usize::from(self.prefix_len)]
    }

    pub fn body(&self) -> &[u8] {
        &self.source[self.start..self.end]
    }

    /// Full contiguous bytes for a payload that carries no copied wire prefix.
    pub fn as_slice(&self) -> &[u8] {
        assert_eq!(self.prefix_len, 0);
        assert_eq!(self.start, 0);
        &self.source[..]
    }

    pub fn to_vec(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        out.extend_from_slice(self.prefix());
        out.extend_from_slice(self.body());
        out
    }

    pub fn starts_with(&self, bytes: &[u8]) -> bool {
        bytes.len() <= self.len()
            && bytes
                .iter()
                .enumerate()
                .all(|(index, &byte)| self[index] == byte)
    }

    pub fn ends_with(&self, bytes: &[u8]) -> bool {
        bytes.len() <= self.len()
            && bytes
                .iter()
                .enumerate()
                .all(|(index, &byte)| self[self.len() - bytes.len() + index] == byte)
    }
}

impl core::fmt::Debug for Payload {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Payload").field("len", &self.len()).finish()
    }
}

impl PartialEq for Payload {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && (0..self.len()).all(|index| self[index] == other[index])
    }
}

impl Eq for Payload {}

impl core::ops::Index<usize> for Payload {
    type Output = u8;

    fn index(&self, index: usize) -> &u8 {
        let prefix_len = usize::from(self.prefix_len);
        if index < prefix_len {
            &self.prefix[index]
        } else {
            &self.source[self.start + index - prefix_len]
        }
    }
}

/// One encoded chunk waiting for its view-specific sequence number and header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneChunk {
    pub kind: FrameKind,
    pub payload: Payload,
    /// Content digest and the final chunk position for a resource update.
    pub resource_digest: Option<u32>,
    pub resource_last: bool,
    pub(super) resource_after: Option<Arc<ResourceState>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceState {
    width: u16,
    height: u16,
    digest: u32,
    pixels: Arc<Vec<u8>>,
    tiles: Vec<u32>,
    cols: u16,
}

type SceneSend = (u32, u16, SceneChunk);

#[derive(Clone)]
struct ResourceBaseline {
    width: u16,
    height: u16,
    digest: u32,
    tiles: Vec<u32>,
}

impl ResourceBaseline {
    fn from_state(state: &ResourceState) -> Self {
        Self {
            width: state.width,
            height: state.height,
            digest: state.digest,
            tiles: state.tiles.clone(),
        }
    }
}

struct SceneUpdate {
    chunks: Vec<SceneChunk>,
    baseline: Arc<Vec<u8>>,
    generations: Generations,
}

struct SceneView {
    id: u32,
    caps: u32,
    baseline: Option<Arc<Vec<u8>>>,
    generations: Option<Generations>,
    resource: Option<ResourceBaseline>,
    active: Option<SceneUpdate>,
    chunk: usize,
    inflight: Option<u16>,
    dirty: bool,
    next_seq: u16,
    acked: u32,
    superseded: u32,
    timed_out: u32,
    chunks_sent: u32,
}

impl SceneView {
    fn new(id: u32, caps: u32) -> Self {
        Self {
            id,
            caps,
            baseline: None,
            generations: None,
            resource: None,
            active: None,
            chunk: 0,
            inflight: None,
            dirty: false,
            next_seq: 1,
            acked: 0,
            superseded: 0,
            timed_out: 0,
            chunks_sent: 0,
        }
    }

    fn next_seq(&mut self) -> u16 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        seq
    }

    fn busy(&self) -> bool {
        self.active.is_some() || self.inflight.is_some()
    }

    fn queue_update(&mut self, update: SceneUpdate) -> Option<SceneSend> {
        if self.busy() {
            if self.dirty {
                self.superseded += 1;
            }
            self.dirty = true;
            return None;
        }
        self.active = Some(update);
        self.chunk = 0;
        self.send_current_chunk()
    }

    fn send_current_chunk(&mut self) -> Option<SceneSend> {
        if self.inflight.is_some() {
            return None;
        }
        let chunk = self
            .active
            .as_ref()
            .and_then(|active| active.chunks.get(self.chunk))
            .cloned();
        let Some(chunk) = chunk else {
            self.active = None;
            self.chunk = 0;
            return None;
        };
        let seq = self.next_seq();
        self.inflight = Some(seq);
        self.chunks_sent += 1;
        Some((self.id, seq, chunk))
    }

    fn ack(&mut self, seq: u16, spare: &mut Vec<Vec<u8>>) -> (bool, Option<SceneSend>) {
        if self.inflight != Some(seq) {
            return (false, None);
        }
        self.inflight = None;
        self.acked += 1;
        if let Some(chunk) = self
            .active
            .as_ref()
            .and_then(|active| active.chunks.get(self.chunk))
            && chunk.resource_last
            && let Some(after) = &chunk.resource_after
        {
            self.resource = Some(ResourceBaseline::from_state(after));
        }
        self.chunk += 1;
        let finished = self
            .active
            .as_ref()
            .is_some_and(|active| self.chunk >= active.chunks.len());
        if finished {
            if let Some(update) = self.active.take() {
                let old = self.baseline.replace(Arc::clone(&update.baseline));
                recycle_baseline(spare, old);
                self.generations = Some(update.generations);
            }
            self.chunk = 0;
        }
        (true, self.send_current_chunk())
    }

    fn timeout(&mut self, seq: u16) -> (bool, Option<SceneSend>) {
        if self.inflight != Some(seq) {
            return (false, None);
        }
        self.inflight = None;
        self.timed_out += 1;
        (true, self.send_current_chunk())
    }
}

fn supports_scene(caps: u32) -> bool {
    caps & CAP_SCENE != 0
}

fn split_chunks(bytes: &[u8], limit: usize) -> (usize, usize) {
    let limit = limit.max(1);
    let count = bytes.len().div_ceil(limit).max(1);
    (count, limit)
}

fn push_snapshot_chunks(kind: FrameKind, source: &Arc<Vec<u8>>, chunks: &mut Vec<SceneChunk>) {
    let bytes = source.as_slice();
    let (count, limit) = split_chunks(bytes, SCENE_CHUNK_BYTES);
    for index in 0..count {
        let start = index * limit;
        let end = (start + limit).min(bytes.len());
        chunks.push(SceneChunk {
            kind,
            payload: Payload::snapshot(Arc::clone(source), start, end, index as u16, count as u16),
            resource_digest: None,
            resource_last: false,
            resource_after: None,
        });
    }
}

fn digest(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for byte in bytes {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn tile_bounds(width: u16, height: u16, cols: u16, index: usize) -> (u16, u16, u16, u16) {
    let tx = (index as u32 % u32::from(cols)) as u16;
    let ty = (index as u32 / u32::from(cols)) as u16;
    let x = tx.saturating_mul(RESOURCE_TILE_SIZE);
    let y = ty.saturating_mul(RESOURCE_TILE_SIZE);
    let w = (width - x).min(RESOURCE_TILE_SIZE);
    let h = (height - y).min(RESOURCE_TILE_SIZE);
    (x, y, w, h)
}

fn tile_digest(pixels: &[u8], width: u16, x: u16, y: u16, w: u16, h: u16) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    let stride = usize::from(width) * 2;
    let row_bytes = usize::from(w) * 2;
    for row in usize::from(y)..usize::from(y) + usize::from(h) {
        let start = row * stride + usize::from(x) * 2;
        for byte in &pixels[start..start + row_bytes] {
            hash ^= u32::from(*byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
    }
    hash
}

impl ResourceState {
    fn new(pixels: &[u8], width: usize, height: usize) -> Option<Self> {
        let width = u16::try_from(width).ok()?;
        let height = u16::try_from(height).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let needed = usize::from(width)
            .checked_mul(usize::from(height))?
            .checked_mul(2)?;
        let bytes = pixels.get(..needed)?;
        let cols = width.div_ceil(RESOURCE_TILE_SIZE);
        let rows = height.div_ceil(RESOURCE_TILE_SIZE);
        let mut tiles = Vec::with_capacity(usize::from(cols) * usize::from(rows));
        for index in 0..usize::from(cols) * usize::from(rows) {
            let (x, y, w, h) = tile_bounds(width, height, cols, index);
            tiles.push(tile_digest(bytes, width, x, y, w, h));
        }
        Some(Self {
            width,
            height,
            digest: digest(bytes),
            pixels: Arc::new(bytes.to_vec()),
            tiles,
            cols,
        })
    }
}

fn push_full_resource_chunks(state: &Arc<ResourceState>, chunks: &mut Vec<SceneChunk>) {
    let bytes = state.pixels.as_slice();
    let (count, limit) = split_chunks(bytes, SCENE_RESOURCE_CHUNK_BYTES);
    for index in 0..count {
        let start = index * limit;
        let end = (start + limit).min(bytes.len());
        let last = index + 1 == count;
        let mut payload = Vec::with_capacity(RESOURCE_CHUNK_HEADER_BYTES + (end - start));
        payload.extend_from_slice(&CAMERA_FRAME_RESOURCE.to_le_bytes());
        payload.push(RESOURCE_KIND_RGB565);
        payload.extend_from_slice(&state.width.to_le_bytes());
        payload.extend_from_slice(&state.height.to_le_bytes());
        payload.extend_from_slice(&(index as u16).to_le_bytes());
        payload.extend_from_slice(&(count as u16).to_le_bytes());
        payload.extend_from_slice(&bytes[start..end]);
        chunks.push(SceneChunk {
            kind: FrameKind::Resource,
            payload: Payload::from_vec(payload),
            resource_digest: Some(state.digest),
            resource_last: last,
            resource_after: last.then(|| Arc::clone(state)),
        });
    }
}

fn push_tile_resource_chunks(
    state: &Arc<ResourceState>,
    changed: &[usize],
    chunks: &mut Vec<SceneChunk>,
) {
    let count = changed.len();
    let stride = usize::from(state.width) * 2;
    for (position, &index) in changed.iter().enumerate() {
        let (x, y, w, h) = tile_bounds(state.width, state.height, state.cols, index);
        let last = position + 1 == count;
        let row_bytes = usize::from(w) * 2;
        let mut payload =
            Vec::with_capacity(RESOURCE_TILE_HEADER_BYTES + row_bytes * usize::from(h));
        payload.extend_from_slice(&CAMERA_FRAME_RESOURCE.to_le_bytes());
        payload.push(RESOURCE_KIND_RGB565_TILE);
        payload.extend_from_slice(&state.width.to_le_bytes());
        payload.extend_from_slice(&state.height.to_le_bytes());
        payload.extend_from_slice(&(position as u16).to_le_bytes());
        payload.extend_from_slice(&(count as u16).to_le_bytes());
        for value in [x, y, w, h] {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        for row in usize::from(y)..usize::from(y) + usize::from(h) {
            let start = row * stride + usize::from(x) * 2;
            payload.extend_from_slice(&state.pixels[start..start + row_bytes]);
        }
        chunks.push(SceneChunk {
            kind: FrameKind::Resource,
            payload: Payload::from_vec(payload),
            resource_digest: Some(state.digest),
            resource_last: last,
            resource_after: last.then(|| Arc::clone(state)),
        });
    }
}

/// A patch larger than one transport chunk costs more peak heap than a fresh baseline shares;
/// fall back to the baseline when the delta would cross that budget.
#[cfg(feature = "page-model")]
const MAX_PATCH_BYTES: usize = SCENE_CHUNK_BYTES;

#[cfg(feature = "page-model")]
fn encode_patch(base: &[u8], next: &[u8]) -> Option<Vec<u8>> {
    crate::shared::snapshot::codec::encode_delta_within(base, next, MAX_PATCH_BYTES)
}

/// A baseline kept for the next update is usually one small page snapshot. Keeping one spare
/// avoids reallocating it on every footer fade while bounding what a detached or oversized
/// screen can retain on the C6 heap.
const MAX_POOLED_BASELINE_BYTES: usize = 8 * 1024;

fn recycle_baseline(spare: &mut Vec<Vec<u8>>, baseline: Option<Arc<Vec<u8>>>) {
    let Some(baseline) = baseline else {
        return;
    };
    let Ok(mut bytes) = Arc::try_unwrap(baseline) else {
        return;
    };
    bytes.clear();
    if spare.is_empty() && bytes.capacity() <= MAX_POOLED_BASELINE_BYTES {
        spare.push(bytes);
    }
}

#[cfg(not(feature = "page-model"))]
fn encode_patch(_base: &[u8], _next: &[u8]) -> Option<Vec<u8>> {
    None
}

/// One screen's scene channel: shared snapshot encoding and per-view chunk streams.
pub struct SceneScreen {
    screen_id: u8,
    views: Vec<SceneView>,
    baseline: Option<Arc<Vec<u8>>>,
    spare: Vec<Vec<u8>>,
    generations: Option<Generations>,
    resource: Option<Arc<ResourceState>>,
    cached_resource_chunks: usize,
    pending: bool,
    encoded: u32,
    superseded_updates: u32,
}

impl SceneScreen {
    pub fn new(screen_id: u8) -> Self {
        Self {
            screen_id,
            views: Vec::new(),
            baseline: None,
            spare: Vec::new(),
            generations: None,
            resource: None,
            cached_resource_chunks: 0,
            pending: false,
            encoded: 0,
            superseded_updates: 0,
        }
    }

    pub fn screen_id(&self) -> u8 {
        self.screen_id
    }

    pub fn views(&self) -> usize {
        self.views.len()
    }

    pub fn has_demand(&self) -> bool {
        self.views.iter().any(|view| supports_scene(view.caps))
    }

    pub fn has_baseline(&self) -> bool {
        self.baseline.is_some()
    }

    /// True when an offer was deferred because every view was busy and a view has since become
    /// ready for a fresh snapshot.
    pub fn needs_snapshot(&self) -> bool {
        self.pending && self.views.iter().any(|view| !view.busy())
    }

    pub fn accepting_ack(&self, view: u32, seq: u16) -> bool {
        self.views
            .iter()
            .find(|v| v.id == view)
            .is_some_and(|v| v.inflight == Some(seq))
    }

    pub fn view_inflight(&self, view: u32) -> Option<u16> {
        self.views
            .iter()
            .find(|v| v.id == view)
            .and_then(|v| v.inflight)
    }

    pub fn add_view(&mut self, id: u32, client_caps: u32) -> bool {
        if !supports_scene(client_caps) {
            return false;
        }
        if let Some(view) = self.views.iter_mut().find(|view| view.id == id) {
            view.caps = client_caps;
            return true;
        }
        self.views.push(SceneView::new(id, client_caps));
        true
    }

    pub fn remove_view(&mut self, id: u32) -> bool {
        let before = self.views.len();
        self.views.retain(|view| view.id != id);
        let removed = self.views.len() != before;
        if removed && self.views.is_empty() {
            self.baseline = None;
            self.spare.clear();
            self.generations = None;
            self.resource = None;
            self.cached_resource_chunks = 0;
            self.pending = false;
        }
        removed
    }

    pub fn detach(&mut self, view: u32) -> bool {
        self.remove_view(view)
    }

    pub fn renegotiate(&mut self, view: u32, client_caps: u32) -> bool {
        if !supports_scene(client_caps) {
            return false;
        }
        let Some(existing) = self.views.iter_mut().find(|v| v.id == view) else {
            return false;
        };
        existing.caps = client_caps;
        true
    }

    pub fn view_acked(&self, view: u32) -> Option<u32> {
        self.views.iter().find(|v| v.id == view).map(|v| v.acked)
    }

    pub fn view_timed_out(&self, view: u32) -> Option<u32> {
        self.views
            .iter()
            .find(|v| v.id == view)
            .map(|v| v.timed_out)
    }

    pub fn view_superseded(&self, view: u32) -> Option<u32> {
        self.views
            .iter()
            .find(|v| v.id == view)
            .map(|v| v.superseded)
    }

    pub fn cached_resources(&self) -> usize {
        self.cached_resource_chunks
    }

    pub fn encoded_updates(&self) -> u32 {
        self.encoded
    }

    pub fn superseded_updates(&self) -> u32 {
        self.superseded_updates
    }

    pub fn encoded(&self) -> u32 {
        self.encoded
    }

    pub fn cached_bytes(&self) -> usize {
        self.resource
            .as_ref()
            .map(|state| state.pixels.len())
            .unwrap_or(0)
    }

    fn create_update(&self, view: &SceneView) -> Option<SceneUpdate> {
        let generations = self.generations?;
        let baseline = self.baseline.as_ref()?;
        let mut items: Vec<SceneChunk> = Vec::new();
        if let Some(current) = &self.resource {
            match &view.resource {
                Some(base)
                    if base.width == current.width
                        && base.height == current.height
                        && base.digest == current.digest => {}
                Some(base)
                    if view.caps & CAP_SCENE_TILES != 0
                        && base.width == current.width
                        && base.height == current.height
                        && base.tiles.len() == current.tiles.len() =>
                {
                    let changed: Vec<usize> = base
                        .tiles
                        .iter()
                        .zip(current.tiles.iter())
                        .enumerate()
                        .filter_map(|(index, (old, new))| (old != new).then_some(index))
                        .collect();
                    if !changed.is_empty() {
                        push_tile_resource_chunks(current, &changed, &mut items);
                    }
                }
                _ => push_full_resource_chunks(current, &mut items),
            }
        }
        let generations_changed = view.generations != Some(generations);
        let baseline_changed = view.baseline.as_ref().is_none_or(|old| old != baseline);
        if generations_changed || view.baseline.is_none() {
            push_snapshot_chunks(FrameKind::Baseline, baseline, &mut items);
        } else if baseline_changed {
            let old = view.baseline.as_ref().map_or(&[][..], |old| old.as_slice());
            match encode_patch(old, baseline.as_slice()) {
                Some(delta) => {
                    let delta = Arc::new(delta);
                    push_snapshot_chunks(FrameKind::Patch, &delta, &mut items);
                }
                None => push_snapshot_chunks(FrameKind::Baseline, baseline, &mut items),
            }
        }
        if items.is_empty() {
            None
        } else {
            Some(SceneUpdate {
                chunks: items,
                baseline: Arc::clone(baseline),
                generations,
            })
        }
    }

    fn activate(&mut self, index: usize) -> Option<SceneSend> {
        if self.views[index].busy() {
            return None;
        }
        let update = self.create_update(&self.views[index])?;
        self.views[index].queue_update(update)
    }

    /// Sends the latest full baseline and current image resources to one view.
    pub fn replay(&mut self, view: u32, _generations: Generations) -> Option<SceneSend> {
        self.baseline.as_ref()?;
        let index = self.views.iter().position(|v| v.id == view)?;
        self.views[index].baseline = None;
        self.views[index].generations = None;
        self.views[index].resource = None;
        if self.views[index].busy() {
            self.views[index].dirty = true;
            return None;
        }
        self.activate(index)
    }

    #[cfg(feature = "page-model")]
    pub fn update(
        &mut self,
        snapshot: &crate::shared::snapshot::FrameSnapshot,
        generations: Generations,
        pixels: Option<ScenePixels<'_>>,
        overrides: &crate::shared::snapshot::FrameOverrides,
    ) -> Vec<SceneSend> {
        use crate::shared::route::PageId;
        use crate::shared::snapshot::codec;

        if self.views.iter().all(SceneView::busy) {
            for view in &mut self.views {
                if view.dirty {
                    view.superseded += 1;
                    self.superseded_updates = self.superseded_updates.wrapping_add(1);
                }
                view.dirty = true;
            }
            self.pending = true;
            return Vec::new();
        }

        let mut next = self
            .spare
            .pop()
            .unwrap_or_else(|| Vec::with_capacity(SCENE_CHUNK_BYTES * 4));
        codec::encode_frame_overrides_into(&mut next, snapshot, overrides);
        let old = self.baseline.replace(Arc::new(next));
        recycle_baseline(&mut self.spare, old);
        self.encoded = self.encoded.wrapping_add(1);
        self.generations = Some(generations);
        self.pending = false;
        if snapshot.page == PageId::Camera
            && let Some(pixels) = pixels
            && let Some(state) = ResourceState::new(pixels.pixels, pixels.width, pixels.height)
            && self.resource.as_ref().is_none_or(|current| {
                current.digest != state.digest
                    || current.width != state.width
                    || current.height != state.height
            })
        {
            self.cached_resource_chunks = state
                .pixels
                .len()
                .div_ceil(SCENE_RESOURCE_CHUNK_BYTES)
                .max(1);
            self.resource = Some(Arc::new(state));
            self.encoded = self.encoded.wrapping_add(1);
        }
        let mut out = Vec::new();
        for index in 0..self.views.len() {
            if self.views[index].busy() {
                if self.views[index].dirty {
                    self.views[index].superseded += 1;
                    self.superseded_updates = self.superseded_updates.wrapping_add(1);
                }
                self.views[index].dirty = true;
            } else if let Some(send) = self.activate(index) {
                out.push(send);
            }
        }
        out
    }

    #[cfg(not(feature = "page-model"))]
    pub fn update(
        &mut self,
        _snapshot: &crate::shared::snapshot::FrameSnapshot,
        _generations: Generations,
        _pixels: Option<ScenePixels<'_>>,
        _overrides: &crate::shared::snapshot::FrameOverrides,
    ) -> Vec<SceneSend> {
        Vec::new()
    }

    pub fn ack(&mut self, view: u32, seq: u16) -> Option<SceneSend> {
        let index = self.views.iter().position(|v| v.id == view)?;
        let (accepted, mut send) = self.views[index].ack(seq, &mut self.spare);
        if !accepted {
            return None;
        }
        if !self.pending && !self.views[index].busy() && self.views[index].dirty {
            self.views[index].dirty = false;
            send = self.activate(index);
        }
        send
    }

    pub fn timeout(&mut self, view: u32, seq: u16) -> Option<SceneSend> {
        let existing = self.views.iter_mut().find(|v| v.id == view)?;
        let (accepted, send) = existing.timeout(seq);
        accepted.then_some(send).flatten()
    }
}
