//! Output sinks behind one logical screen: the physical panel and the remote pixel views.
//! Both follow the display state; neither is allowed to own the raster producer.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::any::Any;
use core::future::Future;
use core::pin::Pin;

use crate::render::RemoteSink;
use crate::shared::model::{DisplayState, LightState};
use crate::shared::snapshot::{FrameOverrides, FrameSnapshot};
use iot_core::demand::Mode;
use iot_core::drivers::capture::{CaptureRegistry, CaptureSink, CapturedFrame};
use iot_core::drivers::surface::{
    FrameDamage, ScreenContext, ScreenFrameInfo, ScreenPainter, ScreenSurface, ScreenTarget,
};
use iot_core::light::Rgb;
use iot_core::remote::ScenePixels;
use iot_core::ui::Layout;

/// The physical panel output sink behind one logical screen. Detaching the panel or choosing
/// `RemoteOnly` only lowers this sink: the logical screen's raster and remote views continue.
pub(super) struct PanelSink {
    enabled: bool,
    ceiling: Option<u8>,
}

impl PanelSink {
    pub(super) const fn new() -> Self {
        Self {
            enabled: true,
            ceiling: None,
        }
    }

    /// Applies runtime panel presence, policy and local demand. Answers whether the panel just
    /// became active and so owes the glass a fresh frame.
    pub(super) fn sync(
        &mut self,
        surface: Option<&mut (dyn ScreenSurface + '_)>,
        display: DisplayState,
        demand: Mode,
    ) -> bool {
        let enabled = display.outputs(demand, false).panel;
        let woke = enabled && !self.enabled && surface.is_some();
        let enabled = enabled && surface.is_some();
        self.enabled = enabled;
        let ceiling = if enabled {
            match demand {
                Mode::Off => 0,
                Mode::OnChange => LightState::ON_DEMAND_BACKLIGHT_PCT,
                Mode::Continuous => 100,
            }
        } else {
            0
        };
        if self.ceiling != Some(ceiling) {
            self.ceiling = Some(ceiling);
            if let Some(surface) = surface {
                surface.set_backlight_ceiling(ceiling);
            }
        }
        woke
    }

    pub(super) fn present(&self, surface: Option<&mut (dyn ScreenSurface + '_)>, level: u8) {
        if self.enabled
            && let Some(surface) = surface
        {
            surface.set_backlight(level);
        }
    }

    pub(super) fn flush_frame<'a>(
        &self,
        surface: Option<&'a mut (dyn ScreenSurface + 'static)>,
        painter: &'a mut dyn ScreenPainter,
        snapshot: &'a dyn core::any::Any,
    ) -> Option<Pin<Box<dyn Future<Output = ()> + 'a>>> {
        if !self.enabled {
            return None;
        }
        surface?.flush_frame(painter, snapshot)
    }
}

struct HubCapture(&'static dyn RemoteSink);

impl CaptureSink for HubCapture {
    fn frame(&mut self, frame: CapturedFrame<'_>) {
        self.0.offer_frame(frame);
    }
}

/// Feeds one rasterised frame to the remote pixel sinks (mirror capture and scene pixels)
/// without letting the painter know they exist.
struct PlannedFrame {
    screen_id: u8,
    width: usize,
    height: usize,
    ground: Option<Rgb>,
    need_frame: bool,
    capture_wanted: bool,
    remote_wanted: bool,
}

pub(super) struct RemoteOutput {
    inner: Box<dyn ScreenPainter>,
    remote: &'static dyn RemoteSink,
    overlay: bool,
    capture: CaptureRegistry,
    /// Full panel picture reassembled from strips only while a remote view or capture needs it.
    frame: Vec<u8>,
    planned: Option<PlannedFrame>,
    frame_stale: bool,
}

fn copy_damaged_band(
    dest: &mut [u8],
    src: &[u8],
    width: usize,
    height: usize,
    band_top: usize,
    damage: FrameDamage,
) {
    let stride = width * 2;
    let band_rows = if width == 0 { 0 } else { src.len() / stride };
    if damage.is_full() {
        let offset = band_top * stride;
        let len = src.len().min(dest.len().saturating_sub(offset));
        if len > 0 {
            dest[offset..offset + len].copy_from_slice(&src[..len]);
        }
        return;
    }
    for rect in damage.rects() {
        let x0 = usize::from(rect.x).min(width);
        let x1 = usize::from(rect.right()).min(width);
        let y0 = usize::from(rect.y).max(band_top);
        let y1 = usize::from(rect.bottom())
            .min(band_top + band_rows)
            .min(height);
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let row_bytes = (x1 - x0) * 2;
        for y in y0..y1 {
            let src_start = (y - band_top) * stride + x0 * 2;
            let dst_start = y * stride + x0 * 2;
            dest[dst_start..dst_start + row_bytes]
                .copy_from_slice(&src[src_start..src_start + row_bytes]);
        }
    }
}

impl RemoteOutput {
    pub(super) fn new(
        inner: Box<dyn ScreenPainter>,
        remote: &'static dyn RemoteSink,
        overlay: bool,
    ) -> Self {
        let mut capture = CaptureRegistry::new();
        capture.install(Box::new(HubCapture(remote)));
        Self {
            inner,
            remote,
            overlay,
            capture,
            frame: Vec::new(),
            planned: None,
            frame_stale: true,
        }
    }

    fn context_overrides(&self, context: ScreenContext, ground: Option<Rgb>) -> FrameOverrides {
        FrameOverrides {
            ground: Some(ground),
            fps: Some(context.fps),
            fps_source: Some(context.fps_source),
            debug: Some(self.overlay),
            ..FrameOverrides::default()
        }
    }
}

impl ScreenPainter for RemoteOutput {
    fn begin_frame(
        &mut self,
        info: ScreenFrameInfo,
        context: ScreenContext,
        snapshot: &dyn Any,
    ) -> Option<FrameDamage> {
        let full_len = info.width.saturating_mul(info.height).saturating_mul(2);
        let capture_wanted = iot_core::drivers::capture::wanted(info.screen_id);
        let remote_wanted = self.remote.has_demand(info.screen_id);
        let need_frame = info.strip_rows < info.height && (capture_wanted || remote_wanted);
        if need_frame && (self.frame_stale || self.frame.len() != full_len) {
            self.inner.reset();
        }
        let damage = self.inner.begin_frame(info, context, snapshot)?;
        if need_frame && self.frame.len() != full_len {
            self.frame.resize(full_len, 0);
        }
        if !need_frame {
            self.frame_stale = true;
        }
        self.planned = Some(PlannedFrame {
            screen_id: info.screen_id,
            width: info.width,
            height: info.height,
            ground: info.ground,
            need_frame,
            capture_wanted,
            remote_wanted,
        });
        Some(damage)
    }

    fn end_frame(&mut self, context: ScreenContext, snapshot: &dyn Any) {
        self.inner.end_frame(context, snapshot);
        let Some(plan) = self.planned.take() else {
            return;
        };
        if !plan.need_frame {
            return;
        }
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            return;
        };
        let damage = self.inner.damage();
        let pixels = &self.frame[..];
        if plan.capture_wanted {
            self.capture.deliver(CapturedFrame {
                screen_id: plan.screen_id,
                frame: pixels,
                width: plan.width,
                height: plan.height,
                damage,
                at_ms: embassy_time::Instant::now().as_millis(),
            });
        }
        if plan.remote_wanted {
            self.remote.offer_snapshot_with_pixels(
                plan.screen_id,
                frame,
                Some(ScenePixels {
                    pixels,
                    width: plan.width,
                    height: plan.height,
                }),
                self.context_overrides(context, plan.ground),
            );
        }
        self.frame_stale = false;
    }

    fn paint(&mut self, target: ScreenTarget<'_>, context: ScreenContext, snapshot: &dyn Any) {
        let screen_id = target.screen_id;
        let width = target.width;
        let height = target.height;
        let band_top = target.band_top;
        let ground = target.ground;
        let camera = target.camera;
        let band_rows = if width == 0 {
            0
        } else {
            target.frame.len() / (width * 2)
        };
        let banded = band_top != 0 || target.frame.len() < width * height * 2;
        let final_band = !banded || band_top + band_rows >= height;
        let capture_wanted = iot_core::drivers::capture::wanted(screen_id);
        let remote_wanted = self.remote.has_demand(screen_id);
        let need_frame = banded && (capture_wanted || remote_wanted);
        if self.planned.is_some() {
            self.inner.paint(
                ScreenTarget {
                    screen_id,
                    frame: &mut *target.frame,
                    width,
                    height,
                    band_top,
                    ground,
                    camera,
                },
                context,
                snapshot,
            );
            if let Some(plan) = self.planned.as_ref().filter(|plan| plan.need_frame) {
                let damage = self.inner.damage();
                copy_damaged_band(
                    &mut self.frame,
                    target.frame,
                    plan.width,
                    plan.height,
                    band_top,
                    damage,
                );
            }
            return;
        }
        if need_frame && self.frame.len() != width * height * 2 {
            self.frame.resize(width * height * 2, 0);
        }
        self.inner.paint(
            ScreenTarget {
                screen_id,
                frame: &mut *target.frame,
                width,
                height,
                band_top,
                ground,
                camera,
            },
            context,
            snapshot,
        );
        let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() else {
            return;
        };
        if !banded {
            if capture_wanted {
                self.capture.deliver(CapturedFrame {
                    screen_id,
                    frame: &*target.frame,
                    width,
                    height,
                    damage: self.inner.damage(),
                    at_ms: embassy_time::Instant::now().as_millis(),
                });
            }
            if remote_wanted {
                self.remote.offer_snapshot_with_pixels(
                    screen_id,
                    frame,
                    Some(ScenePixels {
                        pixels: &*target.frame,
                        width,
                        height,
                    }),
                    self.context_overrides(context, ground),
                );
            }
            self.frame_stale = true;
            return;
        }
        if need_frame {
            let offset = band_top * width * 2;
            let len = target.frame.len();
            if offset + len <= self.frame.len() {
                self.frame[offset..offset + len].copy_from_slice(&target.frame[..len]);
            }
        }
        if !final_band {
            return;
        }
        if need_frame {
            self.frame_stale = false;
        }
        let pixels = if need_frame {
            &self.frame[..]
        } else {
            &target.frame[..]
        };
        if capture_wanted {
            self.capture.deliver(CapturedFrame {
                screen_id,
                frame: pixels,
                width,
                height,
                damage: self.inner.damage(),
                at_ms: embassy_time::Instant::now().as_millis(),
            });
        }
        if remote_wanted && need_frame {
            self.remote.offer_snapshot_with_pixels(
                screen_id,
                frame,
                Some(ScenePixels {
                    pixels,
                    width,
                    height,
                }),
                self.context_overrides(context, ground),
            );
        }
    }

    fn paint_camera(
        &mut self,
        target: ScreenTarget<'_>,
        readout: iot_core::drivers::camera::CameraSnapshot,
        context: ScreenContext,
        snapshot: &dyn Any,
    ) {
        let screen_id = target.screen_id;
        let width = target.width;
        let height = target.height;
        let band_top = target.band_top;
        let ground = target.ground;
        let raw_camera = target.camera;
        let band_rows = if width == 0 {
            0
        } else {
            target.frame.len() / (width * 2)
        };
        let banded = band_top != 0 || target.frame.len() < width * height * 2;
        let final_band = !banded || band_top + band_rows >= height;
        let capture_wanted = iot_core::drivers::capture::wanted(screen_id);
        let remote_wanted = self.remote.has_demand(screen_id);
        let need_frame = banded && (capture_wanted || (remote_wanted && raw_camera.is_none()));
        if need_frame && self.frame.len() != width * height * 2 {
            self.frame.resize(width * height * 2, 0);
        }
        if !banded
            && remote_wanted
            && let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>()
        {
            let offered = raw_camera.map_or_else(
                || ScenePixels {
                    pixels: &*target.frame,
                    width,
                    height,
                },
                |camera| ScenePixels {
                    pixels: camera.pixels,
                    width: camera.width,
                    height: camera.height,
                },
            );
            self.remote.offer_snapshot_with_pixels(
                screen_id,
                frame,
                Some(offered),
                FrameOverrides {
                    ground: Some(Some(Rgb(0, 0, 0))),
                    fps: Some(context.fps),
                    fps_source: Some(context.fps_source),
                    debug: Some(self.overlay),
                    camera: Some(readout),
                    ..FrameOverrides::default()
                },
            );
        }
        self.inner.paint_camera(
            ScreenTarget {
                screen_id,
                frame: &mut *target.frame,
                width,
                height,
                band_top,
                ground,
                camera: raw_camera,
            },
            readout,
            context,
            snapshot,
        );
        if banded {
            if need_frame {
                let offset = band_top * width * 2;
                let len = target.frame.len();
                if offset + len <= self.frame.len() {
                    self.frame[offset..offset + len].copy_from_slice(&target.frame[..len]);
                }
            }
            if !final_band {
                return;
            }
        }
        if capture_wanted {
            let pixels = if need_frame {
                &self.frame[..]
            } else {
                &target.frame[..]
            };
            self.capture.deliver(CapturedFrame {
                screen_id,
                frame: pixels,
                width,
                height,
                damage: self.inner.damage(),
                at_ms: embassy_time::Instant::now().as_millis(),
            });
        }
        if banded
            && remote_wanted
            && let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>()
        {
            let pixels = if let Some(camera) = raw_camera {
                ScenePixels {
                    pixels: camera.pixels,
                    width: camera.width,
                    height: camera.height,
                }
            } else if need_frame {
                ScenePixels {
                    pixels: &self.frame[..],
                    width,
                    height,
                }
            } else {
                ScenePixels {
                    pixels: &*target.frame,
                    width,
                    height,
                }
            };
            // The resource is the raw camera picture; the browser re-applies the same page ink
            // from the snapshot instead of inheriting a double-painted overlay.
            self.remote.offer_snapshot_with_pixels(
                screen_id,
                frame,
                Some(pixels),
                FrameOverrides {
                    ground: Some(Some(Rgb(0, 0, 0))),
                    fps: Some(context.fps),
                    fps_source: Some(context.fps_source),
                    debug: Some(self.overlay),
                    camera: Some(readout),
                    ..FrameOverrides::default()
                },
            );
        }
    }

    fn paint_footer(
        &mut self,
        target: ScreenTarget<'_>,
        context: ScreenContext,
        snapshot: &dyn Any,
        overwritten: bool,
    ) -> bool {
        self.inner
            .paint_footer(target, context, snapshot, overwritten)
    }

    fn damage(&self) -> iot_core::drivers::surface::FrameDamage {
        self.inner.damage()
    }

    fn keeps_frame(&mut self, snapshot: &dyn Any) -> bool {
        self.inner.keeps_frame(snapshot)
    }

    fn layout(&self) -> Option<Layout> {
        self.inner.layout()
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.planned = None;
        self.frame_stale = true;
    }
}
