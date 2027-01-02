//! The screen's renderer: pages over the colour, the backlight, and the camera feed.

mod offscreen;
mod output;
mod painter;
mod repaint;

pub use self::painter::AppPainter;

use self::offscreen::OffscreenSurface;
use self::output::{PanelSink, RemoteOutput};
use self::repaint::{repaint_due_mode, repaint_wanted_mode};

/// Whether the debug overlay is drawn, and therefore whether its counters earn repaints.
const OVERLAY: bool = true;

use alloc::boxed::Box;
use alloc::rc::Rc;
use core::future::Future;
use core::pin::Pin;

use crate::render::RemoteSink;
use crate::render::engine::ColorOutput;
use crate::render::{Appearance, Drive, Renderer, Topic};
use crate::services::descriptor;
use crate::shared::model::{
    DisplayOutputs, DisplayState, GlassBreath, GlowPattern, LocalMediaKind,
};
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::ui::foundation::theme::Theme;
use iot_core::demand::{DemandKey, Mode};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::media;
use iot_core::drivers::surface::{FpsSource, ScreenPainter, ScreenSurface};
use iot_core::ui::Layout;

#[derive(Clone, Copy, Default)]
struct FrameChanges {
    page: bool,
    breath: bool,
    theme: bool,
    backlight: bool,
}

impl FrameChanges {
    fn any(self) -> bool {
        self.page || self.breath || self.theme || self.backlight
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetKind {
    Panel,
    Offscreen,
}

/// One wired screen: the page renderer, with the camera attached when there is one.
/// Kept out of line so the two full-frame snapshots and the painter do not live in the
/// coordinator task's stack frame during the voice/recording encode chain.
#[cfg(any(feature = "panel", test))]
#[inline(never)]
pub(crate) fn build(
    instance: u8,
    surface: Box<dyn ScreenSurface>,
    camera: &mut Option<Box<dyn FrameSource + Send>>,
    remote: &'static dyn RemoteSink,
) -> Option<Box<dyn Renderer>> {
    let screen = ScreenRenderer::new(
        instance,
        surface,
        Box::new(AppPainter::new(OVERLAY)),
        OVERLAY,
    )
    .with_remote(remote);
    Some(match camera.take() {
        Some(taken) => Box::new(screen.with_camera(taken)),
        None => Box::new(screen),
    })
}

/// One logical screen with no physical panel sink: rasterisation goes to a lazy offscreen
/// buffer only when a remote view asks for pixels.
#[inline(never)]
pub(crate) fn build_headless(
    instance: u8,
    remote: &'static dyn RemoteSink,
) -> Option<Box<dyn Renderer>> {
    let screen =
        ScreenRenderer::new_headless(instance, Box::new(AppPainter::new(OVERLAY)), OVERLAY)
            .with_remote(remote);
    Some(Box::new(screen))
}

pub struct ScreenRenderer {
    instance: u8,
    surface: Option<Box<dyn ScreenSurface>>,
    offscreen: OffscreenSurface,
    remote: Option<&'static dyn RemoteSink>,
    topics: [Topic; 2],
    color: ColorOutput,
    /// Device display policy and runtime panel presence. The panel sink follows this; remote
    /// views are independent.
    display: DisplayState,
    panel: PanelSink,
    last_target: Option<TargetKind>,
    /// The breath the glass draws, from the frame's composition.
    breath: Option<GlassBreath>,
    page: Option<PageId>,
    painter: Box<dyn ScreenPainter>,
    overlay: bool,
    /// The newest frame the state published: what a paint from here would draw. Shared by
    /// pointer with `shown`/`flush_snapshot`, so a painted frame is neither copied nor compared
    /// field by field again.
    last_snapshot: Option<Rc<FrameSnapshot>>,
    /// The snapshot the panel's pending paint was queued from.
    flush_snapshot: Option<Rc<FrameSnapshot>>,
    /// The frame the glass actually holds. A repaint is judged against this, not against the
    /// newest one, or a change the floor turned away is folded into the baseline and never drawn.
    shown: Option<Rc<FrameSnapshot>>,
    last_repaint_ms: u32,
    /// The cadence the last snapshot's camera claim asked for, passed through to the
    /// surface rather than read there.
    camera_period_ms: u32,
    /// The media lane held the surface on the previous pass; its release owes the page a paint.
    camera_live: bool,
    /// The remote-only lane last stepped; entering it owes one paint.
    remote_only: bool,
    /// The browser picture generation last drawn, so each frame paints once.
    remote_shown: Option<u32>,
    /// The local-video generation last drawn, so each decoded frame paints once.
    video_shown: u32,
    /// Whether a remote consumer held demand on the previous pass, so arriving demand owes one
    /// raster on a page that has not changed.
    remote_active: bool,
    /// Test seam: the wanted bits the lane reports, instead of the process-global one.
    #[cfg(test)]
    wanted: Option<u8>,
    /// Test seam: the browser picture generation, instead of the process-global frame.
    #[cfg(test)]
    remote_generation: u32,
    /// Test seam: the local-video frame generation, instead of the process-global slot.
    #[cfg(test)]
    video_generation: u32,
    /// Test seam: whether a capture consumer wants this screen, instead of the process-global
    /// mirror demand.
    #[cfg(test)]
    capture_demand: bool,
}

/// Pointer identity first: steady animation shares the painted snapshot, so the 5 KB field
/// comparison only runs when a held-back frame actually differs.
fn same_frame(left: &Rc<FrameSnapshot>, right: &Rc<FrameSnapshot>) -> bool {
    Rc::ptr_eq(left, right) || left.as_ref() == right.as_ref()
}

fn same_frame_opt(left: Option<&Rc<FrameSnapshot>>, right: Option<&Rc<FrameSnapshot>>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => same_frame(left, right),
        (None, None) => true,
        _ => false,
    }
}

impl ScreenRenderer {
    pub fn new(
        instance: u8,
        surface: Box<dyn ScreenSurface>,
        painter: Box<dyn ScreenPainter>,
        overlay: bool,
    ) -> Self {
        Self {
            instance,
            surface: Some(surface),
            offscreen: OffscreenSurface::new(instance),
            remote: None,
            topics: [Topic::Frame, Topic::Display],
            color: ColorOutput::new(),
            display: DisplayState {
                panel_present: true,
                ..DisplayState::default()
            },
            panel: PanelSink::new(),
            last_target: None,
            breath: None,
            page: None,
            painter,
            overlay,
            last_snapshot: None,
            flush_snapshot: None,
            shown: None,
            last_repaint_ms: 0,
            camera_period_ms: 0,
            camera_live: false,
            remote_only: false,
            remote_shown: None,
            remote_active: false,
            video_shown: 0,
            #[cfg(test)]
            wanted: None,
            #[cfg(test)]
            remote_generation: 0,
            #[cfg(test)]
            video_generation: 0,
            #[cfg(test)]
            capture_demand: false,
        }
    }

    pub fn new_headless(instance: u8, painter: Box<dyn ScreenPainter>, overlay: bool) -> Self {
        let mut renderer = Self::new(instance, Box::new(NoPanel), painter, overlay);
        renderer.surface = None;
        renderer.display.panel_present = false;
        renderer.panel = PanelSink::new();
        renderer
    }

    #[cfg(any(feature = "panel", test))]
    pub fn with_camera(mut self, camera: Box<dyn FrameSource + Send>) -> Self {
        if let Some(surface) = self.surface.as_mut() {
            surface.attach_camera(camera);
        } else {
            log::warn!("[CAM] no panel surface to attach the camera to");
        }
        self
    }

    pub fn with_remote(mut self, remote: &'static dyn RemoteSink) -> Self {
        self.remote = Some(remote);
        self.painter = Box::new(RemoteOutput::new(
            core::mem::replace(&mut self.painter, Box::new(NoPanel)),
            remote,
            self.overlay,
        ));
        self
    }

    /// The colour under the page: the page's own ground, else the breath's sample, else the
    /// theme's paper. The backlight is the frame's own setting and never follows the breath;
    /// only an enabled panel sink sees it.
    fn present(&mut self, now_ms: u32, outputs: DisplayOutputs) {
        let Some(snapshot) = self.last_snapshot.as_ref() else {
            return;
        };
        let color = self
            .page
            .and_then(|page| descriptor(page).ground())
            .or_else(|| snapshot.glass_breath.map(|breath| breath.at(now_ms).color))
            .unwrap_or_else(|| Theme::of(snapshot.theme).ground.rgb888());
        let target = self.target_kind(outputs);
        if self.last_target != target {
            // The other target holds a different frame, so neither surface may continue from the
            // painter's last diff.
            self.painter.reset();
            if target == Some(TargetKind::Offscreen) {
                self.offscreen.invalidate();
            } else {
                self.offscreen.release();
            }
            self.color.forget_color();
            self.last_target = target;
        }
        match target {
            Some(TargetKind::Panel) => {
                let Some(surface) = self.surface.as_deref_mut() else {
                    return;
                };
                let step = surface.repaint_step();
                self.color.ground(surface, step, color);
                self.panel
                    .present(Some(surface), snapshot.backlight.level());
            }
            Some(TargetKind::Offscreen) => {
                self.color.ground(&mut self.offscreen, 0, color);
            }
            None => {}
        }
    }

    /// The demand and resolved output sinks for one frame. A logical screen with no panel wired
    /// cannot drive the panel sink even if state still claims a panel is present.
    fn demand_outputs(&self, frame: &FrameSnapshot) -> (Mode, DisplayOutputs) {
        let local = frame.demand.claim(DemandKey::DISPLAY).mode;
        let remote = self.remote_demand();
        let display = if self.surface.is_some() {
            self.display
        } else {
            DisplayState {
                panel_present: false,
                ..self.display
            }
        };
        (
            display.raster_mode(local, remote),
            display.outputs(local, remote),
        )
    }

    fn current_demand(&self) -> (Mode, DisplayOutputs) {
        let Some(frame) = self.last_snapshot.as_ref() else {
            return (Mode::Off, DisplayOutputs::default());
        };
        self.demand_outputs(frame)
    }

    fn target_kind(&self, outputs: DisplayOutputs) -> Option<TargetKind> {
        if outputs.panel && self.surface.is_some() {
            Some(TargetKind::Panel)
        } else if outputs.remote {
            Some(TargetKind::Offscreen)
        } else {
            None
        }
    }

    /// Whether the glass still has a glow to step or a failed colour write to retry.
    fn drive(&self) -> Drive {
        if self.color.retrying() || self.offscreen.driving() {
            return Drive::TimeDriven;
        }
        match self.breath {
            Some(breath) if breath.pattern != GlowPattern::Steady => Drive::TimeDriven,
            _ => Drive::Idle,
        }
    }

    fn remote_snapshot_overrides(&self) -> crate::shared::snapshot::FrameOverrides {
        crate::shared::snapshot::FrameOverrides {
            fps: Some(self.offscreen.fps()),
            fps_source: Some(FpsSource::Remote),
            debug: Some(self.overlay),
            ..Default::default()
        }
    }

    fn paint_last(&mut self, now_ms: u32, outputs: DisplayOutputs) {
        let Some(snapshot) = self.last_snapshot.as_ref() else {
            return;
        };
        let painted = match self.target_kind(outputs) {
            Some(TargetKind::Panel) => {
                let Some(surface) = self.surface.as_deref_mut() else {
                    return;
                };
                surface.repaint(&mut *self.painter, snapshot.as_ref(), false)
            }
            Some(TargetKind::Offscreen) => self.offscreen.repaint_at(
                &mut *self.painter,
                snapshot.as_ref(),
                false,
                now_ms,
                true,
            ),
            None => false,
        };
        if painted {
            self.shown = Some(Rc::clone(snapshot));
            self.flush_snapshot = Some(Rc::clone(snapshot));
            self.last_repaint_ms = now_ms;
            if snapshot.page == PageId::Video {
                self.video_shown = self.current_video_generation();
            }
        }
    }

    /// Paints the newest frame when its turn has come. Answers whether a frame was painted.
    fn paint_due(
        &mut self,
        now_ms: u32,
        force: bool,
        outputs: DisplayOutputs,
        count_frame: bool,
    ) -> bool {
        let Some(latest) = self.last_snapshot.as_ref() else {
            return false;
        };
        if !outputs.any() {
            return false;
        }
        let (raster, _) = self.current_demand();
        let since = u64::from(now_ms.wrapping_sub(self.last_repaint_ms));
        let due = force
            || self.shown.as_ref().is_none_or(|prev| {
                repaint_due_mode(
                    prev.page,
                    prev.as_ref(),
                    latest.as_ref(),
                    since,
                    self.overlay,
                    raster,
                )
            });
        if !due {
            return false;
        }
        let video_generation = self.current_video_generation();
        let painted = match self.target_kind(outputs) {
            Some(TargetKind::Panel) => {
                let Some(surface) = self.surface.as_deref_mut() else {
                    return false;
                };
                surface.repaint(&mut *self.painter, latest.as_ref(), true)
            }
            Some(TargetKind::Offscreen) => self.offscreen.repaint_at(
                &mut *self.painter,
                latest.as_ref(),
                true,
                now_ms,
                count_frame,
            ),
            None => false,
        };
        if !painted {
            return false;
        }
        self.shown = Some(Rc::clone(latest));
        self.flush_snapshot = Some(Rc::clone(latest));
        self.last_repaint_ms = now_ms;
        if latest.page == PageId::Video {
            self.video_shown = video_generation;
        }
        true
    }

    /// Whether a frame is wanted that the glass does not hold yet: a filled repaint floor must
    /// not park the loop, because the diff will not offer that frame again.
    fn owed(&self, outputs: DisplayOutputs) -> bool {
        let (Some(latest), Some(shown)) = (self.last_snapshot.as_ref(), self.shown.as_ref()) else {
            return false;
        };
        if !outputs.any() {
            return false;
        }
        let (raster, _) = self.current_demand();
        !same_frame(latest, shown)
            && repaint_wanted_mode(
                shown.page,
                shown.as_ref(),
                latest.as_ref(),
                self.overlay,
                raster,
            )
    }

    fn is_camera_page(&self) -> bool {
        self.page
            .is_some_and(|page| descriptor(page).camera_frames())
    }

    fn wanted_bits(&self) -> u8 {
        #[cfg(test)]
        {
            self.wanted.unwrap_or_else(media::wanted)
        }
        #[cfg(not(test))]
        {
            media::wanted()
        }
    }

    /// Whether a browser session owns the surface. The lane, not the product's page, decides
    /// whether frames are produced and shown.
    fn media_live(&self) -> bool {
        self.wanted_bits() & (media::WANT_VIDEO | media::WANT_REMOTE) != 0
    }

    fn remote_generation(&self) -> u32 {
        #[cfg(test)]
        {
            self.remote_generation
        }
        #[cfg(not(test))]
        {
            media::remote().map(|frame| frame.generation()).unwrap_or(0)
        }
    }

    fn current_video_generation(&self) -> u32 {
        #[cfg(test)]
        {
            self.video_generation
        }
        #[cfg(not(test))]
        {
            media::video_generation()
        }
    }

    /// The local video page is showing its own decoded frames.
    fn is_video_page(&self) -> bool {
        self.last_snapshot.as_ref().is_some_and(|snapshot| {
            snapshot.page == PageId::Video
                && snapshot.local_media.kind == LocalMediaKind::Video
                && snapshot.local_media.is_busy()
        })
    }

    /// A video page with a running decoder owes repeated renders as frames arrive.
    fn video_running(&self) -> bool {
        self.is_video_page()
            && self
                .last_snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.local_media.paused)
    }

    /// Test seam: makes the local-video slot report `generation` without publishing a frame.
    #[cfg(test)]
    fn set_video_generation(&mut self, generation: u32) {
        self.video_generation = generation;
    }

    /// Test seam: makes the lane read as `bits` without touching the process-global state.
    #[cfg(test)]
    fn set_wanted(&mut self, bits: u8) {
        self.wanted = Some(bits);
    }

    /// Test seam: makes the browser picture report `generation` without publishing one.
    #[cfg(test)]
    fn set_remote_generation(&mut self, generation: u32) {
        self.remote_generation = generation;
    }

    fn on_frame(&mut self, frame: &FrameSnapshot, now_ms: u32) -> Drive {
        self.on_frame_shared(Rc::new(*frame), now_ms)
    }

    fn on_frame_shared(&mut self, frame: Rc<FrameSnapshot>, now_ms: u32) -> Drive {
        let changes = FrameChanges {
            page: self.page != Some(frame.page),
            breath: self.breath != frame.glass_breath,
            theme: self
                .last_snapshot
                .as_ref()
                .is_some_and(|prev| prev.theme != frame.theme),
            backlight: self
                .last_snapshot
                .as_ref()
                .is_some_and(|prev| prev.backlight != frame.backlight),
        };
        self.breath = frame.glass_breath;
        self.camera_period_ms = frame.demand.claim(DemandKey::CAMERA).period_ms;
        self.page = Some(frame.page);
        self.last_snapshot = Some(frame);
        self.settle_frame(now_ms, changes)
    }

    fn on_display(&mut self, display: DisplayState, now_ms: u32) -> Drive {
        if self.display == display {
            return Drive::Idle;
        }
        self.display = display;
        if self.last_snapshot.is_none() {
            return Drive::Idle;
        }
        self.settle_frame(now_ms, FrameChanges::default())
    }

    /// Applies the frame in `last_snapshot`: releases the camera when nothing consumes it,
    /// syncs panel, colour and target, paints if the frame owes pixels, and reports whether
    /// the renderer still wants time.
    fn settle_frame(&mut self, now_ms: u32, changes: FrameChanges) -> Drive {
        let live = self.media_live();
        let Some((camera_collecting, frame_outputs)) = self.last_snapshot.as_ref().map(|frame| {
            (
                frame.demand.claim(DemandKey::CAMERA).mode.is_collecting(),
                self.demand_outputs(frame).1,
            )
        }) else {
            return Drive::Idle;
        };
        // Handing the buffer back belongs to this side of the boundary: a chain left
        // running would overwrite every fill after it a row at a time, and the surface
        // cannot tell a demand the page withdrew from one an application never made. A page's
        // camera claim with no panel or remote output has no consumer either.
        let camera_wanted = live || (camera_collecting && frame_outputs.any());
        if let Some(surface) = self.surface.as_deref_mut()
            && !camera_wanted
        {
            surface.release_camera();
        }
        let display = self.display;
        let local = self.last_snapshot.as_ref().map_or(Mode::Off, |frame| {
            frame.demand.claim(DemandKey::DISPLAY).mode
        });
        let (raster, outputs) = self.current_demand();
        let was_raster = self.color.demand().is_collecting();
        let panel_woke = self.panel.sync(self.surface.as_deref_mut(), display, local);
        self.color.set_demand(raster);
        let target = self.target_kind(outputs);
        let target_changed =
            target.is_some() && self.last_target.is_some_and(|prev| Some(prev) != target);
        let remote_entered = outputs.remote && !self.remote_active;
        self.remote_active = outputs.remote;
        if !outputs.any() {
            if self.last_target == Some(TargetKind::Offscreen) {
                self.offscreen.release();
                self.painter.reset();
            }
            self.last_target = None;
            self.color.stop_breath();
            return Drive::Idle;
        }
        // The local panel waking, a target switching, or a remote consumer arriving owes the
        // frame the dark swallowed; none of these changes the logical screen.
        let woke = panel_woke || (raster.is_collecting() && !was_raster) || target_changed;
        if changes.any() || woke {
            self.color.forget_color();
            self.present(now_ms, outputs);
        }
        let video_new = self.is_video_page() && self.current_video_generation() != self.video_shown;
        if !live && !self.is_camera_page() {
            self.paint_due(
                now_ms,
                changes.page || changes.theme || woke || remote_entered || video_new,
                outputs,
                true,
            );
        }
        if self.is_camera_page()
            || (live && self.surface.is_some())
            || self.video_running()
            || self
                .last_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.animating())
            || self.owed(outputs)
        {
            return Drive::TimeDriven;
        }
        self.drive()
    }

    fn remote_demand(&self) -> bool {
        self.remote
            .is_some_and(|remote| remote.has_demand(self.instance))
            || {
                #[cfg(test)]
                {
                    self.capture_demand
                }
                #[cfg(not(test))]
                {
                    iot_core::drivers::capture::wanted(self.instance)
                }
            }
    }
}

/// A placeholder painter for the brief window while `with_remote` swaps the real one in.
struct NoPanel;

impl iot_core::drivers::surface::RgbLight for NoPanel {
    fn set_rgb(&mut self, _color: iot_core::light::Rgb) -> bool {
        true
    }
}

impl iot_core::drivers::camera::CameraTarget for NoPanel {
    fn paint_camera(
        &mut self,
        _now_ms: u64,
        _period_ms: u32,
        _painter: &mut dyn ScreenPainter,
        _snapshot: &dyn core::any::Any,
    ) -> bool {
        false
    }

    fn attach_camera(&mut self, _camera: Box<dyn FrameSource + Send>) {}
}

impl ScreenSurface for NoPanel {
    fn repaint(
        &mut self,
        _painter: &mut dyn ScreenPainter,
        _snapshot: &dyn core::any::Any,
        _force: bool,
    ) -> bool {
        false
    }
}

impl ScreenPainter for NoPanel {
    fn paint(
        &mut self,
        _target: iot_core::drivers::surface::ScreenTarget<'_>,
        _context: iot_core::drivers::surface::ScreenContext,
        _snapshot: &dyn core::any::Any,
    ) {
    }

    fn paint_camera(
        &mut self,
        _target: iot_core::drivers::surface::ScreenTarget<'_>,
        _readout: iot_core::drivers::camera::CameraSnapshot,
        _context: iot_core::drivers::surface::ScreenContext,
        _snapshot: &dyn core::any::Any,
    ) {
    }
}

impl Renderer for ScreenRenderer {
    fn topics(&self) -> &[Topic] {
        &self.topics
    }

    fn layout(&self) -> Option<Layout> {
        self.painter.layout()
    }

    fn flush<'a>(&'a mut self) -> Option<Pin<Box<dyn Future<Output = ()> + 'a>>> {
        let Self {
            panel,
            surface,
            painter,
            flush_snapshot,
            shown,
            last_snapshot,
            ..
        } = self;
        let snapshot = flush_snapshot
            .as_deref()
            .or(shown.as_deref())
            .or(last_snapshot.as_deref())?;
        panel.flush_frame(surface.as_deref_mut(), painter.as_mut(), snapshot)
    }

    fn on_appearance(&mut self, appearance: Appearance<'_>, now_ms: u32) -> Drive {
        match appearance {
            Appearance::Frame(frame) => self.on_frame(frame, now_ms),
            Appearance::Display(display) => self.on_display(display, now_ms),
            Appearance::Surface { .. } => {
                debug_assert!(false, "the screen draws frames, not a lamp's colour");
                Drive::Idle
            }
            Appearance::Demand(_) => {
                debug_assert!(false, "the screen reads the demand from its frame");
                Drive::Idle
            }
        }
    }

    fn on_appearance_shared(
        &mut self,
        appearance: Appearance<'_>,
        shared: Option<&Rc<FrameSnapshot>>,
        now_ms: u32,
    ) -> Drive {
        match appearance {
            Appearance::Frame(frame) => match shared {
                Some(shared) => self.on_frame_shared(Rc::clone(shared), now_ms),
                None => self.on_frame(frame, now_ms),
            },
            Appearance::Display(display) => self.on_display(display, now_ms),
            Appearance::Surface { .. } => {
                debug_assert!(false, "the screen draws frames, not a lamp's colour");
                Drive::Idle
            }
            Appearance::Demand(_) => {
                debug_assert!(false, "the screen reads the demand from its frame");
                Drive::Idle
            }
        }
    }

    fn step(&mut self, now_ms: u32) -> Drive {
        self.offscreen.advance_fps(now_ms);
        let mut snapshot_requested = self
            .remote
            .is_some_and(|remote| remote.take_snapshot_request(self.instance));
        let bits = self.wanted_bits();
        let live = bits & (media::WANT_VIDEO | media::WANT_REMOTE) != 0;
        let released = self.camera_live && !live;
        self.camera_live = live;
        if bits & media::WANT_VIDEO != 0 {
            self.remote_only = false;
            self.offscreen.pause_fps();
            if let Some(snapshot) = self.last_snapshot.as_ref()
                && let Some(surface) = self.surface.as_deref_mut()
            {
                self.flush_snapshot = Some(Rc::clone(snapshot));
                surface.paint_camera(
                    u64::from(now_ms),
                    self.camera_period_ms,
                    &mut *self.painter,
                    snapshot.as_ref(),
                );
            }
            return if self.surface.is_some() {
                Drive::TimeDriven
            } else {
                Drive::Idle
            };
        }
        if bits & media::WANT_REMOTE != 0 {
            let generation = self.remote_generation();
            let entered = !self.remote_only || snapshot_requested;
            self.remote_only = true;
            self.offscreen.pause_fps();
            // The browser's picture is event-driven: one paint per frame, none between.
            if entered || self.remote_shown != Some(generation) {
                if let Some(snapshot) = self.last_snapshot.as_ref()
                    && let Some(surface) = self.surface.as_deref_mut()
                {
                    self.flush_snapshot = Some(Rc::clone(snapshot));
                    if surface.paint_camera(
                        u64::from(now_ms),
                        self.camera_period_ms,
                        &mut *self.painter,
                        snapshot.as_ref(),
                    ) {
                        self.remote_shown = Some(generation);
                    }
                } else if snapshot_requested
                    && let Some(snapshot) = self.last_snapshot.as_ref()
                    && let Some(remote) = self.remote
                    && self.remote_demand()
                {
                    let overrides = self.remote_snapshot_overrides();
                    remote.offer_snapshot_with_pixels(
                        self.instance,
                        snapshot.as_ref(),
                        None,
                        overrides,
                    );
                    self.remote_shown = Some(generation);
                }
            }
            return Drive::Idle;
        }
        self.remote_only = false;
        if released {
            // The lane had the buffer: hand it back before the page's fill, or the surface
            // refuses the colour and the page is never drawn.
            if let Some(surface) = self.surface.as_deref_mut() {
                surface.release_camera();
            }
            self.color.forget_color();
        }
        let (_, outputs) = self.current_demand();
        if !outputs.any() {
            self.remote_active = false;
            self.offscreen.pause_fps();
            if self.last_target == Some(TargetKind::Offscreen) {
                self.offscreen.release();
                self.painter.reset();
            }
            self.last_target = None;
            return Drive::Idle;
        }
        let remote_entered = outputs.remote && !self.remote_active;
        self.remote_active = outputs.remote;
        if self.is_camera_page() {
            self.offscreen.pause_fps();
            let Some(snapshot) = self.last_snapshot.as_ref() else {
                return Drive::TimeDriven;
            };
            // The sensor preview belongs to a live local panel; remote pixel views still pull
            // the camera path without flushing it to a dark panel. A screen with no surface has
            // no camera buffer, so a requested snapshot still publishes the projected tree.
            if outputs.panel || outputs.remote {
                if let Some(surface) = self.surface.as_deref_mut() {
                    self.flush_snapshot = Some(Rc::clone(snapshot));
                    surface.paint_camera(
                        u64::from(now_ms),
                        self.camera_period_ms,
                        &mut *self.painter,
                        snapshot.as_ref(),
                    );
                    return Drive::TimeDriven;
                }
                if snapshot_requested
                    && outputs.remote
                    && let Some(remote) = self.remote
                {
                    let overrides = self.remote_snapshot_overrides();
                    remote.offer_snapshot_with_pixels(
                        self.instance,
                        snapshot.as_ref(),
                        None,
                        overrides,
                    );
                }
            }
            return Drive::Idle;
        }
        let initial_remote = remote_entered && !snapshot_requested;
        let video_new = self.is_video_page() && self.current_video_generation() != self.video_shown;
        let mut painted = false;
        if released {
            self.present(now_ms, outputs);
            painted |= self.paint_due(now_ms, true, outputs, true);
            snapshot_requested = false;
        }
        // A frame the floor turned away is owed to the glass, and no later diff will offer it.
        // A repaint of the snapshot already on the offscreen target is only the debug footer
        // catching up (for example while an FPS window settles), so it does not count as output.
        let count_frame = !same_frame_opt(self.shown.as_ref(), self.last_snapshot.as_ref());
        painted |= self.paint_due(
            now_ms,
            snapshot_requested || initial_remote || video_new,
            outputs,
            count_frame,
        );
        if !painted
            && self.offscreen.fps_pending()
            && matches!(self.target_kind(outputs), Some(TargetKind::Offscreen))
            && !self.owed(outputs)
        {
            self.paint_due(now_ms, true, outputs, false);
        }
        if self.breath.is_some() {
            self.present(now_ms, outputs);
            self.paint_last(now_ms, outputs);
        } else if self.color.retrying() {
            self.present(now_ms, outputs);
        }
        if self.video_running()
            || self.owed(outputs)
            || self
                .last_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.animating())
        {
            return Drive::TimeDriven;
        }
        self.drive()
    }
}

#[cfg(test)]
mod tests;
