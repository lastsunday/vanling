//! Snapshot renderer: publishes state snapshots to scene views without rasterising pixels or
//! driving a physical panel. Used when `page-model` is compiled without `raster`; zero work
//! when no remote view holds demand.

use crate::render::RemoteSink;
use crate::render::{Appearance, Drive, Renderer, Topic};
use crate::services::descriptor;
use crate::shared::pages::layer::Repaint;
use crate::shared::snapshot::{FrameOverrides, FrameSnapshot};
use crate::shared::surface::{self, footer_changed};
use iot_core::drivers::surface::FpsSource;
use iot_core::stats::windowed_rate;
use iot_core::ui::panel::{PANEL_COLUMNS, PANEL_ROWS};
use iot_core::ui::{Layout, PaintScreen, Presentation};

const FPS_WINDOW_MS: u32 = 500;

pub(crate) struct SnapshotRenderer {
    instance: u8,
    remote: &'static dyn RemoteSink,
    topics: [Topic; 1],
    last: Option<FrameSnapshot>,
    layout: Layout,
    measure: Option<surface::Measure>,
    fps: u8,
    fps_frames: u32,
    fps_anchor_ms: Option<u32>,
}

pub(crate) fn build(
    instance: u8,
    remote: &'static dyn RemoteSink,
) -> Option<alloc::boxed::Box<dyn Renderer>> {
    Some(alloc::boxed::Box::new(SnapshotRenderer {
        instance,
        remote,
        topics: [Topic::Frame],
        last: None,
        layout: Layout::EMPTY,
        measure: None,
        fps: 0,
        fps_frames: 0,
        fps_anchor_ms: None,
    }))
}

impl SnapshotRenderer {
    /// Only fields the current page or its footer draws earn a scene patch. Volatile service
    /// counters, uptime and diagnostics still update `last`, and arrive in the next baseline
    /// when navigation or another visible change asks for one.
    fn visible_changed(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
        let page = descriptor(next.page);
        // Only the debug overlay page draws its body from `debug`; the default scroll
        // descriptor uses `PageOrOverlay` as a physical repaint hint, not a scene patch.
        let overlay = matches!(page.repaints, Repaint::Overlay);
        let page_moved = prev.page != next.page
            || prev.lang != next.lang
            || prev.theme != next.theme
            || prev.backed != next.backed
            || prev.sensors != next.sensors
            || prev.timezone != next.timezone
            || prev.clock_write != next.clock_write
            || prev.sntp_server != next.sntp_server
            || prev.sntp_sync != next.sntp_sync
            || prev.glow != next.glow
            || prev.backlight != next.backlight
            || !prev.pages.draws_eq(next.page, &next.pages);
        let repaint = match page.repaints {
            Repaint::Page => page_moved,
            Repaint::PageOrOverlay => overlay || page_moved,
            repaint => repaint.due(prev, next, overlay),
        };
        prev.page != next.page
            || prev.lang != next.lang
            || prev.theme != next.theme
            || prev.debug != next.debug
            || prev.fps != next.fps
            || prev.fps_source != next.fps_source
            || footer_changed(prev, next)
            || repaint
    }

    fn advance_fps(&mut self, now_ms: u32) -> bool {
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
    }

    fn drive(&self) -> Drive {
        if self.fps_anchor_ms.is_some() || self.fps != 0 {
            Drive::TimeDriven
        } else {
            Drive::Idle
        }
    }

    fn offer(&mut self, snapshot: &FrameSnapshot, now_ms: u32, count_frame: bool) {
        if !self.remote.has_demand(self.instance) {
            self.measure = None;
            self.reset_fps();
            return;
        }
        if count_frame {
            self.record_frame(now_ms);
        }
        let presentation = Presentation::physical(PANEL_COLUMNS as u16, PANEL_ROWS as u16);
        let screen = PaintScreen {
            theme: snapshot.theme,
            fps: self.fps,
            fps_source: FpsSource::Remote,
            debug: true,
            ..PaintScreen::default()
        };
        // The declaration tree is ~24 KiB. Reallocating it while a scene baseline is live
        // fragments the C6 heap until even the 4 KiB encoding buffer cannot be placed.
        let measure = self
            .measure
            .get_or_insert_with(|| surface::Measure::new(screen, presentation));
        measure.measure_into(
            snapshot,
            descriptor(snapshot.page).view(),
            screen,
            presentation,
            &mut self.layout,
        );
        self.remote.offer_snapshot_with_pixels(
            self.instance,
            snapshot,
            None,
            FrameOverrides {
                fps: Some(self.fps),
                fps_source: Some(FpsSource::Remote),
                debug: Some(true),
                ..FrameOverrides::default()
            },
        );
    }
}

impl Renderer for SnapshotRenderer {
    fn topics(&self) -> &[Topic] {
        &self.topics
    }

    fn layout(&self) -> Option<Layout> {
        Some(self.layout)
    }

    fn flush<'a>(
        &'a mut self,
    ) -> Option<core::pin::Pin<alloc::boxed::Box<dyn core::future::Future<Output = ()> + 'a>>> {
        None
    }

    fn on_appearance(&mut self, appearance: Appearance<'_>, now_ms: u32) -> Drive {
        match appearance {
            Appearance::Frame(frame) => {
                let changed = self
                    .last
                    .as_ref()
                    .is_none_or(|prev| Self::visible_changed(prev, frame));
                self.last = Some(*frame);
                if changed {
                    self.offer(frame, now_ms, true);
                }
            }
            Appearance::Display(_) | Appearance::Surface { .. } | Appearance::Demand(_) => {}
        }
        self.drive()
    }

    fn step(&mut self, now_ms: u32) -> Drive {
        let fps_changed = self.advance_fps(now_ms);
        let requested = self.remote.take_snapshot_request(self.instance);
        if !self.remote.has_demand(self.instance) {
            self.measure = None;
            self.reset_fps();
            return Drive::Idle;
        }
        if (requested || fps_changed)
            && let Some(snapshot) = self.last
        {
            self.offer(&snapshot, now_ms, false);
        }
        self.drive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::route::PageId;
    use core::cell::Cell;
    use iot_core::ui::ThemeId;

    struct TestRemote {
        demand: Cell<bool>,
        requested: Cell<bool>,
        offers: Cell<u32>,
        debug: Cell<bool>,
        fps: Cell<u8>,
        fps_source: Cell<FpsSource>,
    }

    impl RemoteSink for TestRemote {
        fn offer_frame(&self, _frame: iot_core::drivers::capture::CapturedFrame<'_>) {}

        fn has_demand(&self, _screen_id: u8) -> bool {
            self.demand.get()
        }

        fn take_snapshot_request(&self, _screen_id: u8) -> bool {
            self.requested.replace(false)
        }

        fn offer_snapshot_with_pixels(
            &self,
            _screen_id: u8,
            _snapshot: &FrameSnapshot,
            _pixels: Option<iot_core::remote::ScenePixels<'_>>,
            overrides: FrameOverrides,
        ) {
            self.offers.set(self.offers.get() + 1);
            self.debug.set(overrides.debug.unwrap_or(false));
            self.fps.set(overrides.fps.unwrap_or(0));
            self.fps_source
                .set(overrides.fps_source.unwrap_or(FpsSource::Panel));
        }
    }

    fn remote() -> &'static TestRemote {
        Box::leak(Box::new(TestRemote {
            demand: Cell::new(true),
            requested: Cell::new(false),
            offers: Cell::new(0),
            debug: Cell::new(false),
            fps: Cell::new(0),
            fps_source: Cell::new(FpsSource::Panel),
        }))
    }

    fn snapshot() -> FrameSnapshot {
        FrameSnapshot {
            page: PageId::Menu,
            theme: ThemeId::Light,
            ..Default::default()
        }
    }

    #[test]
    fn scene_only_publishes_the_same_layout_raster_paint_would_use() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let frame = snapshot();
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(remote.offers.get(), 1);

        let layout = renderer.layout().expect("scene-only layout");
        let presentation = Presentation::physical(PANEL_COLUMNS as u16, PANEL_ROWS as u16);
        let mut expected = Layout::EMPTY;
        surface::measure_into(
            &frame,
            descriptor(frame.page).view(),
            PaintScreen {
                theme: frame.theme,
                debug: true,
                ..PaintScreen::default()
            },
            presentation,
            &mut expected,
        );
        assert_eq!(layout.page(), frame.page.code());
        assert_eq!(layout, expected);
        assert!(layout.tags().next().is_some());
        assert!(
            remote.debug.get(),
            "scene-only snapshots draw the debug overlay"
        );
        assert_eq!(
            remote.fps_source.get(),
            FpsSource::Remote,
            "scene snapshots are remote output"
        );
    }

    #[test]
    fn scene_only_input_page_measures_and_publishes_the_debug_overlay() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let frame = FrameSnapshot {
            page: PageId::Input,
            ..Default::default()
        };
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        let layout = renderer.layout().expect("scene-only layout");
        assert_eq!(layout.page(), PageId::Input.code());
        assert_ne!(layout, Layout::EMPTY);
        assert!(remote.debug.get(), "the Input body is gated on debug");
    }

    #[test]
    fn scene_only_fps_tracks_snapshot_updates_and_settles_to_zero() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let mut frame = snapshot();
        frame.page = PageId::Server;
        assert_eq!(
            renderer.on_appearance(Appearance::Frame(&frame), 0),
            Drive::TimeDriven,
            "a measured window keeps stepping until it settles"
        );
        frame.server.heap_free = frame.server.heap_free.wrapping_sub(1);
        assert_eq!(
            renderer.on_appearance(Appearance::Frame(&frame), 100),
            Drive::TimeDriven
        );
        assert_eq!(remote.offers.get(), 2);

        assert_eq!(renderer.step(500), Drive::TimeDriven);
        assert_eq!(remote.offers.get(), 3, "the window publishes its rate");
        assert_eq!(remote.fps.get(), 4);

        assert_eq!(renderer.step(1_000), Drive::Idle);
        assert_eq!(remote.offers.get(), 4, "an idle window drops the rate");
        assert_eq!(remote.fps.get(), 0);

        assert_eq!(renderer.step(1_500), Drive::Idle);
        assert_eq!(
            remote.offers.get(),
            4,
            "a settled rate does not keep patching"
        );
    }

    #[test]
    fn scene_only_fresh_demand_starts_at_zero_fps() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let mut frame = snapshot();
        frame.page = PageId::Server;
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        frame.server.heap_free = frame.server.heap_free.wrapping_sub(1);
        renderer.on_appearance(Appearance::Frame(&frame), 100);
        renderer.step(500);
        assert_eq!(remote.fps.get(), 4);

        remote.demand.set(false);
        renderer.step(600);
        remote.demand.set(true);
        remote.requested.set(true);
        renderer.step(1_000);
        assert_eq!(remote.fps.get(), 0, "a detached renderer keeps no rate");
    }

    #[test]
    fn scene_only_keeps_the_last_layout_while_idle_and_refreshes_it_on_navigation() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let menu = snapshot();
        renderer.on_appearance(Appearance::Frame(&menu), 0);
        let menu_layout = renderer.layout().expect("layout");
        assert_eq!(menu_layout.page(), menu.page.code());

        let mut input = menu;
        input.page = PageId::Input;
        renderer.on_appearance(Appearance::Frame(&input), 0);
        let input_layout = renderer.layout().expect("layout");
        assert_eq!(input_layout.page(), input.page.code());
        assert_ne!(menu_layout, input_layout);

        remote.demand.set(false);
        let mut other = input;
        other.page = PageId::Server;
        renderer.on_appearance(Appearance::Frame(&other), 0);
        assert_eq!(remote.offers.get(), 2, "no demand offers nothing");
        assert_eq!(
            renderer.layout().expect("layout"),
            input_layout,
            "no demand skips layout work and keeps the last geometry"
        );

        remote.demand.set(true);
        remote.requested.set(true);
        renderer.step(0);
        assert_eq!(remote.offers.get(), 3);
        assert_eq!(
            renderer.layout().expect("layout").page(),
            other.page.code(),
            "a snapshot request refreshes the stored layout from the latest frame"
        );
    }

    #[test]
    fn scene_only_patches_only_what_the_page_and_footer_draw() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let mut frame = snapshot();
        frame.status.clock = Some(crate::shared::model::TimeOfDay {
            hour: 12,
            minute: 34,
            second: 0,
        });
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(remote.offers.get(), 1);

        let mut volatile = frame;
        volatile.server.heap_free = volatile.server.heap_free.wrapping_sub(1);
        volatile.server.served += 1;
        volatile.server.ws_tx_bytes += 1;
        volatile.server.ws_tx_messages += 1;
        volatile.diagnostics.cpu_load = Some(42);
        volatile.uptime_secs += 1;
        volatile.actions += 1;
        volatile.dropped_intents += 1;
        volatile.status.clock = Some(crate::shared::model::TimeOfDay {
            hour: 12,
            minute: 34,
            second: 1,
        });
        renderer.on_appearance(Appearance::Frame(&volatile), 0);
        assert_eq!(
            remote.offers.get(),
            1,
            "off-page volatile fields wait for a visible change"
        );

        frame = volatile;
        frame.uptime_secs += 1;
        frame.status.upload = !frame.status.upload;
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(remote.offers.get(), 2, "footer arrows earn a patch");

        frame.status.clock = Some(crate::shared::model::TimeOfDay {
            hour: 12,
            minute: 35,
            second: 0,
        });
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(remote.offers.get(), 3, "a new footer minute earns a patch");

        frame.page = PageId::Input;
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(remote.offers.get(), 4, "navigation earns a baseline");
    }

    #[test]
    fn scene_only_patches_volatile_fields_the_active_page_draws() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let mut frame = snapshot();
        frame.page = PageId::Server;
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(remote.offers.get(), 1);

        frame.server.heap_free = frame.server.heap_free.wrapping_sub(1);
        frame.uptime_secs += 1;
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(
            remote.offers.get(),
            2,
            "the Server page draws its heap reading"
        );
    }

    #[test]
    fn scene_only_ignores_volatile_records_of_pages_not_drawn() {
        let remote = remote();
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let menu = snapshot();
        renderer.on_appearance(Appearance::Frame(&menu), 0);
        assert_eq!(remote.offers.get(), 1);

        let mut unseen = menu;
        unseen.pages.server_page.revealed = true;
        unseen.pages.toast.open = true;
        unseen.pages.widgets.spinning = true;
        renderer.on_appearance(Appearance::Frame(&unseen), 0);
        assert_eq!(
            remote.offers.get(),
            1,
            "records only another page draws wait until it is shown"
        );

        let mut scrolled = unseen;
        scrolled.pages.scroll.areas[0].offset = 12;
        renderer.on_appearance(Appearance::Frame(&scrolled), 0);
        assert_eq!(
            remote.offers.get(),
            2,
            "the active page's scroll frame always draws"
        );

        let mut widgets = scrolled;
        widgets.page = PageId::Widgets;
        renderer.on_appearance(Appearance::Frame(&widgets), 0);
        assert_eq!(
            remote.offers.get(),
            3,
            "navigation brings the page's own record"
        );
        widgets.pages.widgets.spinner = 1;
        renderer.on_appearance(Appearance::Frame(&widgets), 0);
        assert_eq!(
            remote.offers.get(),
            4,
            "the shown widget record earns a patch"
        );
    }

    #[test]
    fn no_demand_does_no_layout_work_until_a_snapshot_is_requested() {
        let remote = remote();
        remote.demand.set(false);
        let mut renderer = build(0, remote).expect("snapshot renderer");
        let frame = snapshot();
        renderer.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(remote.offers.get(), 0);
        assert_eq!(renderer.layout(), Some(Layout::EMPTY));

        remote.demand.set(true);
        remote.requested.set(true);
        renderer.step(0);
        assert_eq!(remote.offers.get(), 1);
        assert_eq!(
            renderer.layout().expect("layout after demand").page(),
            frame.page.code()
        );
    }
}
