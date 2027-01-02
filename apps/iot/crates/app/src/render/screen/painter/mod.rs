//! Paints the product's pages into a board-owned frame. The snapshot arrives with each call, so
//! the screen never holds a product type; only the last snapshot is kept, which is what lets a
//! scroll move the pixels it already has instead of drawing them again.

use core::any::Any;

use crate::services::camera::CameraPage;
use crate::services::descriptor;
use crate::shared::route::PageId;
use crate::shared::snapshot::{FrameSnapshot, ScrollShift, StatusSnapshot};
use crate::shared::surface::{
    Panel, PreparedView, footer_changed, footer_damage_for, footer_mask_for, prepare_view,
};
use crate::shared::ui::foundation::theme::Theme;
use iot_core::drivers::camera::CameraSnapshot;
use iot_core::drivers::media::{
    self, LOCAL_VIDEO_HEIGHT, LOCAL_VIDEO_WIDTH, VideoPin, scale_rgb565_into_band,
};
use iot_core::drivers::surface::{
    DamageRect, FrameDamage, ScreenContext, ScreenFrameInfo, ScreenPainter, ScreenTarget,
};
use iot_core::light::Rgb;
use iot_core::ui::{Canvas, FramePrint, Layout, PaintScreen, Presentation, Source, ThemeId};

#[derive(Clone, Copy)]
struct FooterPrint {
    status: StatusSnapshot,
    theme: ThemeId,
    overlay: bool,
    fps: u8,
    fps_source: iot_core::drivers::surface::FpsSource,
    ground: Option<Rgb>,
}

impl PartialEq for FooterPrint {
    fn eq(&self, other: &Self) -> bool {
        self.status.footer_eq(&other.status)
            && self.theme == other.theme
            && self.overlay == other.overlay
            && self.fps == other.fps
            && self.fps_source == other.fps_source
            && self.ground == other.ground
    }
}

impl Eq for FooterPrint {}

impl FooterPrint {
    fn of(
        frame: &FrameSnapshot,
        overlay: bool,
        context: ScreenContext,
        ground: Option<Rgb>,
    ) -> Self {
        Self {
            status: frame.status,
            theme: frame.theme,
            overlay,
            fps: context.fps,
            fps_source: context.fps_source,
            ground,
        }
    }
}

struct FramePlan {
    damage: FrameDamage,
    next: FramePrint,
    layout: Layout,
    footer: FooterPrint,
    view: PreparedView,
}

pub struct AppPainter {
    overlay: bool,
    /// The snapshot the frame currently in the buffer was painted from.
    last: Option<alloc::boxed::Box<FrameSnapshot>>,
    /// What that frame's pixels depend on, so the next paint can name the ones that moved.
    print: Option<FramePrint>,
    /// The pixels the panel has to receive for the frame in the buffer.
    damage: FrameDamage,
    /// The rectangles that frame declared, for the hit test before the next paint.
    layout: Layout,
    /// What the footer band in the buffer was last drawn from.
    footer: Option<FooterPrint>,
    /// A banded page frame measured once before its strips are painted.
    plan: Option<FramePlan>,
    /// The last planned declaration, kept across frames so its allocation and geometry can be
    /// reused when the next declaration matches it.
    prepared: Option<PreparedView>,
    /// The local video frame held for the whole banded paint, so a publish between bands cannot
    /// tear the picture.
    video_pin: Option<VideoPin>,
    /// The local video generation the buffered frame was painted from.
    last_video_generation: u32,
}

impl AppPainter {
    pub fn new(overlay: bool) -> Self {
        Self {
            overlay,
            last: None,
            print: None,
            damage: FrameDamage::FULL,
            layout: Layout::EMPTY,
            footer: None,
            plan: None,
            prepared: None,
            video_pin: None,
            last_video_generation: u32::MAX,
        }
    }

    /// The snapshot the buffer holds, when it is the same page and theme as `next`. A theme or
    /// page change moves every pixel, so nothing of the old frame survives it.
    fn previous(&self, next: &FrameSnapshot) -> Option<&FrameSnapshot> {
        self.last
            .as_deref()
            .filter(|prev| prev.theme == next.theme && prev.page == next.page)
    }

    /// The scroll `next` is of the buffer's frame, when it is a scroll and nothing else.
    fn shift(&self, next: &FrameSnapshot) -> Option<ScrollShift> {
        self.previous(next)
            .and_then(|prev| descriptor(next.page).scroll_shift(prev, next))
    }

    fn build_panel<'a>(
        overlay: bool,
        target: ScreenTarget<'a>,
        context: ScreenContext,
        theme: ThemeId,
        damage: Option<FrameDamage>,
        video: Option<&[u8]>,
    ) -> Panel<'a> {
        let presentation = presentation_of(target.screen_id, target.width, target.height);
        if let Some(pixels) = video {
            let _ = scale_rgb565_into_band(
                pixels,
                LOCAL_VIDEO_WIDTH,
                LOCAL_VIDEO_HEIGHT,
                target.frame,
                target.width,
                target.height,
                target.band_top,
            );
        }
        let mut canvas = Canvas::band(
            target.frame,
            target.width,
            target.height,
            target.band_top,
            target.ground,
        );
        if let Some(damage) = damage {
            canvas.set_damage(damage);
        }
        Panel::with_presentation(
            canvas,
            PaintScreen {
                instance: context.instance,
                fps: context.fps,
                fps_source: context.fps_source,
                debug: overlay,
                spl_offset_db: context.spl_offset_db,
                probe: context.stack_probe,
                theme,
            },
            presentation,
        )
    }

    fn remember(&mut self, frame: &FrameSnapshot) {
        match self.last.as_mut() {
            Some(last) => {
                // SAFETY: `frame` and `last` are distinct snapshots, and the destination holds a
                // live value of the same type that is overwritten without running a destructor.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        frame as *const FrameSnapshot,
                        last.as_mut() as *mut FrameSnapshot,
                        1,
                    );
                }
            }
            None => {
                let mut slot: alloc::boxed::Box<core::mem::MaybeUninit<FrameSnapshot>> =
                    alloc::boxed::Box::new_uninit();
                // SAFETY: the fresh box has room for one `FrameSnapshot`, and `frame` is valid
                // for the whole copy.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        frame as *const FrameSnapshot,
                        slot.as_mut_ptr(),
                        1,
                    );
                    self.last = Some(slot.assume_init());
                }
            }
        }
    }

    fn paint_planned(
        &mut self,
        target: ScreenTarget<'_>,
        context: ScreenContext,
        frame: &FrameSnapshot,
    ) {
        let overlay = self.overlay;
        let Self {
            plan, video_pin, ..
        } = self;
        let Some(plan) = plan.as_mut() else {
            return;
        };
        let damage = plan.damage;
        let screen_id = target.screen_id;
        let width = target.width;
        let height = target.height;
        let ground = target.ground;
        let video = video_pin.as_ref().map(|pin| pin.pixels());
        let mut panel = Self::build_panel(
            overlay,
            ScreenTarget {
                screen_id,
                frame: target.frame,
                width,
                height,
                band_top: target.band_top,
                ground,
                camera: target.camera,
            },
            context,
            frame.theme,
            Some(damage),
            video,
        );
        panel.paint_prepared(&mut plan.view, frame);
    }
}

impl ScreenPainter for AppPainter {
    fn begin_frame(
        &mut self,
        info: ScreenFrameInfo,
        context: ScreenContext,
        snapshot: &dyn Any,
    ) -> Option<FrameDamage> {
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            debug_assert!(false, "the screen's snapshot is the frame it was handed");
            self.reset();
            return None;
        };
        if info.width == 0 || info.strip_rows >= info.height {
            self.video_pin = None;
            return None;
        }
        self.video_pin = if frame.page == PageId::Video {
            media::video_pin()
        } else {
            None
        };
        let video_generation = if frame.page == PageId::Video {
            media::video_generation()
        } else {
            0
        };
        let video_new =
            frame.page == PageId::Video && video_generation != self.last_video_generation;
        let width = info.width;
        let height = info.height;
        let ground = info.ground;
        let viewport = presentation_of(info.screen_id, width, height).viewport();
        let mut ship = None;
        let source = if video_new {
            ship = Some(FrameDamage::FULL);
            Source::Full
        } else if self.previous(frame).is_none() {
            Source::Full
        } else if let Some(shift) = self.shift(frame) {
            let (_repaint, mut rows) = scroll_damage(&shift, width as u16, height as u16);
            if frame.pages.toast.open
                && let Some(toast) = self.layout.rect(frame.pages.toast.tag)
            {
                let reach = shift
                    .shifts()
                    .iter()
                    .map(|delta| i32::from(delta.unsigned_abs()))
                    .max()
                    .unwrap_or(0);
                add_damage(
                    &mut rows,
                    toast.x,
                    toast.y - reach,
                    toast.w,
                    toast.h + reach,
                    width as u16,
                    height as u16,
                );
            }
            if self.overlay || footer_moved(self.last.as_deref(), frame) {
                rows.add(footer_damage_for(viewport));
            }
            ship = Some(rows);
            Source::Window(rows)
        } else {
            Source::Diff {
                prev: self.print.as_ref(),
                moved: self.last.as_deref() != Some(frame),
            }
        };
        let footer = self.overlay || footer_moved(self.last.as_deref(), frame);
        let screen = PaintScreen {
            instance: context.instance,
            fps: context.fps,
            fps_source: context.fps_source,
            debug: self.overlay,
            spl_offset_db: context.spl_offset_db,
            probe: context.stack_probe,
            theme: frame.theme,
        };
        let presentation = presentation_of(info.screen_id, width, height);
        let mut next = FramePrint::new();
        let mut layout = self.layout;
        let previous = self.prepared.take();
        let (damage, view) = prepare_view(
            frame,
            descriptor(frame.page).view(),
            screen,
            presentation,
            &mut next,
            source,
            footer,
            &mut layout,
            previous,
        );
        let shipping = ship.unwrap_or(damage);
        self.damage = shipping;
        if frame.page == PageId::Video {
            self.last_video_generation = video_generation;
        }
        self.plan = Some(FramePlan {
            damage: shipping,
            next,
            layout,
            footer: FooterPrint::of(frame, self.overlay, context, ground),
            view,
        });
        Some(shipping)
    }

    fn end_frame(&mut self, _context: ScreenContext, snapshot: &dyn Any) {
        self.video_pin = None;
        let Some(plan) = self.plan.take() else {
            return;
        };
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            self.reset();
            return;
        };
        let FramePlan {
            damage,
            next,
            layout,
            footer,
            view,
        } = plan;
        self.layout = layout;
        self.print = Some(next);
        self.footer = Some(footer);
        self.damage = damage;
        self.prepared = Some(view);
        self.remember(frame);
    }

    fn paint(&mut self, target: ScreenTarget<'_>, context: ScreenContext, snapshot: &dyn Any) {
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            debug_assert!(false, "the screen's snapshot is the frame it was handed");
            self.reset();
            return;
        };
        if self.plan.is_some() {
            self.paint_planned(target, context, frame);
            return;
        }
        let width = target.width;
        let height = target.height;
        let band_rows = if width == 0 {
            0
        } else {
            target.frame.len() / (width * 2)
        };
        let banded = target.band_top != 0 || band_rows < height;
        let final_band = target.band_top + band_rows >= height;
        let viewport = presentation_of(target.screen_id, width, height).viewport();
        let mut ship = None;
        let source = if self.previous(frame).is_none() {
            Source::Full
        } else if let Some(shift) = self.shift(frame) {
            let (mut repaint, mut rows) = scroll_damage(&shift, width as u16, height as u16);
            // The toast is an overlay over the box, so the blit carried its pixels along with
            // the content: the band it left behind and the box itself are painted again.
            if frame.pages.toast.open
                && let Some(toast) = self.layout.rect(frame.pages.toast.tag)
            {
                let reach = shift
                    .shifts()
                    .iter()
                    .map(|delta| i32::from(delta.unsigned_abs()))
                    .max()
                    .unwrap_or(0);
                for damage in [&mut repaint, &mut rows] {
                    add_damage(
                        damage,
                        toast.x,
                        toast.y - reach,
                        toast.w,
                        toast.h + reach,
                        width as u16,
                        height as u16,
                    );
                }
            }
            // The footer sits below every scroll box, so the blit leaves it intact; it is still
            // damage when its own picture moved, or while the debug fps keeps ticking.
            if self.overlay || footer_moved(self.last.as_deref(), frame) {
                rows.add(footer_damage_for(viewport));
            }
            ship = Some(rows);
            if banded {
                // A strip is refilled from the ground and redrawn in full, so a scroll is only
                // a damage decision here: the old pixels cannot be moved in place.
                Source::Diff {
                    prev: self.print.as_ref(),
                    moved: self.last.as_deref() != Some(frame),
                }
            } else {
                scroll_blit(target.frame, width, &shift);
                Source::Window(repaint)
            }
        } else {
            Source::Diff {
                prev: self.print.as_ref(),
                moved: self.last.as_deref() != Some(frame),
            }
        };
        let footer = self.overlay || footer_moved(self.last.as_deref(), frame);
        let ground = target.ground;
        let screen_id = target.screen_id;
        let mut next = FramePrint::new();
        let mut layout = self.layout;
        let direct_pin = if frame.page == PageId::Video {
            media::video_pin()
        } else {
            None
        };
        let video = direct_pin.as_ref().map(|pin| pin.pixels());
        let damage = {
            let mut panel = Self::build_panel(
                self.overlay,
                ScreenTarget {
                    screen_id,
                    frame: &mut *target.frame,
                    width,
                    height,
                    band_top: target.band_top,
                    ground,
                    camera: target.camera,
                },
                context,
                frame.theme,
                None,
                video,
            );
            panel.view_measured(
                frame,
                descriptor(frame.page).view(),
                &mut next,
                source,
                footer,
                &mut layout,
            )
        };
        self.damage = ship.unwrap_or(damage);
        if !final_band {
            return;
        }
        self.layout = layout;
        self.print = Some(next);
        self.footer = Some(FooterPrint::of(frame, self.overlay, context, ground));
        self.remember(frame);
    }

    fn layout(&self) -> Option<Layout> {
        Some(self.layout)
    }

    fn paint_camera(
        &mut self,
        target: ScreenTarget<'_>,
        readout: CameraSnapshot,
        context: ScreenContext,
        snapshot: &dyn Any,
    ) {
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            debug_assert!(false, "the screen's snapshot is the frame it was handed");
            self.reset();
            return;
        };
        let screen_id = target.screen_id;
        let width = target.width;
        let height = target.height;
        let ground = target.ground;
        {
            let mut panel = Self::build_panel(
                self.overlay,
                ScreenTarget {
                    screen_id,
                    frame: &mut *target.frame,
                    width,
                    height,
                    band_top: target.band_top,
                    ground,
                    camera: target.camera,
                },
                context,
                frame.theme,
                None,
                None,
            );
            panel.declare(frame, |snapshot, ui| {
                CameraPage::view_frame(snapshot, ui, readout)
            });
        }
        // The camera wrote its own pixels into this buffer: the next page paint cannot start
        // from them.
        self.reset();
        self.footer = Some(FooterPrint::of(frame, self.overlay, context, ground));
    }

    fn paint_footer(
        &mut self,
        target: ScreenTarget<'_>,
        context: ScreenContext,
        snapshot: &dyn Any,
        overwritten: bool,
    ) -> bool {
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            debug_assert!(false, "the screen's snapshot is the frame it was handed");
            return false;
        };
        let width = target.width;
        let height = target.height;
        let band_rows = if width == 0 {
            0
        } else {
            target.frame.len() / (width * 2)
        };
        let final_band = target.band_top + band_rows >= height;
        let ground = target
            .ground
            .or_else(|| descriptor(frame.page).ground())
            .unwrap_or_else(|| Theme::of(frame.theme).ground.rgb888());
        let print = FooterPrint::of(frame, self.overlay, context, Some(ground));
        if !overwritten && self.footer == Some(print) {
            return false;
        }
        let presentation = presentation_of(target.screen_id, width, height);
        let mask = footer_mask_for(presentation.viewport());
        let mut canvas = Canvas::band(target.frame, width, height, target.band_top, Some(ground));
        canvas.set_damage(mask);
        canvas.clear(mask);
        let mut panel = Panel::with_presentation(
            canvas,
            PaintScreen {
                instance: context.instance,
                fps: context.fps,
                fps_source: context.fps_source,
                debug: self.overlay,
                spl_offset_db: context.spl_offset_db,
                probe: context.stack_probe,
                theme: frame.theme,
            },
            presentation,
        );
        panel.paint_footer(frame);
        if final_band {
            self.footer = Some(print);
        }
        true
    }

    fn damage(&self) -> FrameDamage {
        self.damage
    }

    fn keeps_frame(&mut self, snapshot: &dyn Any) -> bool {
        let Some(next) = snapshot.downcast_ref::<FrameSnapshot>() else {
            return false;
        };
        self.previous(next).is_some()
    }

    fn reset(&mut self) {
        self.last = None;
        self.print = None;
        self.damage = FrameDamage::FULL;
        self.layout = Layout::EMPTY;
        self.footer = None;
        self.plan = None;
        self.prepared = None;
        self.video_pin = None;
        self.last_video_generation = u32::MAX;
    }
}

fn presentation_of(screen_id: u8, width: usize, height: usize) -> Presentation {
    let mut presentation = Presentation::physical(
        u16::try_from(width).unwrap_or(u16::MAX),
        u16::try_from(height).unwrap_or(u16::MAX),
    );
    presentation.screen_id = screen_id;
    presentation
}

fn footer_moved(prev: Option<&FrameSnapshot>, next: &FrameSnapshot) -> bool {
    prev.is_none_or(|prev| footer_changed(prev, next))
}

/// Moves each region's pixels by its shift, in place. The rows that leave the box are dropped;
/// the rows that enter it are what the page repaints again.
fn scroll_blit(frame: &mut [u8], width: usize, shift: &ScrollShift) {
    let stride = width * 2;
    for (view, &delta) in shift.views().iter().zip(shift.shifts()) {
        if delta == 0 {
            continue;
        }
        let (x, y) = (view.rect.x.max(0) as usize, view.rect.y.max(0) as usize);
        let (w, h) = (view.rect.w.max(0) as usize, view.rect.h.max(0) as usize);
        let distance = delta.unsigned_abs() as usize;
        if w == 0 || distance >= h || (y + h) * stride + (x + w) * 2 > frame.len() {
            continue;
        }
        let row_bytes = w * 2;
        if delta > 0 {
            for row in 0..h - distance {
                let src = (y + row + distance) * stride + x * 2;
                frame.copy_within(src..src + row_bytes, src - distance * stride);
            }
        } else {
            for row in (0..h - distance).rev() {
                let src = (y + row) * stride + x * 2;
                frame.copy_within(src..src + row_bytes, src + distance * stride);
            }
        }
    }
}

/// What a scroll frame changed: rows to repaint again, and rows the panel has to receive. The panel
/// is GRAM and cannot move its own pixels, so the second set is the whole box. A shift as tall
/// as the box reuses no row.
fn scroll_damage(shift: &ScrollShift, width: u16, height: u16) -> (FrameDamage, FrameDamage) {
    let (mut repaint, mut ship) = (FrameDamage::NONE, FrameDamage::NONE);
    for (view, &delta) in shift.views().iter().zip(shift.shifts()) {
        if delta == 0 {
            continue;
        }
        let rect = view.rect;
        let rows = (delta.unsigned_abs() as i32).min(rect.h);
        let y = if delta > 0 {
            rect.y + rect.h - rows
        } else {
            rect.y
        };
        add_damage(&mut repaint, rect.x, y, rect.w, rows, width, height);
        add_damage(&mut ship, rect.x, rect.y, rect.w, rect.h, width, height);
        for damage in [&mut repaint, &mut ship] {
            add_damage(
                damage,
                view.gutter.x,
                view.gutter.y,
                view.gutter.w,
                view.gutter.h,
                width,
                height,
            );
            add_damage(
                damage,
                view.header.x,
                view.header.y,
                view.header.w,
                view.header.h,
                width,
                height,
            );
        }
    }
    (repaint, ship)
}

fn add_damage(damage: &mut FrameDamage, x: i32, y: i32, w: i32, h: i32, width: u16, height: u16) {
    let (frame_w, frame_h) = (i32::from(width), i32::from(height));
    let x0 = x.max(0).min(frame_w);
    let y0 = y.max(0).min(frame_h);
    let x1 = (x + w).max(0).min(frame_w);
    let y1 = (y + h).max(0).min(frame_h);
    if x1 > x0 && y1 > y0 {
        damage.add(DamageRect::new(
            x0 as u16,
            y0 as u16,
            (x1 - x0) as u16,
            (y1 - y0) as u16,
        ));
    }
}

#[cfg(test)]
mod tests;
