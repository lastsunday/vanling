//! Lazy offscreen frame target for logical screens with no active panel sink. The buffer is
//! allocated on the first rasterisation and only exists while a consumer asks for pixels.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::any::Any;

use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::surface::{
    FrameDamage, RgbLight, ScreenContext, ScreenPainter, ScreenSurface, ScreenTarget,
};
use iot_core::light::{Rgb, rgb565};
use iot_core::ui::panel::{PANEL_COLUMNS, PANEL_ROWS};

pub(super) struct OffscreenSurface {
    instance: u8,
    frame: Vec<u8>,
    color: Rgb,
    dirty: bool,
    damage: FrameDamage,
}

impl OffscreenSurface {
    pub(super) const fn new(instance: u8) -> Self {
        Self {
            instance,
            frame: Vec::new(),
            color: Rgb(0, 0, 0),
            dirty: true,
            damage: FrameDamage::NONE,
        }
    }

    /// Forgets the frame contents, so the next raster starts from a fresh fill.
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Drops the frame buffer, so an offscreen target costs no heap between consumers.
    pub(super) fn release(&mut self) {
        self.frame = Vec::new();
        self.dirty = true;
    }

    #[cfg(test)]
    pub(super) fn allocated(&self) -> bool {
        !self.frame.is_empty()
    }

    fn fill(&mut self, color: Rgb) {
        let rgb565 = rgb565(color);
        let (hi, lo) = ((rgb565 >> 8) as u8, rgb565 as u8);
        let pair = [hi, lo, hi, lo];
        let (blocks, rest) = self.frame.as_chunks_mut::<4>();
        for block in blocks {
            block.copy_from_slice(&pair);
        }
        for pixel in rest.as_chunks_mut::<2>().0 {
            pixel.copy_from_slice(&pair[..2]);
        }
    }
}

impl RgbLight for OffscreenSurface {
    fn set_rgb(&mut self, color: Rgb) -> bool {
        if self.color != color || self.frame.is_empty() {
            self.color = color;
            self.dirty = true;
        }
        true
    }
}

impl ScreenSurface for OffscreenSurface {
    fn repaint_step(&self) -> u8 {
        0
    }

    fn repaint(
        &mut self,
        painter: &mut dyn ScreenPainter,
        snapshot: &dyn Any,
        force: bool,
    ) -> bool {
        if !force && !self.dirty {
            return false;
        }
        let keep = !self.dirty && !self.frame.is_empty() && painter.keeps_frame(snapshot);
        self.dirty = false;
        if !keep {
            painter.reset();
        }
        let bytes = PANEL_COLUMNS * PANEL_ROWS * 2;
        if self.frame.len() != bytes {
            self.frame = vec![0u8; bytes];
        }
        if !keep {
            let color = self.color;
            self.fill(color);
        }
        painter.paint(
            ScreenTarget {
                screen_id: self.instance,
                frame: &mut self.frame,
                width: PANEL_COLUMNS,
                height: PANEL_ROWS,
                ground: Some(self.color),
            },
            ScreenContext::offscreen(self.instance),
            snapshot,
        );
        self.damage = painter.damage();
        true
    }
}

impl iot_core::drivers::camera::CameraTarget for OffscreenSurface {
    fn paint_camera(
        &mut self,
        _now_ms: u64,
        _period_ms: u32,
        _painter: &mut dyn ScreenPainter,
        _snapshot: &dyn Any,
    ) -> bool {
        false
    }

    fn attach_camera(&mut self, _camera: Box<dyn FrameSource + Send>) {}

    fn release_camera(&mut self) {}
}
