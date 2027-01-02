use super::*;
use crate::shared::model::{
    DisplayPolicy, DisplayState, FilePath, LocalMediaKind, LocalMediaState,
};
use crate::shared::snapshot::FrameSnapshot;
use crate::state::LightState;
use alloc::rc::Rc;
use core::any::Any;
use core::cell::RefCell;
use iot_core::demand::{Claim, EffectiveDemand, Priority};
use iot_core::drivers::camera::{
    CameraCounters, CameraSnapshot, CameraTarget, FrameAdvance, FrameSource, WindowGeometry,
};
use iot_core::drivers::media::{WANT_REMOTE, WANT_VIDEO};
use iot_core::drivers::surface::{FpsSource, RgbLight, ScreenContext, ScreenTarget};
use iot_core::light::Rgb;
use iot_core::ui::ThemeId;

struct NullPainter;

struct RequestingRemote {
    requested: core::cell::Cell<bool>,
    offers: core::cell::Cell<u32>,
    frames: core::cell::Cell<u32>,
    pixels: core::cell::Cell<Option<(usize, usize, usize)>>,
    demand: core::cell::Cell<bool>,
    fps: core::cell::Cell<u8>,
    fps_source: core::cell::Cell<FpsSource>,
}

impl RequestingRemote {
    fn new() -> Self {
        Self {
            requested: core::cell::Cell::new(false),
            offers: core::cell::Cell::new(0),
            frames: core::cell::Cell::new(0),
            pixels: core::cell::Cell::new(None),
            demand: core::cell::Cell::new(true),
            fps: core::cell::Cell::new(0),
            fps_source: core::cell::Cell::new(FpsSource::Panel),
        }
    }
}

impl crate::render::RemoteSink for RequestingRemote {
    fn offer_frame(&self, _frame: iot_core::drivers::capture::CapturedFrame<'_>) {
        self.frames.set(self.frames.get() + 1);
    }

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
        pixels: Option<iot_core::remote::ScenePixels<'_>>,
        overrides: crate::shared::snapshot::FrameOverrides,
    ) {
        self.offers.set(self.offers.get() + 1);
        self.fps.set(overrides.fps.unwrap_or(0));
        self.fps_source
            .set(overrides.fps_source.unwrap_or(FpsSource::Panel));
        if let Some(pixels) = pixels {
            self.pixels
                .set(Some((pixels.width, pixels.height, pixels.pixels.len())));
        }
    }
}

impl ScreenPainter for NullPainter {
    fn paint(&mut self, _target: ScreenTarget<'_>, _context: ScreenContext, _snapshot: &dyn Any) {}

    fn paint_camera(
        &mut self,
        _target: ScreenTarget<'_>,
        _readout: CameraSnapshot,
        _context: ScreenContext,
        _snapshot: &dyn Any,
    ) {
    }
}

struct ScreenState {
    attempts: u32,
    fills: u32,
    failures_remaining: u32,
    color: Rgb,
    backlight: u8,
    ceiling: u8,
    camera_paints: u32,
    camera_releases: u32,
    flushes: u32,
    camera_period: u32,
    camera: bool,
    /// The camera owns the frame, so a fill and a page repaint are both refused.
    owner_camera: bool,
    paints: u32,
    painted: Option<FrameSnapshot>,
}

struct FakeScreen(Rc<RefCell<ScreenState>>);

impl FakeScreen {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(ScreenState {
            attempts: 0,
            fills: 0,
            failures_remaining: 0,
            color: Rgb(0, 0, 0),
            backlight: 100,
            ceiling: 100,
            camera_paints: 0,
            camera_releases: 0,
            flushes: 0,
            camera_period: 0,
            camera: false,
            owner_camera: false,
            paints: 0,
            painted: None,
        })))
    }

    fn handle(&self) -> Rc<RefCell<ScreenState>> {
        Rc::clone(&self.0)
    }
}

impl RgbLight for FakeScreen {
    fn set_rgb(&mut self, color: Rgb) -> bool {
        let mut screen = self.0.borrow_mut();
        screen.attempts += 1;
        if screen.owner_camera {
            return true;
        }
        if screen.failures_remaining > 0 {
            screen.failures_remaining -= 1;
            return false;
        }
        screen.fills += 1;
        screen.color = color;
        true
    }
}

impl ScreenSurface for FakeScreen {
    fn set_backlight(&mut self, level_pct: u8) {
        let mut screen = self.0.borrow_mut();
        screen.backlight = level_pct.min(screen.ceiling);
    }

    fn set_backlight_ceiling(&mut self, level_pct: u8) {
        let mut screen = self.0.borrow_mut();
        screen.ceiling = level_pct;
        screen.backlight = screen.backlight.min(level_pct);
    }

    fn repaint_step(&self) -> u8 {
        0
    }

    fn flush<'a>(
        &'a mut self,
    ) -> Option<core::pin::Pin<Box<dyn core::future::Future<Output = ()> + 'a>>> {
        self.0.borrow_mut().flushes += 1;
        Some(Box::pin(core::future::ready(())))
    }

    fn repaint(
        &mut self,
        _painter: &mut dyn ScreenPainter,
        snapshot: &dyn Any,
        _force: bool,
    ) -> bool {
        let mut screen = self.0.borrow_mut();
        if screen.owner_camera {
            return false;
        }
        screen.paints += 1;
        screen.painted = snapshot.downcast_ref::<FrameSnapshot>().copied();
        true
    }
}

impl CameraTarget for FakeScreen {
    fn paint_camera(
        &mut self,
        _now_ms: u64,
        period_ms: u32,
        _painter: &mut dyn ScreenPainter,
        _snapshot: &dyn Any,
    ) -> bool {
        let mut screen = self.0.borrow_mut();
        screen.camera_paints += 1;
        screen.camera_period = period_ms;
        screen.owner_camera = true;
        true
    }

    fn attach_camera(&mut self, _camera: Box<dyn FrameSource + Send>) {
        self.0.borrow_mut().camera = true;
    }

    fn release_camera(&mut self) {
        let mut screen = self.0.borrow_mut();
        screen.camera_releases += 1;
        screen.owner_camera = false;
    }
}

fn frame_on(page: PageId, display: Mode) -> FrameSnapshot {
    let mut demand = EffectiveDemand::default();
    demand.set(
        DemandKey::DISPLAY,
        Claim::new(display, 0, Priority::Primary),
    );
    FrameSnapshot {
        demand,
        page,
        ..FrameSnapshot::default()
    }
}

fn frame_asked(display: Mode) -> FrameSnapshot {
    frame_on(PageId::Input, display)
}

fn frame_collecting(page: PageId, period_ms: u32) -> FrameSnapshot {
    let mut demand = EffectiveDemand::default();
    demand.set(
        DemandKey::DISPLAY,
        Claim::new(Mode::Continuous, 0, Priority::Primary),
    );
    demand.set(
        DemandKey::CAMERA,
        Claim::new(Mode::Continuous, period_ms, Priority::Primary),
    );
    FrameSnapshot {
        demand,
        page,
        ..FrameSnapshot::default()
    }
}

fn frame_with_breath(page: PageId, breath: Option<GlassBreath>) -> FrameSnapshot {
    FrameSnapshot {
        glass_breath: breath,
        ..frame_on(page, Mode::Continuous)
    }
}

fn video_frame(paused: bool) -> FrameSnapshot {
    let path = FilePath::parse("clips/loop.mjpg").unwrap();
    let mut media = LocalMediaState::default();
    let generation = media.open(LocalMediaKind::Video, path);
    assert!(media.started(LocalMediaKind::Video, path, generation));
    if paused {
        assert!(media.pause());
    }
    FrameSnapshot {
        local_media: media,
        ..frame_on(PageId::Video, Mode::Continuous)
    }
}

fn renderer() -> (ScreenRenderer, Rc<RefCell<ScreenState>>) {
    let screen = FakeScreen::new();
    let state = screen.handle();
    (
        ScreenRenderer::new(0, Box::new(screen), Box::new(NullPainter), true),
        state,
    )
}

#[test]
fn a_failed_ground_write_retries_on_the_next_step() {
    let screen = FakeScreen::new();
    let state = screen.handle();
    let mut r = ScreenRenderer::new(0, Box::new(screen), Box::new(NullPainter), false);
    state.borrow_mut().failures_remaining = 1;
    assert_eq!(
        r.on_appearance(
            Appearance::Frame(&frame_on(PageId::Env, Mode::Continuous)),
            0
        ),
        Drive::TimeDriven
    );
    assert_eq!(state.borrow().fills, 0);
    assert_eq!(r.step(20), Drive::Idle);
    assert_eq!(state.borrow().attempts, 2);
    assert_eq!(state.borrow().fills, 1);
    assert_eq!(
        state.borrow().color,
        Theme::of(ThemeId::Dark).ground.rgb888()
    );
}

#[test]
fn a_page_with_no_breath_shows_its_theme_ground() {
    let (mut r, screen) = renderer();
    assert_eq!(
        r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0),
        Drive::Idle,
        "the first appearance only tells the screen what it is for"
    );
    assert_eq!(
        screen.borrow().color,
        Theme::of(ThemeId::Dark).ground.rgb888()
    );
    let fills = screen.borrow().fills;
    assert_eq!(r.step(1_000), Drive::Idle);
    assert_eq!(screen.borrow().fills, fills, "nothing is breathing");
}

#[test]
fn a_glass_breath_reaches_the_pixels_and_steps() {
    let (mut r, screen) = renderer();
    let breath = Some(GlassBreath::CALM);
    r.on_appearance(
        Appearance::Frame(&frame_with_breath(PageId::Lighting, breath)),
        0,
    );
    let fills = screen.borrow().fills;
    assert_eq!(r.step(1_000), Drive::TimeDriven);
    assert!(
        screen.borrow().fills > fills,
        "the breath the page asked for is painted"
    );
}

#[test]
fn clearing_the_breath_returns_to_the_theme_ground() {
    let (mut r, screen) = renderer();
    r.on_appearance(
        Appearance::Frame(&frame_with_breath(PageId::Env, Some(GlassBreath::CALM))),
        0,
    );
    r.on_appearance(
        Appearance::Frame(&frame_with_breath(PageId::Env, None)),
        100,
    );
    assert_eq!(
        screen.borrow().color,
        Theme::of(ThemeId::Dark).ground.rgb888()
    );
    let fills = screen.borrow().fills;
    assert_eq!(r.step(1_000), Drive::Idle);
    assert_eq!(screen.borrow().fills, fills);
}

#[test]
fn an_unlit_screen_ships_nothing() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Off)), 0);
    assert_eq!(screen.borrow().ceiling, 0, "and its backlight is off");
    let fills_before = screen.borrow().fills;

    r.step(1_000);
    r.step(1_100);

    assert_eq!(
        screen.borrow().fills,
        fills_before,
        "the breathing loop leaves through the same gate"
    );
    assert_eq!(screen.borrow().backlight, 0);
}

#[test]
fn a_dark_panel_still_paints_for_a_remote_view_without_lighting() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let (r, screen) = renderer();
    let mut r = r.with_remote(remote);
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Off)), 0);
    assert_eq!(screen.borrow().ceiling, 0);
    assert_eq!(
        r.step(1_000),
        Drive::TimeDriven,
        "the offscreen window keeps stepping until its rate settles"
    );
    assert!(remote.offers.get() > 0, "the remote consumer got pixels");
    assert_eq!(remote.fps_source.get(), FpsSource::Remote);
    assert_eq!(remote.fps.get(), 1, "the footer carries the measured rate");
    assert_eq!(r.step(1_500), Drive::Idle);
    assert_eq!(remote.fps.get(), 0, "an idle window settles back to zero");
    assert_eq!(
        screen.borrow().paints,
        0,
        "the physical panel stayed untouched"
    );
    assert_eq!(screen.borrow().backlight, 0, "the local panel stayed dark");
}

#[test]
fn a_screen_relit_after_being_dark_paints_the_frame_the_darkness_swallowed() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Off)), 0);
    r.step(1_000);
    assert_eq!(screen.borrow().fills, 0);

    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 2_000);
    r.step(2_000);
    assert_eq!(
        screen.borrow().fills,
        1,
        "the first frame after relighting is the one that matters"
    );
    assert_eq!(screen.borrow().ceiling, 100);
}

#[test]
fn a_change_the_floor_turned_away_is_painted_when_its_turn_comes() {
    let (mut r, screen) = renderer();
    let first = frame_on(PageId::Speaker, Mode::Continuous);
    r.on_appearance(Appearance::Frame(&first), 0);
    assert_eq!(screen.borrow().paints, 1, "the first frame lands");

    let mut played = first;
    played.playback.plays = 7;
    assert_eq!(
        r.on_appearance(Appearance::Frame(&played), 20),
        Drive::TimeDriven,
        "a frame held back by the floor still keeps the loop awake"
    );
    assert_eq!(
        screen.borrow().paints,
        1,
        "the page's step has not elapsed yet"
    );

    r.step(40);
    assert_eq!(
        screen.borrow().paints,
        2,
        "the held-back frame is the one owed to the glass"
    );
    assert_eq!(screen.borrow().painted, Some(played));
}

#[test]
fn a_page_that_draws_nothing_new_parks_with_the_floor_filled() {
    let screen = FakeScreen::new();
    let state = screen.handle();
    let mut r = ScreenRenderer::new(0, Box::new(screen), Box::new(NullPainter), false);
    r.on_appearance(
        Appearance::Frame(&frame_on(PageId::Env, Mode::Continuous)),
        0,
    );
    let paints = state.borrow().paints;
    let mut ticked = frame_on(PageId::Env, Mode::Continuous);
    ticked.audio.elapsed_ms = 1_234;
    assert_eq!(
        r.on_appearance(Appearance::Frame(&ticked), 20),
        Drive::Idle,
        "a drift the Env page does not draw is not an owed frame"
    );
    r.step(40);
    assert_eq!(state.borrow().paints, paints, "and it stays unpainted");
}

#[test]
fn a_dimmed_screen_is_brightness_only_and_holds_still() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::OnChange)), 0);
    assert_eq!(screen.borrow().ceiling, LightState::ON_DEMAND_BACKLIGHT_PCT);
    assert_eq!(
        screen.borrow().backlight,
        LightState::ON_DEMAND_BACKLIGHT_PCT
    );

    let fills = screen.borrow().fills;
    assert_eq!(r.step(1_000), Drive::Idle);
    assert_eq!(screen.borrow().fills, fills);
}

#[test]
fn a_light_page_grounds_the_screen_with_its_paper() {
    let (mut r, screen) = renderer();
    let mut frame = frame_on(PageId::Env, Mode::Continuous);
    frame.theme = ThemeId::Light;
    r.on_appearance(Appearance::Frame(&frame), 0);
    assert_eq!(
        screen.borrow().color,
        Theme::of(ThemeId::Light).ground.rgb888()
    );
    assert_eq!(screen.borrow().backlight, 100);
}

#[test]
fn a_page_with_its_own_ground_keeps_it_in_light() {
    for page in [PageId::Camera, PageId::Network] {
        let (mut r, screen) = renderer();
        let mut frame = frame_on(page, Mode::Continuous);
        frame.theme = ThemeId::Light;
        r.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(screen.borrow().color, Rgb(0, 0, 0), "{page:?}");
    }
}

#[test]
fn the_network_page_grounds_the_screen_black_and_still() {
    let (mut r, screen) = renderer();
    assert_eq!(
        r.on_appearance(
            Appearance::Frame(&frame_on(PageId::Network, Mode::Continuous)),
            0
        ),
        Drive::Idle,
        "a breathing light does not breathe through the page's ground"
    );
    assert_eq!(screen.borrow().color, Rgb(0, 0, 0), "the ground is black");
    assert_eq!(
        screen.borrow().backlight,
        100,
        "and the setup screen is lit to read"
    );
    let fills = screen.borrow().fills;
    assert_eq!(r.step(1_000), Drive::Idle);
    r.step(1_100);
    assert_eq!(
        screen.borrow().fills,
        fills,
        "and the loop parks instead of repainting"
    );
    assert_eq!(
        screen.borrow().backlight,
        100,
        "the backlight holds instead of ramping"
    );
}

#[test]
fn the_camera_page_grounds_the_screen_black() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);

    assert_eq!(
        r.on_appearance(
            Appearance::Frame(&frame_on(PageId::Camera, Mode::Continuous)),
            1
        ),
        Drive::TimeDriven,
        "a camera page is driven by arriving frames, not by the light"
    );
    assert_eq!(
        screen.borrow().color,
        Rgb(0, 0, 0),
        "the camera page's ground is the page's black, not the light's colour"
    );
    assert_eq!(screen.borrow().backlight, 100);
    assert_eq!(r.step(2), Drive::TimeDriven);
    assert_eq!(
        screen.borrow().camera_paints,
        1,
        "the screen pulls the next frame"
    );
}

#[test]
fn the_camera_cadence_is_handed_to_the_surface_rather_than_read_there() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_collecting(PageId::Camera, 200)), 0);
    r.step(1_000);
    assert_eq!(
        screen.borrow().camera_period,
        200,
        "the claim's cadence is the policy the page asked for"
    );
    assert_eq!(
        screen.borrow().camera_releases,
        0,
        "a collecting demand keeps the buffer"
    );
}

#[test]
fn the_camera_is_released_when_the_demand_stops_collecting() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_collecting(PageId::Camera, 0)), 0);
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 1);
    assert_eq!(
        screen.borrow().camera_releases,
        1,
        "the renderer hands the buffer back; the surface only does as it is told"
    );
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 2);
    assert_eq!(
        screen.borrow().camera_releases,
        2,
        "and it asks every snapshot, leaving the surface's own guard to make it a no-op"
    );
}

#[test]
fn leaving_the_page_that_grounds_the_screen_puts_the_paper_back() {
    let (mut r, screen) = renderer();
    r.on_appearance(
        Appearance::Frame(&frame_on(PageId::Network, Mode::Continuous)),
        0,
    );
    assert_eq!(screen.borrow().color, Rgb(0, 0, 0));

    assert_eq!(
        r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 100),
        Drive::Idle,
        "the theme's paper returns"
    );
    assert_eq!(
        screen.borrow().color,
        Theme::of(ThemeId::Dark).ground.rgb888()
    );
}

#[test]
fn the_frame_backlight_setting_reaches_the_surface() {
    let (mut r, screen) = renderer();
    let mut frame = frame_asked(Mode::Continuous);
    frame.backlight.set_pct(50);
    r.on_appearance(Appearance::Frame(&frame), 0);
    assert_eq!(
        screen.borrow().backlight,
        50,
        "the panel gets the setting itself, not the breath's"
    );
    let fills = screen.borrow().fills;
    assert_eq!(r.step(1_000), Drive::Idle);
    assert_eq!(screen.borrow().fills, fills, "a still page holds it");
}

#[test]
fn a_backlight_only_change_reaches_the_surface_without_a_breath() {
    let (mut r, screen) = renderer();
    let mut frame = frame_asked(Mode::Continuous);
    r.on_appearance(Appearance::Frame(&frame), 0);
    assert_eq!(screen.borrow().backlight, 100);

    frame.backlight.set_pct(0);
    r.on_appearance(Appearance::Frame(&frame), 100);
    assert_eq!(
        screen.borrow().backlight,
        0,
        "a dark setting is a dark panel"
    );
}

#[test]
fn a_steady_glow_paints_once_and_holds_still() {
    let (mut r, screen) = renderer();
    let mut breath = GlassBreath::CALM;
    breath.pattern = GlowPattern::Steady;
    r.on_appearance(
        Appearance::Frame(&frame_with_breath(PageId::Lighting, Some(breath))),
        0,
    );
    let fills = screen.borrow().fills;
    assert_eq!(r.step(1_000), Drive::Idle);
    assert_eq!(
        screen.borrow().fills,
        fills,
        "a steady colour does not step"
    );
}

#[test]
fn the_camera_is_attached_only_to_a_page_surface() {
    let (r, screen) = renderer();
    assert!(!screen.borrow().camera);
    let r = r.with_camera(Box::new(NullCamera));
    assert!(
        screen.borrow().camera,
        "a page surface is what a camera can write into"
    );
    assert_eq!(r.topics(), &[Topic::Frame, Topic::Display]);
}

/// The wanted bits are process-global in production; these tests inject them through
/// [`ScreenRenderer::set_wanted`] so a running test can never leak them into another.
#[test]
fn a_remote_snapshot_request_repaints_an_unchanged_page_once() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let screen = FakeScreen::new();
    let state = screen.handle();
    let mut r =
        ScreenRenderer::new(0, Box::new(screen), Box::new(NullPainter), false).with_remote(remote);
    r.on_appearance(Appearance::Frame(&frame_on(PageId::Env, Mode::OnChange)), 0);
    let paints = state.borrow().paints;
    r.step(1);
    assert_eq!(
        state.borrow().paints,
        paints,
        "an unchanged page stays parked without a request"
    );
    remote.requested.set(true);
    r.step(2);
    assert_eq!(state.borrow().paints, paints + 1);
    r.step(3);
    assert_eq!(state.borrow().paints, paints + 1);
}

#[test]
fn a_headless_snapshot_request_offers_remote_sourced_overrides() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let mut r = ScreenRenderer::new_headless(0, Box::new(NullPainter), false).with_remote(remote);
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);
    r.set_wanted(WANT_REMOTE);
    remote.requested.set(true);
    assert_eq!(r.step(1), Drive::Idle);
    assert_eq!(remote.offers.get(), 2, "the request republishes the scene");
    assert_eq!(remote.fps_source.get(), FpsSource::Remote);
    assert_eq!(remote.fps.get(), 0);
}

#[test]
fn the_lane_pulls_frames_on_a_page_that_is_not_the_camera() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);
    r.set_wanted(WANT_VIDEO);
    assert_eq!(r.step(1), Drive::TimeDriven);
    assert_eq!(
        screen.borrow().camera_paints,
        1,
        "the media lane, not the product's page, decides whether a frame is produced"
    );
}

#[test]
fn the_remote_only_lane_paints_once_per_picture_and_parks_between_them() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);
    r.set_wanted(WANT_REMOTE);
    r.set_remote_generation(0);
    assert_eq!(r.step(1), Drive::Idle);
    assert_eq!(
        screen.borrow().camera_paints,
        1,
        "entering the lane owes one picture"
    );
    assert_eq!(r.step(2), Drive::Idle);
    assert_eq!(
        screen.borrow().camera_paints,
        1,
        "no new picture between frames, no repaint"
    );
    r.set_remote_generation(1);
    assert_eq!(r.step(3), Drive::Idle);
    assert_eq!(
        screen.borrow().camera_paints,
        2,
        "a new browser picture paints once"
    );
    assert_eq!(r.step(4), Drive::Idle);
    assert_eq!(screen.borrow().camera_paints, 2);
}

#[test]
fn releasing_the_remote_only_lane_puts_the_users_page_back() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);
    r.set_wanted(WANT_REMOTE);
    r.set_remote_generation(1);
    assert_eq!(r.step(1), Drive::Idle);
    assert_eq!(screen.borrow().camera_paints, 1);

    let releases = screen.borrow().camera_releases;
    let paints = screen.borrow().paints;
    r.set_wanted(0);
    r.step(2);
    assert_eq!(screen.borrow().camera_releases, releases + 1);
    assert!(
        screen.borrow().paints > paints,
        "the page the lane overwrote must be drawn again"
    );
}

#[test]
fn a_video_page_repaints_each_decoded_frame_and_parks_when_paused() {
    let screen = FakeScreen::new();
    let state = screen.handle();
    let mut r = ScreenRenderer::new(0, Box::new(screen), Box::new(NullPainter), false);
    let frame = video_frame(false);
    assert_eq!(
        r.on_appearance(Appearance::Frame(&frame), 0),
        Drive::TimeDriven,
        "a running local video keeps the loop awake"
    );
    assert_eq!(state.borrow().paints, 1);
    assert_eq!(r.step(100), Drive::TimeDriven);
    assert_eq!(
        state.borrow().paints,
        1,
        "no new decoded frame means no repaint"
    );

    r.set_video_generation(1);
    assert_eq!(r.step(200), Drive::TimeDriven);
    assert_eq!(
        state.borrow().paints,
        2,
        "a new frame repaints even when the snapshot did not change"
    );
    assert_eq!(r.step(300), Drive::TimeDriven);
    assert_eq!(state.borrow().paints, 2);

    let paused = video_frame(true);
    assert_eq!(
        r.on_appearance(Appearance::Frame(&paused), 400),
        Drive::Idle
    );
    assert_eq!(state.borrow().paints, 3, "the paused label lands once");
    assert_eq!(r.step(500), Drive::Idle);
    assert_eq!(
        state.borrow().paints,
        3,
        "a paused video parks instead of spinning"
    );

    assert_eq!(
        r.on_appearance(Appearance::Frame(&frame), 600),
        Drive::TimeDriven
    );
    assert_eq!(state.borrow().paints, 4);
    assert_eq!(r.step(700), Drive::TimeDriven);
    assert_eq!(state.borrow().paints, 4);
    r.set_video_generation(2);
    assert_eq!(r.step(800), Drive::TimeDriven);
    assert_eq!(state.borrow().paints, 5);

    assert_eq!(
        r.on_appearance(
            Appearance::Frame(&frame_on(PageId::Files, Mode::Continuous)),
            900
        ),
        Drive::Idle
    );
    assert_eq!(state.borrow().paints, 6);
    assert_eq!(
        r.step(1_000),
        Drive::Idle,
        "leaving the video page stops the time-driven loop"
    );
}

#[test]
fn a_lane_that_ends_puts_the_users_page_back() {
    let (mut r, screen) = renderer();
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);
    r.set_wanted(WANT_VIDEO);
    r.step(1);
    let paints = screen.borrow().paints;
    r.set_wanted(0);
    r.step(2);
    assert!(
        screen.borrow().paints > paints,
        "the page the user was on was overwritten by the lane and must be drawn again"
    );
}

struct NullCamera;

impl FrameSource for NullCamera {
    fn advance(&mut self, _now_ms: u64) -> FrameAdvance {
        FrameAdvance::Same
    }

    fn pause(&mut self) {}

    fn resume(&mut self) {}

    fn counters(&self) -> CameraCounters {
        CameraCounters::ZERO
    }

    fn geometry(&mut self) -> Option<WindowGeometry> {
        None
    }
}

#[test]
fn a_headless_screen_allocates_and_paints_pixels_only_for_a_remote_view() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    remote.demand.set(false);
    let mut r = ScreenRenderer::new_headless(0, Box::new(NullPainter), false).with_remote(remote);
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Off)), 0);
    assert_eq!(r.step(1), Drive::Idle);
    assert!(
        !r.offscreen.allocated(),
        "no consumer means no frame buffer"
    );
    assert_eq!(remote.offers.get(), 0);

    remote.demand.set(true);
    // A new frame lets the renderer see the arriving consumer.
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Off)), 2);
    assert!(r.offscreen.allocated(), "remote pixels have a lazy target");
    assert!(remote.offers.get() > 0, "the remote view received a frame");
    assert_eq!(remote.pixels.get(), Some((320, 240, 320 * 240 * 2)));

    let offers = remote.offers.get();
    r.set_wanted(WANT_REMOTE);
    r.set_remote_generation(1);
    assert_eq!(r.step(3), Drive::Idle);
    assert_eq!(
        remote.offers.get(),
        offers,
        "no picture means no new raster"
    );

    remote.demand.set(false);
    r.set_wanted(0);
    assert_eq!(r.step(4), Drive::Idle);
    assert!(
        !r.offscreen.allocated(),
        "the buffer goes when the view leaves"
    );
}

#[test]
fn a_headless_remote_screen_counts_its_offscreen_output_fps_and_source() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let mut r = ScreenRenderer::new_headless(0, Box::new(NullPainter), false).with_remote(remote);
    let mut frame = frame_asked(Mode::Continuous);
    assert_eq!(
        r.on_appearance(Appearance::Frame(&frame), 0),
        Drive::TimeDriven,
        "the offscreen window keeps the loop alive"
    );
    assert_eq!(remote.offers.get(), 1);
    assert_eq!(remote.fps_source.get(), FpsSource::Remote);
    assert_eq!(remote.fps.get(), 0, "no window has closed yet");

    frame.status.upload = true;
    assert_eq!(
        r.on_appearance(Appearance::Frame(&frame), 100),
        Drive::TimeDriven
    );
    assert_eq!(remote.offers.get(), 2);
    assert_eq!(
        remote.fps.get(),
        0,
        "a second frame still waits for a window"
    );

    assert_eq!(r.step(500), Drive::TimeDriven);
    assert_eq!(
        remote.offers.get(),
        3,
        "the measured rate publishes on its own"
    );
    assert_eq!(remote.fps.get(), 4);
    assert_eq!(remote.fps_source.get(), FpsSource::Remote);

    assert_eq!(r.step(1_000), Drive::Idle);
    assert_eq!(
        remote.offers.get(),
        4,
        "the idle window publishes zero once"
    );
    assert_eq!(remote.fps.get(), 0);
    assert_eq!(remote.fps_source.get(), FpsSource::Remote);
    assert_eq!(r.step(1_500), Drive::Idle);
    assert_eq!(remote.offers.get(), 4, "a settled offscreen rate parks");
}

#[test]
fn offscreen_fps_restarts_after_the_view_leaves_and_returns() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let mut r = ScreenRenderer::new_headless(0, Box::new(NullPainter), false).with_remote(remote);
    let mut frame = frame_asked(Mode::Continuous);
    r.on_appearance(Appearance::Frame(&frame), 0);
    assert_eq!(r.step(500), Drive::TimeDriven);
    assert_eq!(remote.fps.get(), 2, "one frame over 500 ms is 2 fps");

    remote.demand.set(false);
    r.on_appearance(Appearance::Frame(&frame), 600);
    assert!(!r.offscreen.allocated());
    assert_eq!(r.offscreen.fps(), 0, "leaving releases the rate");
    assert_eq!(r.step(1_100), Drive::Idle);

    remote.demand.set(true);
    frame.status.upload = true;
    r.on_appearance(Appearance::Frame(&frame), 1_200);
    assert_eq!(
        remote.offers.get(),
        3,
        "a returning view sees a fresh zero window"
    );
    assert_eq!(remote.fps.get(), 0);
    assert_eq!(remote.fps_source.get(), FpsSource::Remote);
    assert_eq!(r.step(1_700), Drive::TimeDriven);
    assert_eq!(remote.fps.get(), 2);
}

#[test]
fn an_offscreen_rate_window_pauses_while_a_video_lane_owns_output() {
    for bits in [WANT_VIDEO, WANT_REMOTE] {
        let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
        let mut r =
            ScreenRenderer::new_headless(0, Box::new(NullPainter), false).with_remote(remote);
        let frame = frame_asked(Mode::Continuous);
        r.on_appearance(Appearance::Frame(&frame), 0);
        assert_eq!(r.step(500), Drive::TimeDriven);
        assert_eq!(remote.fps.get(), 2);

        r.set_wanted(bits);
        assert_eq!(r.step(600), Drive::Idle, "{bits}");
        assert_eq!(r.offscreen.fps(), 0, "{bits}");
        assert!(!r.offscreen.driving(), "{bits}");
    }
}

#[test]
fn a_camera_page_does_not_keep_the_offscreen_rate_window() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let mut r = ScreenRenderer::new_headless(0, Box::new(NullPainter), false).with_remote(remote);
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);
    assert_eq!(r.step(500), Drive::TimeDriven);
    assert_eq!(remote.fps.get(), 2);

    r.on_appearance(
        Appearance::Frame(&frame_on(PageId::Camera, Mode::Continuous)),
        600,
    );
    assert_eq!(r.step(600), Drive::Idle);
    assert_eq!(r.offscreen.fps(), 0);
    assert!(!r.offscreen.driving());
}

#[test]
fn remote_only_keeps_the_panel_dark_while_remote_views_get_pixels() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let (r, screen) = renderer();
    let mut r = r.with_remote(remote);
    r.on_appearance(
        Appearance::Display(DisplayState {
            policy: DisplayPolicy::RemoteOnly,
            panel_present: true,
        }),
        0,
    );
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 1);
    assert_eq!(
        screen.borrow().paints,
        0,
        "RemoteOnly never touches the panel"
    );
    assert_eq!(screen.borrow().backlight, 0);
    assert_eq!(screen.borrow().ceiling, 0);
    assert!(remote.offers.get() > 0, "the remote view still gets pixels");
    assert_eq!(
        r.step(2),
        Drive::TimeDriven,
        "the offscreen window keeps stepping until its rate settles"
    );
    assert_eq!(screen.borrow().paints, 0);

    r.on_appearance(
        Appearance::Display(DisplayState {
            policy: DisplayPolicy::Sync,
            panel_present: true,
        }),
        3,
    );
    assert!(screen.borrow().paints > 0, "Sync wakes the attached panel");
    assert!(screen.borrow().backlight > 0);
}

#[test]
fn detaching_the_panel_moves_remote_pixels_off_screen_and_reattach_repaints() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let (r, screen) = renderer();
    let mut r = r.with_remote(remote);
    r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 0);
    let paints = screen.borrow().paints;
    let offers = remote.offers.get();
    assert!(paints > 0);

    r.on_appearance(
        Appearance::Display(DisplayState {
            policy: DisplayPolicy::Sync,
            panel_present: false,
        }),
        1,
    );
    assert_eq!(
        screen.borrow().paints,
        paints,
        "a detached panel paints nothing"
    );
    assert!(
        remote.offers.get() > offers,
        "the remote view kept receiving"
    );
    assert!(r.offscreen.allocated());

    let detached = screen.borrow().paints;
    r.on_appearance(
        Appearance::Display(DisplayState {
            policy: DisplayPolicy::Sync,
            panel_present: true,
        }),
        2,
    );
    assert!(
        screen.borrow().paints > detached,
        "the reattached panel repaints"
    );
}

fn remote_only() -> DisplayState {
    DisplayState {
        policy: DisplayPolicy::RemoteOnly,
        panel_present: true,
    }
}

#[test]
fn remote_only_keeps_backlight_and_flush_off_in_the_video_lanes() {
    for bits in [WANT_VIDEO, WANT_REMOTE] {
        let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
        let (r, screen) = renderer();
        let mut r = r.with_remote(remote);
        r.on_appearance(Appearance::Display(remote_only()), 0);
        r.on_appearance(Appearance::Frame(&frame_asked(Mode::Continuous)), 1);
        r.set_wanted(bits);
        r.set_remote_generation(1);
        r.step(2);
        assert_eq!(screen.borrow().ceiling, 0, "{bits}");
        assert_eq!(screen.borrow().backlight, 0, "{bits}");
        assert_eq!(screen.borrow().flushes, 0, "{bits}");
        assert_eq!(screen.borrow().paints, 0, "{bits}");
        assert!(r.flush().is_none(), "no flush future while RemoteOnly");
    }
}

#[test]
fn remote_only_suppresses_the_panel_on_the_camera_page_while_remote_views_continue() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    let (r, screen) = renderer();
    let mut r = r.with_remote(remote);
    r.on_appearance(Appearance::Display(remote_only()), 0);
    r.on_appearance(Appearance::Frame(&frame_collecting(PageId::Camera, 50)), 1);
    assert_eq!(screen.borrow().ceiling, 0);
    assert_eq!(screen.borrow().backlight, 0);
    assert_eq!(r.step(2), Drive::TimeDriven);
    assert_eq!(
        screen.borrow().camera_paints,
        1,
        "the remote camera view keeps its pixels"
    );
    assert_eq!(
        screen.borrow().paints,
        0,
        "the local panel is not repainted"
    );
    assert_eq!(screen.borrow().flushes, 0);
    assert!(r.flush().is_none());
}

#[test]
fn a_camera_page_with_no_output_releases_the_camera_and_touches_nothing() {
    let remote: &'static RequestingRemote = Box::leak(Box::new(RequestingRemote::new()));
    remote.demand.set(false);
    let (r, screen) = renderer();
    let mut r = r.with_remote(remote);
    r.on_appearance(Appearance::Display(remote_only()), 0);
    r.on_appearance(Appearance::Frame(&frame_collecting(PageId::Camera, 50)), 1);
    assert_eq!(r.step(2), Drive::Idle);
    assert_eq!(screen.borrow().camera_paints, 0);
    assert_eq!(screen.borrow().camera_releases, 1);
    assert_eq!(screen.borrow().ceiling, 0);
    assert_eq!(screen.borrow().flushes, 0);
    assert!(r.flush().is_none());
}
