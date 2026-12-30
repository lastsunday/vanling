//! The surfaces a board hands the render layer, split by what they can show.

use alloc::boxed::Box;
use core::any::Any;
use core::future::Future;
use core::pin::Pin;

use crate::color::Rgb;
use crate::drivers::camera::{CameraSnapshot, CameraTarget};
use crate::ui::Layout;

/// A raw camera picture handed to a painter beside the panel frame, for consumers that need
/// the sensor or browser source rather than the panel's scaled ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourcePixels<'a> {
    pub pixels: &'a [u8],
    pub width: usize,
    pub height: usize,
}

/// The frame a board hands to the product's painter: the bytes it owns, and the colour the
/// light already put under them. Nothing here names a page or a snapshot type.
pub struct ScreenTarget<'a> {
    /// Stable screen the buffer belongs to; physical panel is `0`.
    pub screen_id: u8,
    pub frame: &'a mut [u8],
    pub width: usize,
    pub height: usize,
    /// First screen row held by `frame`; `0` for a full-frame buffer.
    pub band_top: usize,
    /// The colour the light painted under the page, when the buffer still holds one.
    pub ground: Option<Rgb>,
    /// The camera picture before the page's ink, when this target paints the camera page.
    pub camera: Option<SourcePixels<'a>>,
}

/// A banded page frame's shape and ground, known before any strip is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenFrameInfo {
    pub screen_id: u8,
    pub width: usize,
    pub height: usize,
    /// Rows one strip holds; equal to `height` for a whole-frame surface.
    pub strip_rows: usize,
    pub ground: Option<Rgb>,
}

/// Which output path produced the frame rate the footer reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FpsSource {
    /// The local physical panel's shipped frames.
    #[default]
    Panel,
    /// A remote/headless logical-screen output path.
    Remote,
}

/// What the screen knows about itself when it asks for one frame.
#[derive(Clone, Copy)]
pub struct ScreenContext {
    pub instance: u8,
    pub fps: u8,
    pub fps_source: FpsSource,
    /// The codec's calibration, owned by the board that wired it.
    pub spl_offset_db: i16,
    /// Sampled while the paint path's deepest working set is live, when the board has one.
    pub stack_probe: Option<fn()>,
}

impl ScreenContext {
    /// A virtual screen has no panel metrics, codec calibration or board stack probe.
    pub const fn offscreen(instance: u8, fps: u8) -> Self {
        ScreenContext {
            instance,
            fps,
            fps_source: FpsSource::Remote,
            spl_offset_db: 0,
            stack_probe: None,
        }
    }
}

/// One rectangle of a frame, in panel pixels. Ends are exclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamageRect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl DamageRect {
    pub const fn new(x: u16, y: u16, w: u16, h: u16) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(&self) -> u16 {
        self.x + self.w
    }

    pub const fn bottom(&self) -> u16 {
        self.y + self.h
    }

    pub const fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

/// The pixels one paint wrote: a few disjoint rectangles, or the whole frame. The surface ships only
/// these, so a scroll of two text regions costs a few kilobytes instead of 153 600. `FULL` is the safe
/// answer a painter that does not describe its pixels gets; `NONE` says nothing was drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameDamage {
    rects: [DamageRect; MAX_DAMAGE_RECTS],
    len: u8,
    full: bool,
}

/// Rects one paint may describe. The text page's scroll frame needs seven: two boxes, two
/// headers, two thumbs and the debug badge's footer band.
pub const MAX_DAMAGE_RECTS: usize = 7;

impl FrameDamage {
    pub const NONE: Self = Self {
        rects: [DamageRect::new(0, 0, 0, 0); MAX_DAMAGE_RECTS],
        len: 0,
        full: false,
    };

    pub const FULL: Self = Self {
        rects: [DamageRect::new(0, 0, 0, 0); MAX_DAMAGE_RECTS],
        len: 0,
        full: true,
    };

    pub const fn is_full(&self) -> bool {
        self.full
    }

    pub fn rects(&self) -> &[DamageRect] {
        &self.rects[..usize::from(self.len)]
    }

    /// Adds one rectangle, taking its union with every one it overlaps so the set stays disjoint: a leaf
    /// draws once per window, and a translucent fill laid down twice would come out stronger. More than
    /// [`MAX_DAMAGE_RECTS`] degrade to the whole frame, which is slower but never wrong.
    pub fn add(&mut self, rect: DamageRect) {
        if self.full || rect.w == 0 || rect.h == 0 {
            return;
        }
        let mut merged = rect;
        while let Some(index) =
            (0..usize::from(self.len)).find(|&index| overlaps(self.rects[index], merged))
        {
            merged = union(merged, self.rects[index]);
            let last = usize::from(self.len) - 1;
            self.rects[index] = self.rects[last];
            self.len -= 1;
        }
        let Some(slot) = self.rects.get_mut(usize::from(self.len)) else {
            *self = Self::FULL;
            return;
        };
        *slot = merged;
        self.len += 1;
    }
}

/// Whether two rectangles share a pixel. Rects that only touch stay separate: a window each
/// still draws every pixel once.
fn overlaps(a: DamageRect, b: DamageRect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn union(a: DamageRect, b: DamageRect) -> DamageRect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    DamageRect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

impl Default for FrameDamage {
    fn default() -> Self {
        Self::NONE
    }
}

/// Product-side drawing for a screen. The board owns the buffer; the app decides what is drawn.
pub trait ScreenPainter {
    fn paint(&mut self, target: ScreenTarget<'_>, context: ScreenContext, snapshot: &dyn Any);

    /// Plans a banded page frame before its strips are painted, answering the pixels to ship;
    /// `None` keeps the surface painting every band.
    fn begin_frame(
        &mut self,
        _info: ScreenFrameInfo,
        _context: ScreenContext,
        _snapshot: &dyn Any,
    ) -> Option<FrameDamage> {
        None
    }

    /// Finishes a frame planned by [`Self::begin_frame`] after its bands were painted or skipped.
    fn end_frame(&mut self, _context: ScreenContext, _snapshot: &dyn Any) {}

    fn paint_camera(
        &mut self,
        target: ScreenTarget<'_>,
        readout: CameraSnapshot,
        context: ScreenContext,
        snapshot: &dyn Any,
    );

    /// Repaints only the footer band over a buffer the camera owns. `overwritten` says the
    /// sensor wrote this buffer since the last footer paint, so the band needs restoring even
    /// when the footer's own picture did not move. Answers whether a footer-sized transfer is
    /// owed; the default leaves the buffer untouched.
    fn paint_footer(
        &mut self,
        _target: ScreenTarget<'_>,
        _context: ScreenContext,
        _snapshot: &dyn Any,
        _overwritten: bool,
    ) -> bool {
        false
    }

    /// The pixels the panel has to receive for this frame, which can be more than the ones the
    /// last `paint` drew: a blit moves rows the page never draws again. Defaults to the whole
    /// frame, which every surface can ship.
    fn damage(&self) -> FrameDamage {
        FrameDamage::FULL
    }

    /// Whether the next `paint` may start from the pixels the last one left instead of a fresh
    /// fill. Only a painter that knows the frame still holds its own last picture says yes.
    fn keeps_frame(&mut self, _snapshot: &dyn Any) -> bool {
        false
    }

    /// The panel's rectangles from this painter's last frame, for the hit test that runs before
    /// the next one. A painter that does not keep them answers `None`.
    fn layout(&self) -> Option<Layout> {
        None
    }

    /// Tells the painter the buffer no longer holds its last picture, so the next `paint` has
    /// to draw every pixel it needs instead of scrolling the ones already there.
    fn reset(&mut self) {}
}

/// Surface slots one device can carry, dimensioning the state's lights and the render slots.
pub const MAX_LIGHTS: usize = 2;

/// What one wired surface is for: a screen, ambient light, or nothing at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SurfaceRole {
    /// Draws the frame the product paints.
    #[default]
    Screen,
    /// Shows light only; the link's news lands here when there is no page to say it.
    Lamp,
    /// This slot carries no surface.
    Absent,
}

/// A surface that accepts one colour.
pub trait RgbLight {
    /// Writes one colour; `false` means the surface did not take it and the write should retry.
    fn set_rgb(&mut self, color: Rgb) -> bool;
}

/// A colour surface that also draws frames: it owns a backlight, throttles its own repaints,
/// draws the frame over the colour, and is the only kind that can take the camera.
pub trait ScreenSurface: RgbLight + CameraTarget {
    fn set_backlight(&mut self, _level_pct: u8) {}

    fn set_backlight_ceiling(&mut self, _level_pct: u8) {}

    fn repaint_step(&self) -> u8 {
        0
    }

    /// Draws the frame the snapshot describes over the colour the last fill left; `force` redraws even
    /// when no colour moved, and the answer says whether a frame is pending for [`Self::flush`]. Required
    /// rather than defaulted: a screen surface that cannot draw a frame is a wiring mistake.
    fn repaint(&mut self, painter: &mut dyn ScreenPainter, snapshot: &dyn Any, force: bool)
    -> bool;

    /// Ships whatever the last paint left in the buffer, if anything. Separate from painting because the
    /// screen's transfer is a DMA operation: awaiting it lets the executor run between chunks instead of
    /// holding it for the whole frame. Nothing to send answers `None`.
    fn flush<'a>(&'a mut self) -> Option<Pin<Box<dyn Future<Output = ()> + 'a>>> {
        None
    }

    /// Ships a paint that needs the painter and snapshot again per band. Surfaces that keep only
    /// a strip override this; whole-frame surfaces keep using [`Self::flush`].
    fn flush_frame<'a>(
        &'a mut self,
        _painter: &'a mut dyn ScreenPainter,
        _snapshot: &'a dyn Any,
    ) -> Option<Pin<Box<dyn Future<Output = ()> + 'a>>> {
        self.flush()
    }
}

/// One surface as the board hands it over, with the role the wiring gave it. A lamp is only asked for
/// colour; nothing here can be mistaken for a screen, so an LED never answers for a backlight or a
/// camera it does not have.
pub enum WiredSurface {
    Screen(Box<dyn ScreenSurface>),
    Lamp(Box<dyn RgbLight>),
}

impl WiredSurface {
    pub const fn role(&self) -> SurfaceRole {
        match self {
            Self::Screen(_) => SurfaceRole::Screen,
            Self::Lamp(_) => SurfaceRole::Lamp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: u16, y: u16, w: u16, h: u16) -> DamageRect {
        DamageRect::new(x, y, w, h)
    }

    #[test]
    fn a_rectangle_that_lands_on_another_is_their_union() {
        let mut damage = FrameDamage::NONE;
        damage.add(rect(0, 0, 10, 10));
        damage.add(rect(5, 5, 10, 10));
        assert_eq!(damage.rects(), &[rect(0, 0, 15, 15)]);

        damage.add(rect(0, 0, 15, 15));
        assert_eq!(damage.rects(), &[rect(0, 0, 15, 15)]);
    }

    #[test]
    fn rectangles_that_only_touch_stay_apart() {
        let mut damage = FrameDamage::NONE;
        damage.add(rect(0, 0, 10, 10));
        damage.add(rect(10, 0, 10, 10));
        damage.add(rect(0, 10, 10, 10));
        assert_eq!(
            damage.rects(),
            &[rect(0, 0, 10, 10), rect(10, 0, 10, 10), rect(0, 10, 10, 10)]
        );
    }

    #[test]
    fn a_chain_of_overlaps_still_ends_disjoint() {
        let mut damage = FrameDamage::NONE;
        damage.add(rect(0, 0, 10, 10));
        damage.add(rect(5, 5, 10, 10));
        damage.add(rect(10, 10, 10, 10));
        assert_eq!(
            damage.rects(),
            &[rect(0, 0, 20, 20)],
            "the middle rect carries the chain into one union"
        );
    }

    #[test]
    fn more_disjoint_rectangles_than_slots_fall_back_to_the_whole_frame() {
        let mut damage = FrameDamage::NONE;
        for x in 0..MAX_DAMAGE_RECTS {
            damage.add(rect(x as u16 * 10, 0, 10, 10));
        }
        assert!(!damage.is_full());
        damage.add(rect(999, 999, 10, 10));
        assert!(damage.is_full());
    }
}
