//! Shape 4 (`remote-scene`, `/ws/scene`): shared snapshot baseline/delta chunks, real image
//! resources and per-view ACK windows.
//!
//! The device encodes the same [`FrameSnapshot`] the native renderer paints from; the browser
//! WASM module decodes it with the shared codec and rasterises it with the shared UI framework.
//! Each view has its own bounded single-in-flight chunk stream and ACK window.
#![cfg_attr(not(feature = "localpage"), allow(dead_code))]

use alloc::sync::Arc;
use alloc::vec::Vec;

use iot_core::remote::{FrameKind, Generations};

use super::ScenePixels;
use super::wire::CAP_SCENE;

/// Snapshot bytes per transport chunk.
pub const SCENE_CHUNK_BYTES: usize = 1024;
/// Resource bytes per transport chunk.
pub const SCENE_RESOURCE_CHUNK_BYTES: usize = 4096;
/// Snapshot chunk header: `[index u16][count u16]`.
pub const SNAPSHOT_CHUNK_HEADER_BYTES: usize = 4;
/// Resource chunk header: `[hash u32][kind u8][width u16][height u16][index u16][count u16]`.
pub const RESOURCE_CHUNK_HEADER_BYTES: usize = 13;
/// Resource kind byte for packed RGB565 image content.
pub const RESOURCE_KIND_RGB565: u8 = 2;
/// The fixed resource slot a live camera frame occupies in the shared renderer.
pub const CAMERA_FRAME_RESOURCE: u32 = iot_core::drivers::camera::CAMERA_FRAME_RESOURCE;

/// What the device advertises for `/ws/scene`: the shared snapshot renderer, v2.
pub const DEVICE_CAPS: u32 = CAP_SCENE;

/// One encoded chunk waiting for its view-specific sequence number and header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneChunk {
    pub kind: FrameKind,
    pub payload: Arc<Vec<u8>>,
    /// Content digest and the final chunk position for a resource update.
    pub resource_digest: Option<u32>,
    pub resource_last: bool,
}

type Update = Arc<Vec<Arc<SceneChunk>>>;
pub type SceneSend = (u32, u16, Arc<SceneChunk>);

struct SceneView {
    id: u32,
    caps: u32,
    generations: Option<Generations>,
    active: Option<Update>,
    chunk: usize,
    inflight: Option<u16>,
    pending: Option<Update>,
    next_seq: u16,
    acked: u32,
    superseded: u32,
    timed_out: u32,
    chunks_sent: u32,
    delivered_resource: Option<u32>,
}

impl SceneView {
    fn new(id: u32, caps: u32) -> Self {
        Self {
            id,
            caps,
            generations: None,
            active: None,
            chunk: 0,
            inflight: None,
            pending: None,
            next_seq: 1,
            acked: 0,
            superseded: 0,
            timed_out: 0,
            chunks_sent: 0,
            delivered_resource: None,
        }
    }

    fn next_seq(&mut self) -> u16 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        seq
    }

    fn busy(&self) -> bool {
        self.active.is_some() || self.pending.is_some() || self.inflight.is_some()
    }

    fn queue_update(&mut self, update: Update, out: &mut Vec<SceneSend>) {
        if self.inflight.is_some() || self.active.is_some() {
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
        out.push((self.id, seq, chunk));
    }

    fn ack(&mut self, seq: u16, out: &mut Vec<SceneSend>) -> bool {
        if self.inflight != Some(seq) {
            return false;
        }
        self.inflight = None;
        self.acked += 1;
        if let Some(digest) = self
            .active
            .as_ref()
            .and_then(|active| active.get(self.chunk))
            .filter(|chunk| chunk.resource_last)
            .and_then(|chunk| chunk.resource_digest)
        {
            self.delivered_resource = Some(digest);
        }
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

fn snapshot_chunks(kind: FrameKind, bytes: &[u8]) -> Update {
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
        }));
    }
    Arc::new(chunks)
}

fn digest(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for byte in bytes {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn resource_chunks(pixels: ScenePixels<'_>) -> Option<(u32, Update)> {
    let width = u16::try_from(pixels.width).ok()?;
    let height = u16::try_from(pixels.height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let needed = usize::from(width)
        .checked_mul(usize::from(height))?
        .checked_mul(2)?;
    let bytes = pixels.pixels.get(..needed)?;
    let digest = digest(bytes);
    let (count, limit) = split_chunks(bytes, SCENE_RESOURCE_CHUNK_BYTES);
    let mut chunks = Vec::with_capacity(count);
    for index in 0..count {
        let start = index * limit;
        let end = (start + limit).min(bytes.len());
        let mut payload = Vec::with_capacity(RESOURCE_CHUNK_HEADER_BYTES + (end - start));
        payload.extend_from_slice(&CAMERA_FRAME_RESOURCE.to_le_bytes());
        payload.push(RESOURCE_KIND_RGB565);
        payload.extend_from_slice(&width.to_le_bytes());
        payload.extend_from_slice(&height.to_le_bytes());
        payload.extend_from_slice(&(index as u16).to_le_bytes());
        payload.extend_from_slice(&(count as u16).to_le_bytes());
        payload.extend_from_slice(&bytes[start..end]);
        chunks.push(Arc::new(SceneChunk {
            kind: FrameKind::Resource,
            payload: Arc::new(payload),
            resource_digest: Some(digest),
            resource_last: index + 1 == count,
        }));
    }
    Some((digest, Arc::new(chunks)))
}

/// One screen's scene channel: shared snapshot encoding and per-view chunk streams.
pub struct SceneScreen {
    screen_id: u8,
    views: Vec<SceneView>,
    baseline: Vec<u8>,
    generations: Option<Generations>,
    resource_digest: Option<u32>,
    resource_chunks: Update,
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
            resource_digest: None,
            resource_chunks: Arc::new(Vec::new()),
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
        self.resource_chunks.len()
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
        self.resource_chunks
            .iter()
            .map(|chunk| chunk.payload.len())
            .sum()
    }

    /// Sends the latest full baseline (and current image resources) to one view.
    pub fn replay(&mut self, view: u32, generations: Generations) -> Vec<SceneSend> {
        let mut out = Vec::new();
        if self.baseline.is_empty() {
            return out;
        }
        let Some(existing) = self.views.iter_mut().find(|v| v.id == view) else {
            return out;
        };
        existing.generations = Some(generations);
        let mut items: Vec<Arc<SceneChunk>> = Vec::new();
        if self.resource_digest.is_some() && existing.delivered_resource != self.resource_digest {
            items.extend(self.resource_chunks.iter().cloned());
        }
        items.extend(
            snapshot_chunks(FrameKind::Baseline, &self.baseline)
                .iter()
                .cloned(),
        );
        existing.queue_update(Arc::new(items), &mut out);
        out
    }

    #[cfg(feature = "localpage")]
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
        let delta = if self.generations == Some(generations) && !self.baseline.is_empty() {
            Some(Arc::new(codec::encode_delta(&self.baseline, &next)))
        } else {
            None
        };
        if snapshot.page == PageId::Camera
            && let Some((digest, chunks)) = pixels.and_then(resource_chunks)
            && self.resource_digest != Some(digest)
        {
            self.resource_digest = Some(digest);
            self.resource_chunks = chunks;
            self.encoded = self.encoded.wrapping_add(1);
        }
        self.baseline = next;
        self.generations = Some(generations);
        let baseline_chunks = snapshot_chunks(FrameKind::Baseline, &self.baseline);
        let delta_chunks = delta.map(|delta| snapshot_chunks(FrameKind::Patch, &delta));
        let mut out = Vec::new();
        for view in &mut self.views {
            let full =
                view.busy() || view.generations != Some(generations) || delta_chunks.is_none();
            let mut items: Vec<Arc<SceneChunk>> = Vec::new();
            if self.resource_digest.is_some() && view.delivered_resource != self.resource_digest {
                items.extend(self.resource_chunks.iter().cloned());
            }
            items.extend(if full {
                baseline_chunks.iter().cloned()
            } else {
                delta_chunks.as_ref().unwrap().iter().cloned()
            });
            view.generations = Some(generations);
            view.queue_update(Arc::new(items), &mut out);
        }
        out
    }

    #[cfg(not(feature = "localpage"))]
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
        if let Some(existing) = self.views.iter_mut().find(|v| v.id == view) {
            existing.ack(seq, &mut out);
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
