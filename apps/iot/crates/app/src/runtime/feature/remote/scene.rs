//! Shape 4 (`/ws/scene`): shared snapshot baseline/delta chunks, real image
//! resources and per-view ACK windows.
//!
//! The device encodes the same [`FrameSnapshot`] the native renderer paints from; the browser
//! WASM module decodes it with the shared codec and rasterises it with the shared UI framework.
//! Each view has its own bounded single-in-flight chunk stream and ACK baseline.
#![cfg_attr(not(feature = "projection"), allow(dead_code))]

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

/// One encoded chunk waiting for its view-specific sequence number and header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneChunk {
    pub kind: FrameKind,
    pub payload: Arc<Vec<u8>>,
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

type SceneSend = (u32, u16, Arc<SceneChunk>);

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
    chunks: Vec<Arc<SceneChunk>>,
    baseline: Arc<Vec<u8>>,
    generations: Generations,
}

struct SceneView {
    id: u32,
    caps: u32,
    baseline: Vec<u8>,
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
            baseline: Vec::new(),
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

    fn queue_update(&mut self, update: SceneUpdate, out: &mut Vec<SceneSend>) {
        if self.busy() {
            if self.dirty {
                self.superseded += 1;
            }
            self.dirty = true;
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
            .and_then(|active| active.chunks.get(self.chunk))
            .cloned();
        let Some(chunk) = chunk else {
            self.active = None;
            self.chunk = 0;
            return;
        };
        let seq = self.next_seq();
        self.inflight = Some(seq);
        self.chunks_sent += 1;
        out.push((self.id, seq, chunk));
    }

    fn ack(&mut self, seq: u16, out: &mut Vec<SceneSend>) -> bool {
        if self.inflight != Some(seq) {
            return false;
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
                self.baseline = update.baseline.as_ref().clone();
                self.generations = Some(update.generations);
            }
            self.chunk = 0;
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
        self.send_current_chunk(out);
        true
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

fn snapshot_chunks(kind: FrameKind, bytes: &[u8]) -> Vec<Arc<SceneChunk>> {
    let (count, limit) = split_chunks(bytes, SCENE_CHUNK_BYTES);
    let mut chunks = Vec::with_capacity(count);
    for index in 0..count {
        let start = index * limit;
        let end = (start + limit).min(bytes.len());
        let mut payload = Vec::with_capacity(SNAPSHOT_CHUNK_HEADER_BYTES + (end - start));
        payload.extend_from_slice(&(index as u16).to_le_bytes());
        payload.extend_from_slice(&(count as u16).to_le_bytes());
        payload.extend_from_slice(&bytes[start..end]);
        chunks.push(Arc::new(SceneChunk {
            kind,
            payload: Arc::new(payload),
            resource_digest: None,
            resource_last: false,
            resource_after: None,
        }));
    }
    chunks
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

fn full_resource_chunks(state: &Arc<ResourceState>) -> Vec<Arc<SceneChunk>> {
    let bytes = state.pixels.as_slice();
    let (count, limit) = split_chunks(bytes, SCENE_RESOURCE_CHUNK_BYTES);
    let mut chunks = Vec::with_capacity(count);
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
        chunks.push(Arc::new(SceneChunk {
            kind: FrameKind::Resource,
            payload: Arc::new(payload),
            resource_digest: Some(state.digest),
            resource_last: last,
            resource_after: last.then(|| Arc::clone(state)),
        }));
    }
    chunks
}

fn tile_resource_chunks(state: &Arc<ResourceState>, changed: &[usize]) -> Vec<Arc<SceneChunk>> {
    let count = changed.len();
    let mut chunks = Vec::with_capacity(count);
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
        chunks.push(Arc::new(SceneChunk {
            kind: FrameKind::Resource,
            payload: Arc::new(payload),
            resource_digest: Some(state.digest),
            resource_last: last,
            resource_after: last.then(|| Arc::clone(state)),
        }));
    }
    chunks
}

#[cfg(feature = "projection")]
fn encode_patch(base: &[u8], next: &[u8]) -> Vec<u8> {
    crate::shared::snapshot::codec::encode_delta(base, next)
}

#[cfg(not(feature = "projection"))]
fn encode_patch(_base: &[u8], _next: &[u8]) -> Vec<u8> {
    Vec::new()
}

/// One screen's scene channel: shared snapshot encoding and per-view chunk streams.
pub struct SceneScreen {
    screen_id: u8,
    views: Vec<SceneView>,
    baseline: Vec<u8>,
    generations: Option<Generations>,
    resource: Option<Arc<ResourceState>>,
    cached_resource_chunks: usize,
    encoded: u32,
    superseded_updates: u32,
}

impl SceneScreen {
    pub fn new(screen_id: u8) -> Self {
        Self {
            screen_id,
            views: Vec::new(),
            baseline: Vec::new(),
            generations: None,
            resource: None,
            cached_resource_chunks: 0,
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
        !self.baseline.is_empty()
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
        self.views.len() != before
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
        if self.baseline.is_empty() {
            return None;
        }
        let mut items: Vec<Arc<SceneChunk>> = Vec::new();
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
                        items.extend(tile_resource_chunks(current, &changed));
                    }
                }
                _ => items.extend(full_resource_chunks(current)),
            }
        }
        let generations_changed = view.generations != Some(generations);
        let baseline_changed = view.baseline != self.baseline;
        if generations_changed || view.baseline.is_empty() {
            items.extend(snapshot_chunks(FrameKind::Baseline, &self.baseline));
        } else if baseline_changed {
            let delta = encode_patch(&view.baseline, &self.baseline);
            items.extend(snapshot_chunks(FrameKind::Patch, &delta));
        }
        if items.is_empty() {
            None
        } else {
            Some(SceneUpdate {
                chunks: items,
                baseline: Arc::new(self.baseline.clone()),
                generations,
            })
        }
    }

    fn activate(&mut self, index: usize, out: &mut Vec<SceneSend>) {
        if self.views[index].busy() {
            return;
        }
        let Some(update) = self.create_update(&self.views[index]) else {
            return;
        };
        self.views[index].queue_update(update, out);
    }

    /// Sends the latest full baseline and current image resources to one view.
    pub fn replay(&mut self, view: u32, _generations: Generations) -> Vec<SceneSend> {
        let mut out = Vec::new();
        if self.baseline.is_empty() {
            return out;
        }
        let Some(index) = self.views.iter().position(|v| v.id == view) else {
            return out;
        };
        self.views[index].baseline.clear();
        self.views[index].generations = None;
        self.views[index].resource = None;
        if self.views[index].busy() {
            self.views[index].dirty = true;
            return out;
        }
        self.activate(index, &mut out);
        out
    }

    #[cfg(feature = "projection")]
    pub fn update(
        &mut self,
        snapshot: &crate::shared::snapshot::FrameSnapshot,
        generations: Generations,
        pixels: Option<ScenePixels<'_>>,
        overrides: &crate::shared::snapshot::FrameOverrides,
    ) -> Vec<SceneSend> {
        use crate::shared::route::PageId;
        use crate::shared::snapshot::codec;

        let next = codec::encode_frame_overrides(snapshot, overrides);
        self.encoded = self.encoded.wrapping_add(1);
        self.baseline = next;
        self.generations = Some(generations);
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
        let ids: Vec<u32> = self.views.iter().map(|view| view.id).collect();
        for id in ids {
            let Some(index) = self.views.iter().position(|view| view.id == id) else {
                continue;
            };
            if self.views[index].busy() {
                if self.views[index].dirty {
                    self.views[index].superseded += 1;
                    self.superseded_updates = self.superseded_updates.wrapping_add(1);
                }
                self.views[index].dirty = true;
            } else {
                self.activate(index, &mut out);
            }
        }
        out
    }

    #[cfg(not(feature = "projection"))]
    pub fn update(
        &mut self,
        _snapshot: &crate::shared::snapshot::FrameSnapshot,
        _generations: Generations,
        _pixels: Option<ScenePixels<'_>>,
        _overrides: &crate::shared::snapshot::FrameOverrides,
    ) -> Vec<SceneSend> {
        Vec::new()
    }

    pub fn ack(&mut self, view: u32, seq: u16) -> Vec<SceneSend> {
        let mut out = Vec::new();
        let Some(index) = self.views.iter().position(|v| v.id == view) else {
            return out;
        };
        if !self.views[index].ack(seq, &mut out) {
            return out;
        }
        if !self.views[index].busy() && self.views[index].dirty {
            self.views[index].dirty = false;
            self.activate(index, &mut out);
        }
        out
    }

    pub fn timeout(&mut self, view: u32, seq: u16) -> Vec<SceneSend> {
        let mut out = Vec::new();
        if let Some(existing) = self.views.iter_mut().find(|v| v.id == view) {
            existing.timeout(seq, &mut out);
        }
        out
    }
}
