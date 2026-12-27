//! Shared snapshot rasterisation and the browser-hosted WASM bridge.
//!
//! The same [`Canvas`], font table, colour packing and clipping code runs natively on the
//! device and inside the WASM module; the browser only copies the final RGBA buffer.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::camera::CAMERA_FRAME_RESOURCE;
use crate::drivers::surface::FrameDamage;
use crate::shared::pages::registry;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::surface::Panel;
use crate::shared::ui::foundation::theme::Theme;
use crate::ui::canvas::Canvas;
use crate::ui::{PaintScreen, Presentation, Rect, semantic::SemanticTree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceImageKind {
    Rgb565,
    Rgb888,
}

pub struct ResourceImage {
    pub kind: ResourceImageKind,
    pub width: u16,
    pub height: u16,
    pub bytes: Vec<u8>,
}

impl ResourceImage {
    /// Patches one bounded RGB565 tile into a full-frame resource. Geometry and payload length
    /// must match exactly so a partial update never leaves the image half-written.
    pub fn patch_rgb565_tile(&mut self, x: u16, y: u16, w: u16, h: u16, bytes: &[u8]) -> bool {
        if self.kind != ResourceImageKind::Rgb565 || w == 0 || h == 0 {
            return false;
        }
        let (width, height) = (usize::from(self.width), usize::from(self.height));
        let (x, y, w, h) = (
            usize::from(x),
            usize::from(y),
            usize::from(w),
            usize::from(h),
        );
        let Some(end_x) = x.checked_add(w) else {
            return false;
        };
        let Some(end_y) = y.checked_add(h) else {
            return false;
        };
        let Some(expected) = w.checked_mul(h).and_then(|pixels| pixels.checked_mul(2)) else {
            return false;
        };
        if end_x > width
            || end_y > height
            || bytes.len() != expected
            || self.bytes.len() < width * height * 2
        {
            return false;
        }
        let stride = width * 2;
        let row_bytes = w * 2;
        for row in 0..h {
            let src = row * row_bytes;
            let dst = (y + row) * stride + x * 2;
            self.bytes[dst..dst + row_bytes].copy_from_slice(&bytes[src..src + row_bytes]);
        }
        true
    }
}

#[cfg(target_arch = "wasm32")]
fn image_stride(kind: ResourceImageKind, width: u16, height: u16) -> Option<usize> {
    let bytes = if kind == ResourceImageKind::Rgb565 {
        2
    } else {
        3
    };
    usize::from(width)
        .checked_mul(usize::from(height))?
        .checked_mul(bytes)
}

/// Renders one shared snapshot into a packed RGB565 frame buffer. Returns false when the
/// size or the snapshot's own buffer does not fit the target.
pub fn render_snapshot_rgb565(
    snapshot: &FrameSnapshot,
    resources: &BTreeMap<u32, ResourceImage>,
    width: usize,
    height: usize,
    frame: &mut [u8],
) -> bool {
    if width == 0 || height == 0 || frame.len() != width * height * 2 {
        return false;
    }
    let Ok(w) = u16::try_from(width) else {
        return false;
    };
    let Ok(h) = u16::try_from(height) else {
        return false;
    };
    let camera = snapshot.page == PageId::Camera;
    let ground = snapshot
        .ground
        .or_else(|| registry::ground(snapshot.page))
        .unwrap_or_else(|| Theme::of(snapshot.theme).ground.rgb888());
    if camera {
        {
            let mut canvas = Canvas::new(frame, width, height, None);
            if let Some(image) = resources.get(&CAMERA_FRAME_RESOURCE) {
                match image.kind {
                    ResourceImageKind::Rgb565 => canvas.blit_rgb565(
                        Rect::new(0, 0, width as i32, height as i32),
                        &image.bytes,
                        image.width as usize,
                        image.height as usize,
                    ),
                    ResourceImageKind::Rgb888 => canvas.blit_rgb888(
                        Rect::new(0, 0, width as i32, height as i32),
                        &image.bytes,
                        image.width as usize,
                        image.height as usize,
                    ),
                }
            } else {
                canvas.set_color(Some(crate::ui::color::Color::rgb(0, 0, 0)));
                canvas.fill_rect(Rect::new(0, 0, width as i32, height as i32));
            }
        }
        let screen = PaintScreen {
            instance: 0,
            fps: snapshot.fps,
            debug: snapshot.debug,
            spl_offset_db: 0,
            probe: None,
            theme: snapshot.theme,
        };
        let canvas = Canvas::new(frame, width, height, None);
        let mut panel = Panel::with_presentation(canvas, screen, Presentation::physical(w, h));
        panel.declare(snapshot, |snap, ui| {
            crate::shared::pages::camera::CameraPage::view_frame(snap, ui, snap.camera)
        });
    } else {
        let mut canvas = Canvas::new(frame, width, height, Some(ground));
        canvas.clear(FrameDamage::FULL);
        let screen = PaintScreen {
            instance: 0,
            fps: snapshot.fps,
            debug: snapshot.debug,
            spl_offset_db: 0,
            probe: None,
            theme: snapshot.theme,
        };
        let mut panel = Panel::with_presentation(canvas, screen, Presentation::physical(w, h));
        panel.declare(snapshot, |snap, ui| registry::view(snap.page, snap, ui));
    }
    true
}

/// Converts an RGB565 frame into tightly packed RGBA8888 for `ImageData`.
pub fn rgb565_to_rgba(frame: &[u8], out: &mut [u8]) -> bool {
    let pixels = frame.len() / 2;
    if out.len() < pixels * 4 {
        return false;
    }
    for (chunk, pixel) in frame
        .as_chunks::<2>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0)
    {
        let packed = u16::from_be_bytes(*chunk);
        let r = ((packed >> 11) & 0x1f) as u8;
        let g = ((packed >> 5) & 0x3f) as u8;
        let b = (packed & 0x1f) as u8;
        pixel[0] = (r << 3) | (r >> 2);
        pixel[1] = (g << 2) | (g >> 4);
        pixel[2] = (b << 3) | (b >> 2);
        pixel[3] = 0xff;
    }
    true
}

pub fn render_snapshot_rgba(
    snapshot: &FrameSnapshot,
    resources: &BTreeMap<u32, ResourceImage>,
    width: usize,
    height: usize,
    out: &mut [u8],
) -> bool {
    let mut frame = vec![0u8; width * height * 2];
    if !render_snapshot_rgb565(snapshot, resources, width, height, &mut frame) {
        return false;
    }
    rgb565_to_rgba(&frame, out)
}

/// Semantic node geometry helper retained for callers that inspect the tree; the device
/// remains the layout and hit authority.
pub fn semantic_json(tree: &SemanticTree) -> Vec<u8> {
    let mut out = Vec::new();
    for node in &tree.nodes {
        out.extend_from_slice(&node.rect.x.to_le_bytes());
        out.extend_from_slice(&node.rect.y.to_le_bytes());
        out.extend_from_slice(&node.rect.w.to_le_bytes());
        out.extend_from_slice(&node.rect.h.to_le_bytes());
        out.push(node.role as u8);
        out.extend_from_slice(&node.tag.to_le_bytes());
    }
    out
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use crate::shared::snapshot::codec::{self, SnapshotArena};
    use alloc::boxed::Box;
    use core::sync::atomic::{AtomicU32, Ordering};

    pub struct Renderer {
        baseline: Vec<u8>,
        snapshot: Option<FrameSnapshot>,
        arena: SnapshotArena,
        resources: BTreeMap<u32, ResourceImage>,
        width: usize,
        height: usize,
        frame: Vec<u8>,
        rgba: Vec<u8>,
    }

    impl Renderer {
        fn new(width: u16, height: u16) -> Self {
            let (w, h) = (usize::from(width).max(1), usize::from(height).max(1));
            Self {
                baseline: Vec::new(),
                snapshot: None,
                arena: SnapshotArena::default(),
                resources: BTreeMap::new(),
                width: w,
                height: h,
                frame: vec![0u8; w * h * 2],
                rgba: vec![0u8; w * h * 4],
            }
        }

        fn apply(&mut self, bytes: &[u8]) -> bool {
            let Some((next, snapshot)) =
                codec::decode_update(&self.baseline, bytes, &mut self.arena)
            else {
                return false;
            };
            self.baseline = next;
            if snapshot.screen_width != 0 && snapshot.screen_height != 0 {
                self.width = usize::from(snapshot.screen_width);
                self.height = usize::from(snapshot.screen_height);
            }
            self.snapshot = Some(snapshot);
            true
        }

        fn resource(&mut self, hash: u32, kind: u8, width: u16, height: u16, bytes: &[u8]) -> bool {
            let image_kind = match kind {
                2 => ResourceImageKind::Rgb565,
                3 => ResourceImageKind::Rgb888,
                _ => return false,
            };
            let Some(expected) = image_stride(image_kind, width, height) else {
                return false;
            };
            if usize::from(width) == 0 || usize::from(height) == 0 || bytes.len() < expected {
                return false;
            }
            self.resources.insert(
                hash,
                ResourceImage {
                    kind: image_kind,
                    width,
                    height,
                    bytes: bytes[..expected].to_vec(),
                },
            );
            true
        }

        fn resource_tile(
            &mut self,
            hash: u32,
            width: u16,
            height: u16,
            x: u16,
            y: u16,
            w: u16,
            h: u16,
            bytes: &[u8],
        ) -> bool {
            let Some(image) = self.resources.get_mut(&hash) else {
                return false;
            };
            if image.width != width || image.height != height {
                return false;
            }
            image.patch_rgb565_tile(x, y, w, h, bytes)
        }

        fn render(&mut self) -> bool {
            let Some(snapshot) = self.snapshot.as_ref() else {
                return false;
            };
            let frame_len = self.width * self.height * 2;
            if self.frame.len() != frame_len {
                self.frame = vec![0u8; frame_len];
            }
            if self.rgba.len() != frame_len * 2 {
                self.rgba = vec![0u8; frame_len * 2];
            }
            if !render_snapshot_rgb565(
                snapshot,
                &self.resources,
                self.width,
                self.height,
                &mut self.frame,
            ) {
                return false;
            }
            rgb565_to_rgba(&self.frame, &mut self.rgba)
        }
    }

    static LAST_WIDTH: AtomicU32 = AtomicU32::new(0);
    static LAST_HEIGHT: AtomicU32 = AtomicU32::new(0);

    #[unsafe(no_mangle)]
    pub extern "C" fn scene_new(width: u16, height: u16) -> *mut Renderer {
        Box::into_raw(Box::new(Renderer::new(width, height)))
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn scene_free(renderer: *mut Renderer) {
        if !renderer.is_null() {
            drop(unsafe { Box::from_raw(renderer) });
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn scene_apply(
        renderer: *mut Renderer,
        bytes: *const u8,
        len: usize,
    ) -> bool {
        if renderer.is_null() || (bytes.is_null() && len > 0) {
            return false;
        }
        let renderer = unsafe { &mut *renderer };
        let data = unsafe { core::slice::from_raw_parts(bytes, len) };
        renderer.apply(data)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn scene_resource(
        renderer: *mut Renderer,
        hash: u32,
        kind: u8,
        width: u16,
        height: u16,
        bytes: *const u8,
        len: usize,
    ) -> bool {
        if renderer.is_null() || (bytes.is_null() && len > 0) {
            return false;
        }
        let renderer = unsafe { &mut *renderer };
        let data = unsafe { core::slice::from_raw_parts(bytes, len) };
        renderer.resource(hash, kind, width, height, data)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn scene_resource_tile(
        renderer: *mut Renderer,
        hash: u32,
        width: u16,
        height: u16,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
        bytes: *const u8,
        len: usize,
    ) -> bool {
        if renderer.is_null() || (bytes.is_null() && len > 0) {
            return false;
        }
        let renderer = unsafe { &mut *renderer };
        let data = unsafe { core::slice::from_raw_parts(bytes, len) };
        renderer.resource_tile(hash, width, height, x, y, w, h, data)
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn scene_render(renderer: *mut Renderer) -> *const u8 {
        if renderer.is_null() {
            return core::ptr::null();
        }
        let renderer = unsafe { &mut *renderer };
        if !renderer.render() {
            return core::ptr::null();
        }
        LAST_WIDTH.store(renderer.width as u32, Ordering::Relaxed);
        LAST_HEIGHT.store(renderer.height as u32, Ordering::Relaxed);
        renderer.rgba.as_ptr()
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn scene_pixel_width() -> u32 {
        LAST_WIDTH.load(Ordering::Relaxed)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn scene_pixel_height() -> u32 {
        LAST_HEIGHT.load(Ordering::Relaxed)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn scene_alloc(len: usize) -> *mut u8 {
        let mut bytes = vec![0u8; len];
        let ptr = bytes.as_mut_ptr();
        core::mem::forget(bytes);
        ptr
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn scene_dealloc(ptr: *mut u8, len: usize) {
        if !ptr.is_null() {
            drop(unsafe { Vec::from_raw_parts(ptr, len, len) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgb;
    use crate::drivers::camera::{CameraCounters, CameraSnapshot, WindowGeometry};
    use crate::shared::i18n::Lang;
    use crate::shared::route::PageId;
    use crate::shared::snapshot::codec::encode_frame;
    use crate::ui::ThemeId;
    use alloc::vec;
    use alloc::vec::Vec;

    struct ParityScene {
        width: u16,
        height: u16,
        update: Vec<u8>,
        resource: Option<(u32, u8, u16, u16, Vec<u8>)>,
    }

    fn parity_scenes() -> Vec<ParityScene> {
        let mut scenes = Vec::new();
        let mut push = |mut snapshot: FrameSnapshot,
                        resource: Option<(u32, u8, u16, u16, Vec<u8>)>| {
            snapshot.screen_width = 320;
            snapshot.screen_height = 240;
            scenes.push(ParityScene {
                width: 320,
                height: 240,
                update: encode_frame(&snapshot),
                resource,
            });
        };

        let mut menu = FrameSnapshot {
            page: PageId::Menu,
            lang: Lang::ZhHans,
            ..FrameSnapshot::default()
        };
        menu.actions = 7;
        menu.uptime_secs = 123;
        menu.fps = 42;
        menu.debug = true;
        push(menu, None);

        let mut system = FrameSnapshot {
            page: PageId::System,
            lang: Lang::En,
            theme: ThemeId::Light,
            ground: Some(Rgb(10, 20, 30)),
            ..FrameSnapshot::default()
        };
        system.device.chip = "esp32s3";
        system.device.firmware = "1.2.3";
        system.clock_mhz = 240;
        system.pages.system_page.focused = true;
        push(system, None);

        let mut widgets = FrameSnapshot {
            page: PageId::Widgets,
            lang: Lang::En,
            ..FrameSnapshot::default()
        };
        widgets.pages.widgets.slider = 180;
        widgets.pages.widgets.switch = true;
        widgets.pages.widgets.check = true;
        widgets.pages.widgets.marquee = true;
        widgets.pages.widgets.marquee_offset = 12;
        widgets.pages.widgets.text.octets[..5].copy_from_slice(b"hello");
        widgets.pages.widgets.text.len = 5;
        widgets.pages.widgets.text.cursor = 5;
        push(widgets, None);

        let mut camera = FrameSnapshot {
            page: PageId::Camera,
            lang: Lang::En,
            ground: Some(Rgb(0, 0, 0)),
            camera: CameraSnapshot {
                counters: CameraCounters {
                    frames: 42,
                    repeated: 1,
                    restarts: 2,
                    finished: 43,
                },
                geometry: Some(WindowGeometry {
                    out_width: 320,
                    out_height: 240,
                    win_width: 640,
                    win_height: 480,
                    row_start: 0,
                    col_start: 0,
                    subsample: 0x11,
                    scalar: 0,
                    sub_bins: [0; 8],
                    crop_enabled: false,
                }),
                starting: false,
                fault: None,
            },
            ..FrameSnapshot::default()
        };
        camera.lights[0].mode = 2;
        camera.fps = 37;
        camera.debug = true;
        let rgb565: Vec<u8> = (0..320 * 240u32)
            .flat_map(|index| {
                let r = (index % 32) as u16;
                let g = ((index / 320) % 64) as u16;
                let b = ((index / 17) % 32) as u16;
                (((r << 11) | (g << 5) | b) as u16).to_be_bytes()
            })
            .collect();
        push(camera, Some((CAMERA_FRAME_RESOURCE, 2, 320, 240, rgb565)));

        let mut camera_big = FrameSnapshot {
            page: PageId::Camera,
            lang: Lang::ZhHans,
            ground: Some(Rgb(0, 0, 0)),
            camera: CameraSnapshot::STARTING,
            ..FrameSnapshot::default()
        };
        camera_big.lights[0].mode = 1;
        let rgb888: Vec<u8> = (0..320 * 240u32)
            .flat_map(|index| [(index % 251) as u8, ((index * 3) % 251) as u8, 200])
            .collect();
        push(
            camera_big,
            Some((CAMERA_FRAME_RESOURCE, 3, 320, 240, rgb888)),
        );

        scenes
    }

    fn encode_fixture(scenes: &[ParityScene], outputs: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(scenes.len() as u32).to_le_bytes());
        for (scene, rgba) in scenes.iter().zip(outputs) {
            out.extend_from_slice(&scene.width.to_le_bytes());
            out.extend_from_slice(&scene.height.to_le_bytes());
            out.extend_from_slice(&(scene.update.len() as u32).to_le_bytes());
            out.extend_from_slice(&scene.update);
            match &scene.resource {
                Some((hash, kind, width, height, bytes)) => {
                    out.push(1);
                    out.extend_from_slice(&hash.to_le_bytes());
                    out.push(*kind);
                    out.extend_from_slice(&width.to_le_bytes());
                    out.extend_from_slice(&height.to_le_bytes());
                    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                    out.extend_from_slice(bytes);
                }
                None => out.push(0),
            }
            out.extend_from_slice(&(rgba.len() as u32).to_le_bytes());
            out.extend_from_slice(rgba);
        }
        out
    }

    #[test]
    fn scene_parity_fixture_matches_native_render() {
        let scenes = parity_scenes();
        let mut outputs = Vec::new();
        for scene in &scenes {
            let mut resources = BTreeMap::new();
            if let Some((hash, kind, width, height, bytes)) = &scene.resource {
                resources.insert(
                    *hash,
                    ResourceImage {
                        kind: if *kind == 2 {
                            ResourceImageKind::Rgb565
                        } else {
                            ResourceImageKind::Rgb888
                        },
                        width: *width,
                        height: *height,
                        bytes: bytes.clone(),
                    },
                );
            }
            let mut arena = crate::shared::snapshot::codec::SnapshotArena::default();
            let decoded = crate::shared::snapshot::codec::decode_frame(&scene.update, &mut arena)
                .expect("fixture snapshot decodes");
            let mut rgba = vec![0u8; usize::from(scene.width) * usize::from(scene.height) * 4];
            assert!(render_snapshot_rgba(
                &decoded,
                &resources,
                usize::from(scene.width),
                usize::from(scene.height),
                &mut rgba
            ));
            let mut again = vec![0u8; rgba.len()];
            assert!(render_snapshot_rgba(
                &decoded,
                &resources,
                usize::from(scene.width),
                usize::from(scene.height),
                &mut again
            ));
            assert_eq!(rgba, again, "native rendering is deterministic");
            outputs.push(rgba);
        }
        if let Some(path) = std::env::var_os("IOT_PARITY_OUT") {
            std::fs::write(path, encode_fixture(&scenes, &outputs)).expect("write parity fixture");
        }
    }

    #[test]
    fn resource_tile_patch_updates_only_inside_its_bounds() {
        let mut image = ResourceImage {
            kind: ResourceImageKind::Rgb565,
            width: 4,
            height: 4,
            bytes: vec![0u8; 4 * 4 * 2],
        };
        let tile = [1u8, 2, 3, 4, 5, 6, 7, 8];
        assert!(image.patch_rgb565_tile(1, 2, 2, 2, &tile));
        assert_eq!(
            &image.bytes[(2 * 4 + 1) * 2..(2 * 4 + 1) * 2 + 4],
            &[1, 2, 3, 4]
        );
        assert_eq!(
            &image.bytes[(3 * 4 + 1) * 2..(3 * 4 + 1) * 2 + 4],
            &[5, 6, 7, 8]
        );
        assert_eq!(image.bytes[0..2], [0, 0]);
        assert!(!image.patch_rgb565_tile(3, 2, 2, 2, &tile), "out of bounds");
        assert!(
            !image.patch_rgb565_tile(0, 0, 2, 2, &tile[..6]),
            "short tile"
        );
        image.kind = ResourceImageKind::Rgb888;
        assert!(!image.patch_rgb565_tile(0, 0, 2, 2, &tile), "wrong format");
    }
}
