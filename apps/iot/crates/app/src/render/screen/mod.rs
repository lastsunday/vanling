//! The screen's renderer: pages over the colour, the backlight, and the camera feed.

mod painter;
mod repaint;

pub use self::painter::AppPainter;

use self::repaint::{repaint_due, repaint_wanted};

/// Whether the debug overlay is drawn, and therefore whether its counters earn repaints.
const OVERLAY: bool = true;

use alloc::boxed::Box;
use core::future::Future;
use core::pin::Pin;

use crate::render::RemoteSink;
use crate::render::engine::ColorOutput;
use crate::render::{Appearance, Drive, Renderer, Topic};
use crate::services::descriptor;
use crate::shared::model::{GlassBreath, GlowPattern, LightState};
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::ui::foundation::theme::Theme;
use iot_core::demand::{DemandKey, Mode};
use iot_core::drivers::camera::FrameSource;
use iot_core::drivers::media;
use iot_core::drivers::surface::{ScreenPainter, ScreenSurface};
use iot_core::ui::Layout;

/// One wired screen: the page renderer, with the camera attached when there is one.
/// Kept out of line so the two full-frame snapshots and the painter do not live in the
/// coordinator task's stack frame during the voice/recording encode chain.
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
        Box::new(AppPainter::new(OVERLAY).with_remote(remote)),
        OVERLAY,
    )
    .with_remote(remote);
    Some(match camera.take() {
        Some(taken) => Box::new(screen.with_camera(taken)),
        None => Box::new(screen),
    })
}

pub struct ScreenRenderer {
    instance: u8,
    surface: Box<dyn ScreenSurface>,
    remote: Option<&'static dyn RemoteSink>,
    topics: [Topic; 1],
    color: ColorOutput,
    /// The breath the glass draws, from the frame's composition.
    breath: Option<GlassBreath>,
    page: Option<PageId>,
    painter: Box<dyn ScreenPainter>,
    overlay: bool,
    /// The newest frame the state published: what a paint from here would draw.
    last_snapshot: Option<FrameSnapshot>,
    /// The frame the glass actually holds. A repaint is judged against this, not against the
    /// newest one, or a change the floor turned away is folded into the baseline and never drawn.
    shown: Option<FrameSnapshot>,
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
    /// Test seam: the wanted bits the lane reports, instead of the process-global one.
    #[cfg(test)]
    wanted: Option<u8>,
    /// Test seam: the browser picture generation, instead of the process-global frame.
    #[cfg(test)]
    remote_generation: u32,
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
            surface,
            remote: None,
            topics: [Topic::Frame],
            color: ColorOutput::new(),
            breath: None,
            page: None,
            painter,
            overlay,
            last_snapshot: None,
            shown: None,
            last_repaint_ms: 0,
            camera_period_ms: 0,
            camera_live: false,
            remote_only: false,
            remote_shown: None,
            #[cfg(test)]
            wanted: None,
            #[cfg(test)]
            remote_generation: 0,
        }
    }

    pub fn with_camera(mut self, camera: Box<dyn FrameSource + Send>) -> Self {
        self.surface.attach_camera(camera);
        self
    }

    pub fn with_remote(mut self, remote: &'static dyn RemoteSink) -> Self {
        self.remote = Some(remote);
        self
    }

    /// The colour under the page: the page's own ground, else the breath's sample, else the
    /// theme's paper. The backlight is the frame's own setting and never follows the breath.
    fn present(&mut self, now_ms: u32) {
        let Some(snapshot) = self.last_snapshot else {
            return;
        };
        let step = self.surface.repaint_step();
        let color = self
            .page
            .and_then(|page| descriptor(page).ground())
            .or_else(|| snapshot.glass_breath.map(|breath| breath.at(now_ms).color))
            .unwrap_or_else(|| Theme::of(snapshot.theme).ground.rgb888());
        self.color.ground(&mut *self.surface, step, color);
        self.surface.set_backlight(snapshot.backlight.level());
    }

    /// Whether the glass still has a glow to step or a failed colour write to retry.
    fn drive(&self) -> Drive {
        if self.color.retrying() {
            return Drive::TimeDriven;
        }
        match self.breath {
            Some(breath) if breath.pattern != GlowPattern::Steady => Drive::TimeDriven,
            _ => Drive::Idle,
        }
    }

    fn paint_last(&mut self, now_ms: u32) {
        if let Some(snapshot) = self.last_snapshot
            && self.surface.repaint(&mut *self.painter, &snapshot, false)
        {
            self.shown = Some(snapshot);
            self.last_repaint_ms = now_ms;
        }
    }

    /// Paints the newest frame when its turn has come. Answers whether a frame was painted.
    fn paint_due(&mut self, now_ms: u32, force: bool) -> bool {
        let Some(latest) = self.last_snapshot else {
            return false;
        };
        let since = u64::from(now_ms.wrapping_sub(self.last_repaint_ms));
        let due = force
            || self
                .shown
                .as_ref()
                .is_none_or(|prev| repaint_due(prev.page, prev, &latest, since, self.overlay));
        if !due {
            return false;
        }
        if !self.surface.repaint(&mut *self.painter, &latest, true) {
            return false;
        }
        self.shown = Some(latest);
        self.last_repaint_ms = now_ms;
        true
    }

    /// Whether a frame is wanted that the glass does not hold yet: a filled repaint floor must
    /// not park the loop, because the diff will not offer that frame again.
    fn owed(&self) -> bool {
        let (Some(latest), Some(shown)) = (self.last_snapshot, self.shown) else {
            return false;
        };
        latest != shown && repaint_wanted(shown.page, &shown, &latest, self.overlay)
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
        let page_changed = self.page != Some(frame.page);
        let breath_changed = self.breath != frame.glass_breath;
        let theme_changed = self
            .last_snapshot
            .is_some_and(|prev| prev.theme != frame.theme);
        let backlight_changed = self
            .last_snapshot
            .is_some_and(|prev| prev.backlight != frame.backlight);
        self.breath = frame.glass_breath;
        let camera = frame.demand.claim(DemandKey::CAMERA);
        self.camera_period_ms = camera.period_ms;
        let live = self.media_live();
        // Handing the buffer back belongs to this side of the boundary: a chain left
        // running would overwrite every fill after it a row at a time, and the surface
        // cannot tell a demand the page withdrew from one an application never made.
        if !camera.mode.is_collecting() && !live {
            self.surface.release_camera();
        }
        self.last_snapshot = Some(*frame);
        self.page = Some(frame.page);
        let was = self.color.demand();
        self.color
            .set_demand(frame.demand.claim(DemandKey::DISPLAY).mode);
        // A demand that starts collecting again owes the glass the frame the dark swallowed.
        let woke = was.is_collecting() != self.color.demand().is_collecting();
        match self.color.demand() {
            Mode::Off => {
                self.surface.set_backlight_ceiling(0);
                self.color.stop_breath();
                return Drive::Idle;
            }
            Mode::OnChange => self
                .surface
                .set_backlight_ceiling(LightState::ON_DEMAND_BACKLIGHT_PCT),
            Mode::Continuous => self.surface.set_backlight_ceiling(100),
        }
        if page_changed || breath_changed || backlight_changed || woke || theme_changed {
            self.color.forget_color();
            self.present(now_ms);
        }
        if !live && !self.is_camera_page() {
            self.paint_due(now_ms, page_changed || theme_changed);
        }
        if self.is_camera_page() || live || frame.animating() || self.owed() {
            return Drive::TimeDriven;
        }
        self.drive()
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
        self.surface.flush()
    }

    fn on_appearance(&mut self, appearance: Appearance<'_>, now_ms: u32) -> Drive {
        match appearance {
            Appearance::Frame(frame) => self.on_frame(frame, now_ms),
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
        let mut snapshot_requested = self
            .remote
            .is_some_and(|remote| remote.take_snapshot_request(self.instance));
        let bits = self.wanted_bits();
        let live = bits & (media::WANT_VIDEO | media::WANT_REMOTE) != 0;
        let released = self.camera_live && !live;
        self.camera_live = live;
        if bits & media::WANT_VIDEO != 0 {
            self.remote_only = false;
            if let Some(snapshot) = self.last_snapshot.as_ref() {
                self.surface.paint_camera(
                    u64::from(now_ms),
                    self.camera_period_ms,
                    &mut *self.painter,
                    snapshot,
                );
            }
            return Drive::TimeDriven;
        }
        if bits & media::WANT_REMOTE != 0 {
            let generation = self.remote_generation();
            let entered = !self.remote_only || snapshot_requested;
            self.remote_only = true;
            // The browser's picture is event-driven: one paint per frame, none between.
            if (entered || self.remote_shown != Some(generation))
                && let Some(snapshot) = self.last_snapshot.as_ref()
                && self.surface.paint_camera(
                    u64::from(now_ms),
                    self.camera_period_ms,
                    &mut *self.painter,
                    snapshot,
                )
            {
                self.remote_shown = Some(generation);
            }
            return Drive::Idle;
        }
        self.remote_only = false;
        if self.is_camera_page() {
            let Some(snapshot) = self.last_snapshot.as_ref() else {
                return Drive::TimeDriven;
            };
            self.surface.paint_camera(
                u64::from(now_ms),
                self.camera_period_ms,
                &mut *self.painter,
                snapshot,
            );
            return Drive::TimeDriven;
        }
        if released {
            // The lane had the buffer: hand it back before the page's fill, or the surface
            // refuses the colour and the page is never drawn.
            self.surface.release_camera();
            self.color.forget_color();
            self.present(now_ms);
            self.paint_due(now_ms, true);
            snapshot_requested = false;
        }
        // A frame the floor turned away is owed to the glass, and no later diff will offer it.
        self.paint_due(now_ms, snapshot_requested);
        if self.breath.is_some() {
            self.present(now_ms);
            self.paint_last(now_ms);
        } else if self.color.retrying() {
            self.present(now_ms);
        }
        if self.owed()
            || self
                .last_snapshot
                .as_ref()
                .is_some_and(FrameSnapshot::animating)
        {
            return Drive::TimeDriven;
        }
        self.drive()
    }
}

#[cfg(test)]
mod tests;
