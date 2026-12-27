//! The page-less build's screen slot: a wired screen has no page to draw, so it is dropped.

use alloc::boxed::Box;

use crate::render::Renderer;
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::surface::ScreenSurface;

pub(crate) fn build(
    _instance: u8,
    _surface: Box<dyn ScreenSurface>,
    _camera: &mut Option<Box<dyn FrameSource + Send>>,
    _remote: &'static dyn crate::render::RemoteSink,
) -> Option<Box<dyn Renderer>> {
    log::warn!("[IOT] no page view in this build, dropping the screen surface");
    None
}
