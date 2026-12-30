//! The colour path: a fill, the page's rows over it, and the frame that ships. PageId drawing belongs to
//! the product: this module only decides whether a frame is worth painting (`FrameOwner`) and hands the
//! strip to the painter the app injected.

use core::any::Any;
use core::future::Future;
use core::pin::Pin;

use esp_hal::time::{Duration, Instant};
use iot_core::drivers::surface::{
    DamageRect, FrameDamage, ScreenContext, ScreenFrameInfo, ScreenPainter, ScreenSurface,
    ScreenTarget, SourcePixels,
};
use iot_core::light::{Rgb, rgb565};
use iot_core::stats::windowed_percent;
use iot_core::ui::panel::{CONTENT_BOTTOM, FOOTER_ROWS, PANEL_COLUMNS};

use crate::components::es7210::SPL_OFFSET_DECIBELS;
use crate::components::st7789::Wire;
use crate::stack::{high_water, main_stack_bytes, note_stack_high_water};

use super::*;

impl ScreenSurface for Screen {
    fn repaint_step(&self) -> u8 {
        REPAINT_STEP
    }

    fn flush_frame<'a>(
        &'a mut self,
        painter: &'a mut dyn ScreenPainter,
        snapshot: &'a dyn Any,
    ) -> Option<Pin<Box<dyn Future<Output = ()> + 'a>>> {
        self.pending.as_ref()?;
        Some(Box::pin(self.flush_pending(painter, snapshot)))
    }

    fn set_backlight(&mut self, level_pct: u8) {
        self.panel.set_backlight(level_pct);
    }

    fn set_backlight_ceiling(&mut self, level_pct: u8) {
        self.panel.set_ceiling(level_pct);
    }

    fn repaint(
        &mut self,
        painter: &mut dyn ScreenPainter,
        snapshot: &dyn Any,
        force: bool,
    ) -> bool {
        let Some(color) = self.owner.painted_color() else {
            return false;
        };
        if !force && !self.page_dirty {
            return false;
        }
        // A fill is the only thing between the last page and this one: when there was none,
        // the buffer still holds the picture the painter is about to diff from.
        let capture = iot_core::drivers::capture::wanted(self.instance);
        let keep = !self.page_dirty && !capture && painter.keeps_frame(snapshot);
        self.page_dirty = false;
        if !keep {
            painter.reset();
        }
        self.owner.painted(color);
        self.ground = Some(color);
        self.pending = Some(Pending {
            kind: PendingKind::Page { color },
            color: Some(color),
        });
        true
    }
}

impl Screen {
    pub(super) fn context(&self) -> ScreenContext {
        ScreenContext {
            instance: self.instance,
            fps: self.metrics.fps(),
            fps_source: iot_core::drivers::surface::FpsSource::Panel,
            spl_offset_db: SPL_OFFSET_DECIBELS,
            stack_probe: Some(note_stack_high_water),
        }
    }

    /// Records the colour the CPU owns the screen with; each strip band is filled as it paints.
    pub(super) fn fill(&mut self, color: Rgb) {
        self.owner.painted(color);
        self.ground = Some(color);
    }

    async fn settle_strip(
        &mut self,
        slot: usize,
        in_flight: &mut [bool; 2],
        wire: &mut Wire,
        wait: &mut Duration,
        what: &str,
    ) -> bool {
        if !in_flight[slot] {
            return true;
        }
        in_flight[slot] = false;
        let parked = Instant::now();
        let answer = self.panel.wait(slot).await;
        *wait += parked.elapsed();
        match answer {
            Ok(spent) => {
                wire.merge(spent);
                self.panel.note_frame_shipped();
                true
            }
            Err(error) => {
                log::error!("[DISPLAY] {what} write failed: {error:?}");
                false
            }
        }
    }

    async fn drain_strips(
        &mut self,
        in_flight: &mut [bool; 2],
        wire: &mut Wire,
        wait: &mut Duration,
        what: &str,
    ) -> bool {
        let mut ok = true;
        for slot in 0..2 {
            if !self.settle_strip(slot, in_flight, wire, wait, what).await {
                ok = false;
            }
        }
        ok
    }

    async fn submit_strip(&mut self, slot: usize, top: usize, rows: usize, damage: FrameDamage) {
        let band_len = usize::from(self.panel.width()) * rows * 2;
        self.panel
            .submit(slot, &self.strips[slot][..band_len], top, rows, damage)
            .await;
        self.panel.note_frame_shipped();
    }

    /// Paints and ships each band of the queued frame. Split from painting because the panel's
    /// transfer is a DMA operation: awaiting it lets the executor run between bands instead of
    /// holding it for the whole frame.
    pub(super) async fn flush_pending(
        &mut self,
        painter: &mut dyn ScreenPainter,
        snapshot: &dyn Any,
    ) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        let width = usize::from(self.panel.width());
        let height = usize::from(self.panel.height());
        let band_rows = self.band_rows;
        let context = self.context();
        let page_color = pending.color;
        let mut render = Duration::ZERO;
        let mut fill = Duration::ZERO;
        let mut wire = Wire::ZERO;
        let mut wait = Duration::ZERO;
        let mut worked = false;
        let mut failed = false;
        let mut camera = false;
        let mut in_flight = self.in_flight;

        match pending.kind {
            PendingKind::Page { color } => {
                let info = ScreenFrameInfo {
                    screen_id: self.instance,
                    width,
                    height,
                    strip_rows: band_rows,
                    ground: Some(color),
                };
                let render_start = Instant::now();
                let planned = painter.begin_frame(info, context, snapshot);
                render += render_start.elapsed();
                if let Some(damage) = planned {
                    if damage.is_full()
                        || damage.rects().iter().any(|rect| rect.w > 0 && rect.h > 0)
                    {
                        worked = true;
                    }
                    let mut top = 0;
                    let mut painted = 0usize;
                    while top < height {
                        let rows = band_rows.min(height - top);
                        if damage_touches(damage, top, rows) {
                            let slot = (self.next_strip + painted) % 2;
                            if !self
                                .settle_strip(slot, &mut in_flight, &mut wire, &mut wait, "frame")
                                .await
                            {
                                failed = true;
                                break;
                            }
                            let band_len = width * rows * 2;
                            let fill_start = Instant::now();
                            fill_band(&mut self.strips[slot][..band_len], color);
                            fill += fill_start.elapsed();
                            let render_start = Instant::now();
                            painter.paint(
                                ScreenTarget {
                                    screen_id: self.instance,
                                    frame: &mut self.strips[slot][..band_len],
                                    width,
                                    height,
                                    band_top: top,
                                    ground: Some(color),
                                    camera: None,
                                },
                                context,
                                snapshot,
                            );
                            render += render_start.elapsed();
                            let band_damage = painter.damage();
                            if damage_touches(band_damage, top, rows) {
                                self.submit_strip(slot, top, rows, band_damage).await;
                                self.next_strip = slot ^ 1;
                                in_flight[slot] = true;
                                painted += 1;
                            }
                        }
                        top += rows;
                    }
                    let render_start = Instant::now();
                    painter.end_frame(context, snapshot);
                    render += render_start.elapsed();
                } else {
                    let mut top = 0;
                    let mut painted = 0usize;
                    while top < height {
                        let rows = band_rows.min(height - top);
                        let slot = (self.next_strip + painted) % 2;
                        if !self
                            .settle_strip(slot, &mut in_flight, &mut wire, &mut wait, "frame")
                            .await
                        {
                            failed = true;
                            break;
                        }
                        let band_len = width * rows * 2;
                        let fill_start = Instant::now();
                        fill_band(&mut self.strips[slot][..band_len], color);
                        fill += fill_start.elapsed();
                        let render_start = Instant::now();
                        painter.paint(
                            ScreenTarget {
                                screen_id: self.instance,
                                frame: &mut self.strips[slot][..band_len],
                                width,
                                height,
                                band_top: top,
                                ground: Some(color),
                                camera: None,
                            },
                            context,
                            snapshot,
                        );
                        render += render_start.elapsed();
                        let damage = painter.damage();
                        if damage.is_full()
                            || damage.rects().iter().any(|rect| rect.w > 0 && rect.h > 0)
                        {
                            worked = true;
                        }
                        if damage_touches(damage, top, rows) {
                            self.submit_strip(slot, top, rows, damage).await;
                            self.next_strip = slot ^ 1;
                            in_flight[slot] = true;
                        }
                        painted += 1;
                        top += rows;
                    }
                }
            }
            PendingKind::CameraFooter { overwritten } => {
                camera = true;
                if !self
                    .drain_strips(&mut in_flight, &mut wire, &mut wait, "previous")
                    .await
                {
                    failed = true;
                }
                self.in_flight = in_flight;
                let footer = footer_damage();
                let mut top = 0;
                while top < height {
                    let rows = band_rows.min(height - top);
                    if !damage_touches(footer, top, rows) {
                        top += rows;
                        continue;
                    }
                    let band_len = width * rows * 2;
                    let render_start = Instant::now();
                    let painted = painter.paint_footer(
                        ScreenTarget {
                            screen_id: self.instance,
                            frame: &mut self.strips[0][..band_len],
                            width,
                            height,
                            band_top: top,
                            ground: self.ground,
                            camera: None,
                        },
                        context,
                        snapshot,
                        overwritten,
                    );
                    render += render_start.elapsed();
                    if painted {
                        worked = true;
                        match self
                            .panel
                            .write(&self.strips[0][..band_len], top, rows, footer)
                            .await
                        {
                            Ok(spent) => {
                                wire.merge(spent);
                                self.panel.note_frame_shipped();
                            }
                            Err(error) => {
                                log::error!("[DISPLAY] camera footer write failed: {error:?}");
                                failed = true;
                            }
                        }
                    }
                    top += rows;
                }
            }
            PendingKind::CameraFrame {
                readout,
                overlays_remote,
            } => {
                camera = true;
                if !self
                    .drain_strips(&mut in_flight, &mut wire, &mut wait, "previous")
                    .await
                {
                    failed = true;
                }
                self.in_flight = in_flight;
                if overlays_remote && iot_core::drivers::media::remote_pixels().is_none() {
                    return;
                }
                let mut top = 0;
                while top < height {
                    let rows = band_rows.min(height - top);
                    let band_len = width * rows * 2;
                    let fill_start = Instant::now();
                    let render_start;
                    let damage;
                    {
                        // The browser lane's pixels may be replaced by a publish while a band
                        // awaits the bus, so each band borrows them only for its synchronous copy.
                        let source = if overlays_remote {
                            iot_core::drivers::media::remote_pixels().map(|pixels| {
                                (
                                    pixels,
                                    iot_core::drivers::media::REMOTE_WIDTH,
                                    iot_core::drivers::media::REMOTE_HEIGHT,
                                )
                            })
                        } else {
                            self.camera
                                .frame()
                                .map(|frame| (frame.pixels, frame.width, frame.height))
                        };
                        let scaled = match source {
                            Some((pixels, source_width, source_height)) => {
                                iot_core::drivers::media::scale_rgb565_into_band(
                                    pixels,
                                    source_width,
                                    source_height,
                                    &mut self.strips[0][..band_len],
                                    width,
                                    height,
                                    top,
                                )
                            }
                            None => {
                                fill_band(&mut self.strips[0][..band_len], Rgb(0, 0, 0));
                                true
                            }
                        };
                        fill += fill_start.elapsed();
                        if !scaled {
                            log::error!("[DISPLAY] camera frame could not scale into a band");
                            failed = true;
                            break;
                        }
                        render_start = Instant::now();
                        painter.paint_camera(
                            ScreenTarget {
                                screen_id: self.instance,
                                frame: &mut self.strips[0][..band_len],
                                width,
                                height,
                                band_top: top,
                                ground: None,
                                camera: source.map(|(pixels, source_width, source_height)| {
                                    SourcePixels {
                                        pixels,
                                        width: source_width,
                                        height: source_height,
                                    }
                                }),
                            },
                            readout,
                            context,
                            snapshot,
                        );
                        damage = painter.damage();
                    }
                    render += render_start.elapsed();
                    if damage_touches(damage, top, rows) {
                        worked = true;
                        match self
                            .panel
                            .write(&self.strips[0][..band_len], top, rows, damage)
                            .await
                        {
                            Ok(spent) => {
                                wire.merge(spent);
                                self.panel.note_frame_shipped();
                            }
                            Err(error) => {
                                log::error!("[DISPLAY] camera frame write failed: {error:?}");
                                failed = true;
                            }
                        }
                    }
                    top += rows;
                }
            }
        }

        self.in_flight = in_flight;
        if worked || failed {
            if !camera && failed {
                // The glass holds part of a frame the strips no longer hold: refill and paint
                // the page whole next time.
                if let Some(color) = page_color {
                    self.fill(color);
                    self.page_dirty = true;
                }
            }
            self.account_frame(render, fill, wire, wait);
        }
    }

    pub(super) fn account_frame(
        &mut self,
        render: Duration,
        fill: Duration,
        wire: Wire,
        wait: Duration,
    ) {
        if let Some(cost) = self.metrics.fold_frame(render, fill, wire, wait) {
            let percent = windowed_percent(cost.hold.as_micros(), cost.window.as_micros());
            let over_budget = percent > 25 || cost.worst_write.as_millis() > 20;
            log::log!(
                if over_budget {
                    log::Level::Warn
                } else {
                    log::Level::Debug
                },
                "[DISPLAY] {} repaints in {} ms, held the executor {} ms ({}%), worst render {} ms (fill {}), worst wait {} ms, worst write {} ms (longest chunk {} ms)",
                cost.frames,
                cost.window.as_millis(),
                cost.hold.as_millis(),
                percent,
                cost.worst_render.as_millis(),
                cost.worst_fill.as_millis(),
                cost.worst_wait.as_millis(),
                cost.worst_write.as_millis(),
                cost.worst_chunk.as_millis(),
            );
            self.report_stack_high_water();
        }
        self.metrics.fold_fps();
    }

    fn report_stack_high_water(&mut self) {
        let high = high_water();
        if high == 0 {
            return;
        }
        let total = main_stack_bytes();
        let grew = self.metrics.fold_stack_peak(high);
        log::log!(
            if grew {
                log::Level::Info
            } else {
                log::Level::Debug
            },
            "[DISPLAY] stack peak {high} B of {total} B",
        );
    }
}

fn footer_damage() -> FrameDamage {
    let mut damage = FrameDamage::NONE;
    damage.add(DamageRect::new(
        0,
        CONTENT_BOTTOM as u16,
        PANEL_COLUMNS as u16,
        FOOTER_ROWS as u16,
    ));
    damage
}

fn damage_touches(damage: FrameDamage, top: usize, rows: usize) -> bool {
    if damage.is_full() {
        return true;
    }
    let bottom = top + rows;
    damage.rects().iter().any(|rect| {
        rect.w > 0 && rect.h > 0 && usize::from(rect.y) < bottom && usize::from(rect.bottom()) > top
    })
}

fn fill_band(frame: &mut [u8], color: Rgb) {
    let rgb565 = rgb565(color);
    let (hi, lo) = ((rgb565 >> 8) as u8, rgb565 as u8);
    let pair = [hi, lo, hi, lo];
    let (blocks, rest) = frame.as_chunks_mut::<4>();
    for block in blocks {
        block.copy_from_slice(&pair);
    }
    for pixel in rest.as_chunks_mut::<2>().0 {
        pixel.copy_from_slice(&pair[..2]);
    }
}
