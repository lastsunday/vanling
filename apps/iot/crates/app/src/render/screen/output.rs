//! Output sinks behind one logical screen: the physical panel and the remote pixel views.
//! Both follow the display state; neither is allowed to own the raster producer.

use alloc::boxed::Box;
use core::any::Any;
use core::future::Future;
use core::pin::Pin;

use crate::render::RemoteSink;
use crate::shared::model::{DisplayState, LightState};
use crate::shared::snapshot::{FrameOverrides, FrameSnapshot};
use iot_core::demand::Mode;
use iot_core::drivers::capture::{CaptureRegistry, CaptureSink, CapturedFrame};
use iot_core::drivers::surface::{ScreenContext, ScreenPainter, ScreenSurface, ScreenTarget};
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

    pub(super) fn flush<'a>(
        &self,
        surface: Option<&'a mut (dyn ScreenSurface + 'static)>,
    ) -> Option<Pin<Box<dyn Future<Output = ()> + 'a>>> {
        if !self.enabled {
            return None;
        }
        surface?.flush()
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
pub(super) struct RemoteOutput {
    inner: Box<dyn ScreenPainter>,
    remote: &'static dyn RemoteSink,
    overlay: bool,
    capture: CaptureRegistry,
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
    fn paint(&mut self, target: ScreenTarget<'_>, context: ScreenContext, snapshot: &dyn Any) {
        let screen_id = target.screen_id;
        let width = target.width;
        let height = target.height;
        let ground = target.ground;
        self.inner.paint(
            ScreenTarget {
                screen_id,
                frame: &mut *target.frame,
                width,
                height,
                ground,
            },
            context,
            snapshot,
        );
        if let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>() {
            if iot_core::drivers::capture::wanted(screen_id) {
                self.capture.deliver(CapturedFrame {
                    screen_id,
                    frame: target.frame,
                    width,
                    height,
                    damage: self.inner.damage(),
                    at_ms: embassy_time::Instant::now().as_millis(),
                });
            }
            if self.remote.has_demand(screen_id) {
                self.remote.offer_snapshot_with_pixels(
                    screen_id,
                    frame,
                    Some(ScenePixels {
                        pixels: target.frame,
                        width,
                        height,
                    }),
                    self.context_overrides(context, ground),
                );
            }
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
        let ground = target.ground;
        if let Some(frame) = snapshot.downcast_ref::<FrameSnapshot>()
            && self.remote.has_demand(screen_id)
        {
            // The resource is the raw camera picture; the browser re-applies the same page ink
            // from the snapshot instead of inheriting a double-painted overlay.
            self.remote.offer_snapshot_with_pixels(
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
                ground,
            },
            readout,
            context,
            snapshot,
        );
        if iot_core::drivers::capture::wanted(screen_id) {
            self.capture.deliver(CapturedFrame {
                screen_id,
                frame: target.frame,
                width,
                height,
                damage: self.inner.damage(),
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
    }
}
