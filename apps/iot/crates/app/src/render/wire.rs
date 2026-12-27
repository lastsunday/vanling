//! Composition: one renderer per wired surface, and the slot roles the state layer addresses
//! them by. Both come from this one pass, so a renderer can never outnumber its consumers.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::render::RemoteSink;
use crate::render::{LampRenderer, RenderSet, Renderer};
use crate::shared::model::{MAX_LIGHTS, SurfaceRole};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::surface::{ScreenSurface, WiredSurface};

/// Turns each board surface into the renderer that draws on it.
/// Kept out of line with the renderer construction so its temporary frames stay off the
/// coordinator task's stack.
#[inline(never)]
pub fn wire(
    surfaces: Vec<WiredSurface>,
    camera: Option<Box<dyn FrameSource + Send>>,
    remote: &'static dyn RemoteSink,
) -> (RenderSet, [SurfaceRole; MAX_LIGHTS]) {
    let mut camera = camera;
    assert!(
        surfaces.len() <= MAX_LIGHTS,
        "more wired surfaces than consumers"
    );
    let mut roles = [SurfaceRole::Absent; MAX_LIGHTS];
    for (role, surface) in roles.iter_mut().zip(&surfaces) {
        *role = surface.role();
    }
    let mut renderers = RenderSet::new();
    let mut has_screen = false;
    for (instance, surface) in surfaces.into_iter().enumerate() {
        let instance = instance as u8;
        let renderer: Option<Box<dyn Renderer>> = match surface {
            WiredSurface::Screen(surface) => {
                let renderer = wire_screen(instance, surface, &mut camera, remote);
                has_screen |= renderer.is_some();
                renderer
            }
            WiredSurface::Lamp(light) => Some(Box::new(LampRenderer::new(instance, light))),
        };
        if let Some(renderer) = renderer {
            renderers.register(renderer, 0);
        }
    }
    if !has_screen {
        register_logical_screen(&mut renderers, remote);
    }
    if camera.is_some() {
        log::info!("[CAM] no surface has a frame buffer, dropping the camera");
        drop(camera);
    }
    (renderers, roles)
}

#[cfg(feature = "panel")]
fn wire_screen(
    instance: u8,
    surface: Box<dyn ScreenSurface>,
    camera: &mut Option<Box<dyn FrameSource + Send>>,
    remote: &'static dyn RemoteSink,
) -> Option<Box<dyn Renderer>> {
    crate::render::screen::build(instance, surface, camera, remote)
}

#[cfg(not(feature = "panel"))]
fn wire_screen(
    _instance: u8,
    _surface: Box<dyn ScreenSurface>,
    _camera: &mut Option<Box<dyn FrameSource + Send>>,
    _remote: &'static dyn RemoteSink,
) -> Option<Box<dyn Renderer>> {
    log::warn!("[IOT] physical panel output is not compiled in, dropping the screen surface");
    None
}

fn register_logical_screen(renderers: &mut RenderSet, remote: &'static dyn RemoteSink) {
    #[cfg(feature = "raster")]
    if let Some(renderer) = crate::render::screen::build_headless(0, remote) {
        renderers.register(renderer, 0);
    }
    #[cfg(all(feature = "projection", not(feature = "raster")))]
    if let Some(renderer) = crate::render::projection::build(0, remote) {
        renderers.register(renderer, 0);
    }
    #[cfg(not(feature = "projection"))]
    let _ = (renderers, remote);
}
