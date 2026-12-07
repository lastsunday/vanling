//! Composition: one renderer per wired surface, and the slot roles the state layer addresses
//! them by. Both come from this one pass, so a renderer can never outnumber its consumers.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::render::{LampRenderer, RenderSet, Renderer};
use crate::shared::model::{MAX_LIGHTS, SurfaceRole};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::surface::WiredSurface;

/// Turns each board surface into the renderer that draws on it.
pub fn wire(
    surfaces: Vec<WiredSurface>,
    camera: Option<Box<dyn FrameSource + Send>>,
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
            WiredSurface::Screen(surface) => {
                crate::render::screen::build(instance, surface, &mut camera)
            }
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
