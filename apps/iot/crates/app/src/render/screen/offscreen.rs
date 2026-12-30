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
use iot_core::stats::windowed_rate;
use iot_core::ui::panel::{PANEL_COLUMNS, PANEL_ROWS};

const FPS_WINDOW_MS: u32 = 500;

pub(super) struct OffscreenSurface {
    instance: u8,
    frame: Vec<u8>,
    color: Rgb,
    dirty: bool,
    damage: FrameDamage,
    fps: u8,
    fps_frames: u32,
    fps_anchor_ms: Option<u32>,
    fps_pending: bool,
}

impl OffscreenSurface {
    pub(super) const fn new(instance: u8) -> Self {
        Self {
            instance,
            frame: Vec::new(),
            color: Rgb(0, 0, 0),
            dirty: true,
            damage: FrameDamage::NONE,
            fps: 0,
            fps_frames: 0,
            fps_anchor_ms: None,
            fps_pending: false,
        }
    }

    /// Forgets the frame contents, so the next raster starts from a fresh fill.
    pub(super) fn invalidate(&mut self) {
        self.dirty = true;
        self.reset_fps();
    }

    /// Drops the frame buffer, so an offscreen target costs no heap between consumers.
    pub(super) fn release(&mut self) {
        self.frame = Vec::new();
        self.dirty = true;
        self.reset_fps();
    }

    pub(super) fn fps(&self) -> u8 {
        self.fps
    }

    pub(super) fn driving(&self) -> bool {
        self.fps_anchor_ms.is_some() || self.fps != 0 || self.fps_pending
    }

    pub(super) fn fps_pending(&self) -> bool {
        self.fps_pending
    }

    /// Drops the rate window while another lane owns the output.
    pub(super) fn pause_fps(&mut self) {
        self.reset_fps();
    }

    pub(super) fn advance_fps(&mut self, now_ms: u32) -> bool {
        let Some(anchor) = self.fps_anchor_ms else {
            return false;
        };
        let elapsed = now_ms.wrapping_sub(anchor);
        if elapsed < FPS_WINDOW_MS {
            return false;
        }
        let next = windowed_rate(self.fps_frames, u64::from(elapsed));
        self.fps_frames = 0;
        self.fps_anchor_ms = (next != 0).then_some(now_ms);
        if next == self.fps {
            return false;
        }
        self.fps = next;
        self.fps_pending = true;
        true
    }

    fn record_frame(&mut self, now_ms: u32) {
        self.advance_fps(now_ms);
        if self.fps_anchor_ms.is_none() {
            self.fps_anchor_ms = Some(now_ms);
            self.fps_frames = 0;
        }
        self.fps_frames = self.fps_frames.saturating_add(1);
    }

    fn reset_fps(&mut self) {
        self.fps = 0;
        self.fps_frames = 0;
        self.fps_anchor_ms = None;
        self.fps_pending = false;
    }

    pub(super) fn repaint_at(
        &mut self,
        painter: &mut dyn ScreenPainter,
        snapshot: &dyn Any,
        force: bool,
        now_ms: u32,
        count_frame: bool,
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
        if count_frame {
            self.record_frame(now_ms);
        }
        self.fps_pending = false;
        let fps = self.fps;
        painter.paint(
            ScreenTarget {
                screen_id: self.instance,
                frame: &mut self.frame,
                width: PANEL_COLUMNS,
                height: PANEL_ROWS,
                band_top: 0,
                ground: Some(self.color),
                camera: None,
            },
            ScreenContext::offscreen(self.instance, fps),
            snapshot,
        );
        self.damage = painter.damage();
        true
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
        self.repaint_at(painter, snapshot, force, 0, false)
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
