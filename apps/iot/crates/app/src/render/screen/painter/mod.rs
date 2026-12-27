//! Paints the product's pages into a board-owned frame. The snapshot arrives with each call, so
//! the screen never holds a product type; only the last snapshot is kept, which is what lets a
//! scroll move the pixels it already has instead of drawing them again.

use core::any::Any;

use crate::render::RemoteSink;
use crate::services::camera::CameraPage;
use crate::services::descriptor;
use crate::shared::snapshot::FrameOverrides;
use crate::shared::snapshot::{FrameSnapshot, ScrollShift, StatusSnapshot};
use crate::shared::surface::{Panel, footer_changed, footer_damage_for, footer_mask_for};
use crate::shared::ui::foundation::theme::Theme;
use iot_core::drivers::camera::CameraSnapshot;
use iot_core::drivers::capture::CapturedFrame;
use iot_core::drivers::surface::{
    DamageRect, FrameDamage, ScreenContext, ScreenPainter, ScreenTarget,
};
use iot_core::light::Rgb;
use iot_core::remote::ScenePixels;
use iot_core::ui::{Canvas, FramePrint, Layout, PaintScreen, Presentation, Source, ThemeId};

#[derive(Clone, Copy, PartialEq, Eq)]
struct FooterPrint {
    status: StatusSnapshot,
    theme: ThemeId,
    overlay: bool,
    fps: u8,
    ground: Option<Rgb>,
}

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
            ground,
        }
    }
}

pub struct AppPainter {
    overlay: bool,
    /// The snapshot the frame currently in the buffer was painted from.
    last: Option<FrameSnapshot>,
    /// What that frame's pixels depend on, so the next paint can name the ones that moved.
    print: Option<FramePrint>,
    /// The pixels the panel has to receive for the frame in the buffer.
    damage: FrameDamage,
    /// The rectangles that frame declared, for the hit test before the next paint.
    layout: Layout,
    /// What the footer band in the buffer was last drawn from.
    footer: Option<FooterPrint>,
    #[cfg(feature = "remote-mirror")]
    capture: iot_core::drivers::capture::CaptureRegistry,
    remote: Option<&'static dyn RemoteSink>,
}

#[cfg(feature = "remote-mirror")]
struct HubCapture(&'static dyn RemoteSink);

#[cfg(feature = "remote-mirror")]
impl iot_core::drivers::capture::CaptureSink for HubCapture {
    fn frame(&mut self, frame: CapturedFrame<'_>) {
        self.0.offer_frame(frame);
    }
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
            #[cfg(feature = "remote-mirror")]
            capture: iot_core::drivers::capture::CaptureRegistry::new(),
            remote: None,
        }
    }

    pub fn with_remote(mut self, remote: &'static dyn RemoteSink) -> Self {
        #[cfg(feature = "remote-mirror")]
        self.capture
            .install(alloc::boxed::Box::new(HubCapture(remote)));
        self.remote = Some(remote);
        self
    }

    /// The snapshot the buffer holds, when it is the same page and theme as `next`. A theme or
    /// page change moves every pixel, so nothing of the old frame survives it.
    fn previous(&self, next: &FrameSnapshot) -> Option<&FrameSnapshot> {
        self.last
            .as_ref()
            .filter(|prev| prev.theme == next.theme && prev.page == next.page)
    }

    /// The scroll `next` is of the buffer's frame, when it is a scroll and nothing else.
    fn shift(&self, next: &FrameSnapshot) -> Option<ScrollShift> {
        self.previous(next)
            .and_then(|prev| descriptor(next.page).scroll_shift(prev, next))
    }

    fn panel<'a>(
        &'a mut self,
        target: ScreenTarget<'a>,
        context: ScreenContext,
        theme: ThemeId,
    ) -> Panel<'a> {
        let presentation = presentation_of(target.screen_id, target.width, target.height);
        let canvas = Canvas::new(target.frame, target.width, target.height, target.ground);
        Panel::with_presentation(
            canvas,
            PaintScreen {
                instance: context.instance,
                fps: context.fps,
                debug: self.overlay,
                spl_offset_db: context.spl_offset_db,
                probe: context.stack_probe,
                theme,
            },
            presentation,
        )
    }
}

impl ScreenPainter for AppPainter {
    fn paint(&mut self, target: ScreenTarget<'_>, context: ScreenContext, snapshot: &dyn Any) {
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            debug_assert!(false, "the screen's snapshot is the frame it was handed");
            self.reset();
            return;
        };
        let previous = self.print;
        let viewport = presentation_of(target.screen_id, target.width, target.height).viewport();
        let mut ship = None;
        let source = if self.previous(frame).is_none() {
            Source::Full
        } else if let Some(shift) = self.shift(frame) {
            scroll_blit(target.frame, target.width, &shift);
            let (mut repaint, mut rows) =
                scroll_damage(&shift, target.width as u16, target.height as u16);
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
                        target.width as u16,
                        target.height as u16,
                    );
                }
            }
            // The footer sits below every scroll box, so the blit leaves it intact; it is still
            // damage when its own picture moved, or while the debug fps keeps ticking.
            if self.overlay || footer_moved(self.last.as_ref(), frame) {
                rows.add(footer_damage_for(viewport));
            }
            ship = Some(rows);
            Source::Window(repaint)
        } else {
            Source::Diff {
                prev: previous.as_ref(),
                moved: self.last.as_ref() != Some(frame),
            }
        };
        let footer = self.overlay || footer_moved(self.last.as_ref(), frame);
        let ground = target.ground;
        let screen_id = target.screen_id;
        let width = target.width;
        let height = target.height;
        let mut next = FramePrint::new();
        let (damage, layout) = {
            let mut panel = self.panel(
                ScreenTarget {
                    screen_id,
                    frame: &mut *target.frame,
                    width,
                    height,
                    ground,
                },
                context,
                frame.theme,
            );
            panel.view_measured(
                frame,
                descriptor(frame.page).view(),
                &mut next,
                source,
                footer,
            )
        };
        self.layout = layout;
        self.damage = ship.unwrap_or(damage);
        self.print = Some(next);
        self.footer = Some(FooterPrint::of(frame, self.overlay, context, ground));
        self.last = Some(*frame);
        if let Some(remote) = self.remote {
            #[cfg(feature = "remote-mirror")]
            if iot_core::drivers::capture::wanted(screen_id) {
                self.capture.deliver(CapturedFrame {
                    screen_id,
                    frame: target.frame,
                    width,
                    height,
                    damage: self.damage,
                    at_ms: embassy_time::Instant::now().as_millis(),
                });
            }
            if remote.has_demand(screen_id) {
                remote.offer_snapshot_with_pixels(
                    screen_id,
                    frame,
                    Some(ScenePixels {
                        pixels: target.frame,
                        width,
                        height,
                    }),
                    FrameOverrides {
                        ground: Some(target.ground),
                        fps: Some(context.fps),
                        debug: Some(self.overlay),
                        ..FrameOverrides::default()
                    },
                );
            }
        }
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
        if let Some(remote) = self.remote
            && remote.has_demand(screen_id)
        {
            // The resource is the raw camera picture; the browser re-applies the same page ink
            // from the snapshot instead of inheriting a double-painted overlay.
            remote.offer_snapshot_with_pixels(
                screen_id,
                frame,
                Some(ScenePixels {
                    pixels: &*target.frame,
                    width,
                    height,
                }),
                FrameOverrides {
                    ground: Some(Some(Rgb(0, 0, 0))),
                    fps: Some(context.fps),
                    debug: Some(self.overlay),
                    camera: Some(readout),
                    ..FrameOverrides::default()
                },
            );
        }
        {
            let mut panel = self.panel(
                ScreenTarget {
                    screen_id,
                    frame: &mut *target.frame,
                    width,
                    height,
                    ground,
                },
                context,
                frame.theme,
            );
            panel.declare(frame, |snapshot, ui| {
                CameraPage::view_frame(snapshot, ui, readout)
            });
        }
        self.layout = Layout::EMPTY;
        // The camera wrote its own pixels into this buffer: the next page paint cannot start
        // from them.
        self.reset();
        self.footer = Some(FooterPrint::of(frame, self.overlay, context, ground));
        #[cfg(feature = "remote-mirror")]
        if iot_core::drivers::capture::wanted(screen_id) {
            self.capture.deliver(CapturedFrame {
                screen_id,
                frame: &*target.frame,
                width,
                height,
                damage: self.damage,
                at_ms: embassy_time::Instant::now().as_millis(),
            });
        }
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
        let ground = target
            .ground
            .or_else(|| descriptor(frame.page).ground())
            .unwrap_or_else(|| Theme::of(frame.theme).ground.rgb888());
        let print = FooterPrint::of(frame, self.overlay, context, Some(ground));
        if !overwritten && self.footer == Some(print) {
            return false;
        }
        let presentation = presentation_of(target.screen_id, target.width, target.height);
        let mask = footer_mask_for(presentation.viewport());
        let mut canvas = Canvas::new(target.frame, target.width, target.height, Some(ground));
        canvas.set_damage(mask);
        canvas.clear(mask);
        let mut panel = Panel::with_presentation(
            canvas,
            PaintScreen {
                instance: context.instance,
                fps: context.fps,
                debug: self.overlay,
                spl_offset_db: context.spl_offset_db,
                probe: context.stack_probe,
                theme: frame.theme,
            },
            presentation,
        );
        panel.paint_footer(frame);
        self.footer = Some(print);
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
