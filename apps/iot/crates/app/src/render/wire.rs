//! Composition: one renderer per wired surface, and the slot roles the state layer addresses
//! them by. Both come from this one pass, so a renderer can never outnumber its consumers.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::render::RemoteSink;
use crate::render::{LampRenderer, RenderSet, Renderer, screen};
use crate::shared::model::{MAX_LIGHTS, SurfaceRole};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::surface::WiredSurface;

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
    for (instance, surface) in surfaces.into_iter().enumerate() {
        let instance = instance as u8;
        let renderer: Option<Box<dyn Renderer>> = match surface {
            WiredSurface::Screen(surface) => screen::build(instance, surface, &mut camera, remote),
            WiredSurface::Lamp(light) => Some(Box::new(LampRenderer::new(instance, light))),
        };
        if let Some(renderer) = renderer {
            renderers.register(renderer, 0);
        }
    }
    if camera.is_some() {
        log::info!("[CAM] no surface has a frame buffer, dropping the camera");
        drop(camera);
    }
    (renderers, roles)
}
