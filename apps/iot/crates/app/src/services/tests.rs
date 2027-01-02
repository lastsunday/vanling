//! The page golden table: every page, with the debug badge on and off, is one fingerprint
//! drawn through [`paint`](crate::services::paint). Regenerate only for intended pixels.

use alloc::vec;
use alloc::vec::Vec;

use crate::services::{LocalPage, Services, descriptor, layout_of, paint};
use crate::shared::i18n::{Lang, Msg};
use crate::shared::intent::{
    BusinessIntent, InputIntent, LightAction, MenuIntent, NavigationIntent, SettingsIntent,
};
use crate::shared::model::{DeviceState, HttpState, ServerState};
use crate::shared::page::AREA;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::surface::{Panel, finish, headless, headless_for};
use crate::shared::ui::foundation::theme::Theme;
use crate::state::test_support::{BREATH, cycled, op, state_on, translate};
use iot_core::drivers::board::Backed;
use iot_core::drivers::input::{ButtonEvent, GestureEvent, InputEvent, SwipeDirection};
use iot_core::drivers::motion::{MotionCapabilities, MotionSample};
use iot_core::light::{Rgb, rgb565};
use iot_core::ui::font::Face;
use iot_core::ui::panel::{PANEL_COLUMNS, PANEL_ROWS};
use iot_core::ui::{Canvas, FramePrint, Layout, PaintScreen, Presentation, Source, ThemeId};
use iot_core::web::{DeviceKey, WebConfig};

const WIDTH: usize = PANEL_COLUMNS;
const HEIGHT: usize = PANEL_ROWS;

fn render(page: PageId, debug: bool) -> Vec<u8> {
    render_snapshot(&page_snapshot(page), debug)
}

/// The menu is pinned with every capability wired, so its golden is the product's grid; the
/// bare board is covered by the page's own tests.
fn page_snapshot(page: PageId) -> FrameSnapshot {
    let backed = if page == PageId::Menu {
        Backed {
            files: false,
            motion: Some(MotionCapabilities::EMPTY),
            audio: true,
            playback: true,
            camera: true,
            network: true,
            recording: true,
        }
    } else {
        Backed::default()
    };
    FrameSnapshot {
        page,
        backed,
        http: HttpState::seeded(),
        pages: Services::default().snapshot(page),
        camera: iot_core::drivers::camera::CameraSnapshot::STARTING,
        ..FrameSnapshot::default()
    }
}

pub(crate) fn render_snapshot(snapshot: &FrameSnapshot, debug: bool) -> Vec<u8> {
    let page = snapshot.page;
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    // The device fills the ground before painting; a light page is paper, not a black frame.
    let ground = descriptor(page)
        .ground()
        .unwrap_or_else(|| Theme::of(snapshot.theme).ground.rgb888());
    let packed = rgb565(ground).to_be_bytes();
    for pixel in frame.chunks_exact_mut(2) {
        pixel.copy_from_slice(&packed);
    }
    {
        let canvas = Canvas::new(&mut frame, WIDTH, HEIGHT, Some(ground));
        let mut panel = Panel::new(
            canvas,
            PaintScreen {
                instance: 0,
                fps: 60,
                fps_source: Default::default(),
                debug,
                spl_offset_db: 100,
                probe: None,
                theme: snapshot.theme,
            },
        );
        paint(page, snapshot, &mut panel);
    }
    frame
}

/// A full frame with `debug` off, then the same buffer patched for `after` the way the painter
/// does it: the diff's damage names the pixels, the canvas clears and redraws them.
fn diff_snapshot(before: &FrameSnapshot, after: &FrameSnapshot) -> Vec<u8> {
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    let ground = descriptor(after.page)
        .ground()
        .unwrap_or_else(|| Theme::of(after.theme).ground.rgb888());
    let packed = rgb565(ground).to_be_bytes();
    for pixel in frame.chunks_exact_mut(2) {
        pixel.copy_from_slice(&packed);
    }
    {
        let canvas = Canvas::new(&mut frame, WIDTH, HEIGHT, Some(ground));
        let mut panel = Panel::new(
            canvas,
            PaintScreen {
                instance: 0,
                fps: 60,
                fps_source: Default::default(),
                debug: false,
                spl_offset_db: 100,
                probe: None,
                theme: after.theme,
            },
        );
        let view = descriptor(after.page).view();
        let mut print = FramePrint::new();
        let mut layout = Layout::default();
        panel.view_measured(before, view, &mut print, Source::Full, false, &mut layout);
        let mut next = FramePrint::new();
        panel.view_measured(
            after,
            view,
            &mut next,
            Source::Diff {
                prev: Some(&print),
                moved: true,
            },
            before.status != after.status,
            &mut layout,
        );
    }
    frame
}

/// A full-frame FNV-1a, used only by the golden table: the sampling fingerprint the camera
/// page compares frames with is deliberately sparse and would miss small changes.
fn fingerprint(frame: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for &byte in frame {
        hash = (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193);
    }
    hash
}

/// One line per page and debug state. Regenerate with `PAGE_GOLDEN_UPDATE=1`.
const GOLDEN: [(&str, bool, u32); 56] = [
    ("menu", false, 0xe484513a),
    ("menu", true, 0xb114eff4),
    ("input", false, 0x2621b925),
    ("input", true, 0x259d5aa1),
    ("attitude", false, 0x8f384fef),
    ("attitude", true, 0xaa4d3ed9),
    ("audio", false, 0x69a3b965),
    ("audio", true, 0x58b434ef),
    ("speaker", false, 0x52a4a51b),
    ("speaker", true, 0xc52ebce5),
    ("camera", false, 0x0093137b),
    ("camera", true, 0x33af17c5),
    ("network", false, 0x2f369f19),
    ("network", true, 0x0174b5c3),
    ("http", false, 0x979474fe),
    ("http", true, 0xf336e778),
    ("server", false, 0x0177228f),
    ("server", true, 0x6eed6379),
    ("splash", false, 0xc50854a1),
    ("splash", true, 0x7565ecab),
    ("env", false, 0xcefb3aea),
    ("env", true, 0x793f0be4),
    ("clock", false, 0x5180130c),
    ("clock", true, 0x174c3566),
    ("system", false, 0x28c75d44),
    ("system", true, 0x9cd2147e),
    ("text", false, 0x4f226d43),
    ("text", true, 0x749c406d),
    ("widgets", false, 0x7c9d27b6),
    ("widgets", true, 0x50a883d0),
    ("advanced", false, 0x155f704a),
    ("advanced", true, 0x2a07c644),
    ("feedback", false, 0xf6a230e6),
    ("feedback", true, 0x3290dbc0),
    ("extended", false, 0x869cf7e1),
    ("extended", true, 0x5d84faeb),
    ("chart", false, 0x6e2b2783),
    ("chart", true, 0xe92be1ad),
    ("data", false, 0x49d0b80a),
    ("data", true, 0x7e10b304),
    ("planner", false, 0x12aeef7e),
    ("planner", true, 0x091983f8),
    ("records", false, 0x3bf824c5),
    ("records", true, 0xb453694f),
    ("list", false, 0x36f37502),
    ("list", true, 0x78d73a1c),
    ("scroll", false, 0x579e0dc4),
    ("scroll", true, 0x8a921cfe),
    ("lighting", false, 0xe0d051c1),
    ("lighting", true, 0xd1c0e0cb),
    ("rgb", false, 0x72a700c5),
    ("rgb", true, 0xeb02454f),
    ("files", false, 0x126c453d),
    ("files", true, 0xdc903307),
    ("video", false, 0xc3457665),
    ("video", true, 0xb255f1ef),
];

#[test]
fn the_server_page_paints_the_key_it_is_given_and_the_switch_it_offers() {
    let mut base = page_snapshot(PageId::Server);
    base.server = ServerState {
        key: Some(DeviceKey::literal(b"ABCD2345")),
        serving: true,
        resume_secs: 0,
        web: WebConfig::HTTP_ONLY,
        tls: cfg!(feature = "tls"),
        served: 7,
        rx_bytes: 0,
        tx_bytes: 0,
        ws_sessions: 0,
        ws_rx_bytes: 0,
        ws_tx_bytes: 0,
        ws_rx_messages: 0,
        ws_tx_messages: 0,
        heap_free: 51_200,
        heap_min: 0,
    };
    let masked = fingerprint(&render_snapshot(&base, false));

    let mut revealed = base;
    revealed.pages.server_page.revealed = true;
    assert_ne!(
        masked,
        fingerprint(&render_snapshot(&revealed, false)),
        "a revealed key is not the bullets it replaces"
    );

    let mut off = FrameSnapshot {
        server: base.server,
        ..base
    };
    off.server.serving = false;
    let off = render_snapshot(&off, false);
    assert_ne!(
        masked,
        fingerprint(&off),
        "the switch's state is drawn, not only held"
    );

    let mut paused = FrameSnapshot {
        server: base.server,
        ..base
    };
    paused.server.serving = false;
    paused.server.resume_secs = 42;
    let paused = render_snapshot(&paused, false);
    assert_ne!(off, paused, "the pause countdown is drawn");

    let mut ticked = FrameSnapshot {
        server: base.server,
        ..base
    };
    ticked.server.serving = false;
    ticked.server.resume_secs = 41;
    assert_ne!(
        paused,
        render_snapshot(&ticked, false),
        "the countdown digits follow the remaining seconds"
    );
}

#[test]
fn every_page_draws_the_picture_the_golden_table_expects() {
    let update = std::env::var_os("PAGE_GOLDEN_UPDATE").is_some();
    for page in PageId::ALL {
        for debug in [false, true] {
            let actual = fingerprint(&render(page, debug));
            if update {
                std::println!("    (\"{}\", {debug}, 0x{actual:08x}),", page.path());
                continue;
            }
            let expected = GOLDEN
                .iter()
                .find(|(path, state, _)| *path == page.path() && *state == debug)
                .map(|(_, _, hash)| *hash)
                .expect("every page has a golden row; run with PAGE_GOLDEN_UPDATE=1");
            assert_eq!(
                actual,
                expected,
                "{} (debug={debug}) changed; regenerate only for an intended pixel change",
                page.path()
            );
        }
    }
}

#[test]
fn every_page_fits_a_virtual_viewport() {
    let geometry = |page: PageId, width: usize, height: usize| {
        let mut snapshot = page_snapshot(page);
        snapshot.lang = Lang::ZhHans;
        let presentation = Presentation::physical(width as u16, height as u16);
        let content_h = presentation.content_height() as i32;
        let mut ui = headless_for(PaintScreen::default(), presentation);
        descriptor(page).view()(&snapshot, &mut ui);
        finish(&mut ui);
        let rects: Vec<_> = ui.rects().collect();
        assert_eq!(
            rects.first().copied(),
            Some(iot_core::ui::Rect::new(0, 0, width as i32, content_h)),
            "{} at {width}x{height}: the root does not fill the viewport",
            page.path()
        );
        for rect in &rects {
            // Closed modal layers declare a viewport-sized box inside the body's padded
            // origin, the way the fixed 320x240 panel always did; everything else must fit.
            let legacy_layer = rect.w == width as i32
                && rect.h == content_h
                && rect.x == iot_core::ui::panel::MARGIN as i32
                && rect.y == 8;
            assert!(
                legacy_layer || (rect.x >= 0 && rect.y >= 0 && rect.x + rect.w <= width as i32),
                "{} at {width}x{height}: {rect:?} leaves the viewport horizontally",
                page.path()
            );
        }
        rects
            .into_iter()
            .filter(|rect| *rect != iot_core::ui::Rect::new(0, 0, width as i32, content_h))
            .collect::<Vec<_>>()
    };
    for page in PageId::ALL {
        let native = geometry(page, 320, 240);
        for (width, height) in [(480usize, 320usize), (240, 180)] {
            let virtual_geometry = geometry(page, width, height);
            if page != PageId::Input {
                assert_ne!(
                    virtual_geometry,
                    native,
                    "{} at {width}x{height}: no child adapted away from the fixed panel",
                    page.path()
                );
            }
        }
    }
}

#[test]
fn a_diff_repaint_leaves_the_frame_a_full_paint_would() {
    let base = page_snapshot(PageId::Data);
    let mut cases = Vec::new();
    for row in 0..4u8 {
        let mut pages = base.pages;
        pages.data.table = Some(row);
        cases.push(pages);
        let mut pages = base.pages;
        pages.data.data = Some(row);
        cases.push(pages);
    }
    for row in 0..3u8 {
        let mut pages = base.pages;
        pages.data.tree = Some(row);
        cases.push(pages);
    }
    for pages in cases {
        let after = FrameSnapshot { pages, ..base };
        assert_eq!(
            diff_snapshot(&base, &after),
            render_snapshot(&after, false),
            "a picked table row paints the same pixels in a patch as on a fresh frame"
        );
    }
}

#[test]
fn a_status_band_change_repaints_the_same_pixels_as_a_full_frame() {
    let before = page_snapshot(PageId::Menu);
    let mut after = before;
    after.status.recording = true;
    after.status.camera = true;
    after.status.playing = true;
    after.status.mic_live = true;
    after.status.speaker_live = true;
    after.status.muted = true;
    after.status.playback_wave = [200; 32];
    after.status.recording_wave = [180; 32];
    assert_eq!(
        diff_snapshot(&before, &after),
        render_snapshot(&after, false),
        "the footer band is cleared and redrawn as part of the diff"
    );
    let cleared = FrameSnapshot {
        status: Default::default(),
        ..after
    };
    assert_eq!(
        diff_snapshot(&after, &cleared),
        render_snapshot(&cleared, false),
        "clearing the band leaves no trace of the old marks"
    );
}

#[test]
fn a_theme_switch_reaches_the_pixels() {
    for page in PageId::ALL {
        // Input prints nothing on a release build; Camera and Network keep their own black
        // ground and text by inverting it, so the palette does not reach them.
        if matches!(page, PageId::Input | PageId::Camera | PageId::Network) {
            continue;
        }
        let dark = page_snapshot(page);
        let mut light = dark;
        light.theme = ThemeId::Light;
        assert_ne!(
            render_snapshot(&light, false),
            render_snapshot(&dark, false),
            "{page:?} ignores the theme"
        );
    }
}

#[test]
fn a_language_switch_reaches_the_pixels() {
    // Input and Text print readout keys and the face's own specimen, which do not move.
    let speaking = [
        PageId::Splash,
        PageId::Menu,
        PageId::Widgets,
        PageId::Env,
        PageId::Attitude,
        PageId::Audio,
        PageId::Speaker,
        PageId::Camera,
        PageId::Network,
        PageId::Advanced,
        PageId::Feedback,
        PageId::Extended,
        PageId::Chart,
        PageId::Data,
        PageId::Planner,
        PageId::Records,
        PageId::List,
        PageId::Scroll,
        PageId::Lighting,
        PageId::Files,
        PageId::Server,
        PageId::System,
    ];
    for page in speaking {
        let render = |lang| {
            render_snapshot(
                &FrameSnapshot {
                    page,
                    lang,
                    ..FrameSnapshot::default()
                },
                false,
            )
        };
        let english = render(Lang::En);
        for lang in Lang::ALL.iter().copied().filter(|lang| *lang != Lang::En) {
            assert_ne!(
                english,
                render(lang),
                "{page:?} reads its words from the snapshot in {lang:?}"
            );
        }
    }
}

/// `Layout` holds a fixed number of tags; a page that declares more would lose the extras
/// without a word, so the widest declaration still has to fit.
#[test]
fn every_page_reports_all_its_tags() {
    for id in PageId::ALL {
        let mut ui = headless();
        descriptor(id).view()(
            &FrameSnapshot {
                page: id,
                ..FrameSnapshot::default()
            },
            &mut ui,
        );
        finish(&mut ui);
        let declared = ui.tags().count();
        let mut layout = ui.geometry();
        layout.set_page(id.code());
        assert_eq!(layout.tags().count(), declared, "{id:?}");
    }
}

/// A frame's tags address controls, and `Layout` keeps the last declaration of a repeated tag
/// without a word. Two nodes on one tag make one of them untappable, so no page may do it.
#[test]
fn a_page_never_draws_one_tag_twice() {
    for id in PageId::ALL {
        let mut ui = headless();
        descriptor(id).view()(
            &FrameSnapshot {
                page: id,
                ..FrameSnapshot::default()
            },
            &mut ui,
        );
        finish(&mut ui);
        let mut seen = Vec::new();
        for (tag, _) in ui.geometry().tags() {
            assert!(!seen.contains(&tag), "{id:?} draws tag {tag} twice");
            seen.push(tag);
        }
    }
}

#[test]
fn a_language_switch_writes_the_state() {
    let mut services = Services::default();
    let mut state = DeviceState::default();
    services.apply(
        &BusinessIntent::Settings(SettingsIntent::SetLang { lang: Lang::ZhHans }),
        &mut state,
    );
    assert_eq!(state.lang, Lang::ZhHans);
}

#[test]
fn a_menu_choice_opens_its_page_without_geometry() {
    let mut services = Services::default();
    let mut state = DeviceState::default();
    services.apply(
        &BusinessIntent::Menu(MenuIntent::Choose {
            page: PageId::Widgets.code(),
        }),
        &mut state,
    );
    assert_eq!(state.page(), PageId::Widgets);
}

#[test]
fn every_word_the_panel_prints_has_a_bitmap_glyph() {
    let face = Face::new();
    for msg in Msg::ALL {
        for lang in Lang::ALL {
            let run = msg.bytes(*lang);
            let text = core::str::from_utf8(run).expect("every word is UTF-8");
            for ch in text.chars() {
                assert!(
                    face.has(ch),
                    "{msg:?} in {lang:?} has no glyph for {ch:?}; rerun `iot-tool font`"
                );
            }
        }
    }
}

#[test]
fn a_text_scroll_moves_one_region_and_its_thumb() {
    let mut services = Services::default();
    let start = services.snapshot(PageId::Text);
    assert_eq!(start.scroll.areas[0].offset, 0);
    assert_eq!(start.scroll.areas[1].offset, 0);
    assert_eq!(start.scroll.areas[0].bar_alpha, 0, "nothing moved yet");
    let swipe = |services: &mut Services| {
        services.text().on_input(
            &InputIntent {
                source: 0,
                event: InputEvent::Gesture(GestureEvent::Swipe {
                    id: 0,
                    direction: SwipeDirection::Up,
                    x: u16::try_from(start.scroll.areas[1].rect.x + 30).expect("a panel x"),
                    y: u16::try_from(start.scroll.areas[1].rect.y + 10).expect("a panel y"),
                    end_x: u16::try_from(start.scroll.areas[1].rect.x + 30).expect("a panel x"),
                    end_y: u16::try_from(start.scroll.areas[1].rect.y).expect("a panel y"),
                    held_ms: 100,
                    distance_px: 120,
                    at_ms: 500,
                }),
            },
            &DeviceState::default(),
            &Layout::default(),
        );
    };
    swipe(&mut services);
    let before = services.snapshot(PageId::Text);
    assert_eq!(
        before.scroll.areas[0].bar_alpha, 0,
        "the untouched region keeps its bar clear"
    );
    assert!(
        before.scroll.areas[1].bar_alpha > 0,
        "only the swiped region shows a bar"
    );
    swipe(&mut services);
    let after = services.snapshot(PageId::Text);
    assert_eq!(after.scroll.areas[0].offset, before.scroll.areas[0].offset);
    assert!(
        after.scroll.areas[1].offset > before.scroll.areas[1].offset,
        "the swiped region moved"
    );

    let frame = |pages| {
        render_snapshot(
            &FrameSnapshot {
                page: PageId::Text,
                pages,
                ..FrameSnapshot::default()
            },
            false,
        )
    };
    let (before_frame, after_frame) = (frame(before), frame(after));
    assert_ne!(before_frame, after_frame, "the offset reaches the picture");

    let thumb_top = |frame: &[u8]| {
        (before.scroll.areas[1].rect.y as usize..HEIGHT)
            .find(|&y| {
                let at = (y * WIDTH + 318) * 2;
                frame[at] != 0 || frame[at + 1] != 0
            })
            .expect("a thumb beside the swiped region")
    };
    assert!(
        thumb_top(&after_frame) > thumb_top(&before_frame),
        "the thumb follows the offset"
    );
}

#[test]
fn a_widgets_scroll_moves_the_page_and_only_that() {
    let mut services = Services::default();
    services.widgets().scroll.scroll(0, 1, 0);
    let before = services.snapshot(PageId::Widgets);
    services.widgets().scroll.scroll(0, 1, 0);
    let after = services.snapshot(PageId::Widgets);
    let moved = after.scroll.first().offset - before.scroll.first().offset;
    assert!(moved > 0, "the page moved");

    let frame = |pages| {
        render_snapshot(
            &FrameSnapshot {
                page: PageId::Widgets,
                pages,
                ..FrameSnapshot::default()
            },
            false,
        )
    };
    assert_ne!(
        frame(before),
        frame(after),
        "the offset reaches the picture"
    );

    let shift = descriptor(PageId::Widgets)
        .scroll_shift(
            &FrameSnapshot {
                page: PageId::Widgets,
                pages: before,
                ..FrameSnapshot::default()
            },
            &FrameSnapshot {
                page: PageId::Widgets,
                pages: after,
                ..FrameSnapshot::default()
            },
        )
        .expect("a pure scroll");
    assert_eq!(shift.shifts()[0], moved);
}

/// Writes every page as a 24-bit BMP under `PAGE_DUMP_DIR`: the golden table proves a picture
/// is unchanged, not that it is right.
#[test]
fn dump_every_page_when_asked() {
    let Some(dir) = std::env::var_os("PAGE_DUMP_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for &theme in ThemeId::ALL {
        let suffix = if theme == ThemeId::Light {
            "-light"
        } else {
            ""
        };
        for page in PageId::ALL {
            let mut snapshot = page_snapshot(page);
            snapshot.theme = theme;
            std::fs::write(
                dir.join(format!("{}{suffix}.bmp", page.path())),
                bmp(&render_snapshot(&snapshot, false)),
            )
            .unwrap();
        }
    }
    std::fs::write(
        dir.join("attitude-motion.bmp"),
        bmp(&render_snapshot(&motion(), false)),
    )
    .unwrap();
    let mut light_motion = motion();
    light_motion.theme = ThemeId::Light;
    std::fs::write(
        dir.join("attitude-motion-light.bmp"),
        bmp(&render_snapshot(&light_motion, false)),
    )
    .unwrap();
    let mut services = Services::default();
    services.widgets().scroll.scroll(0, 40, 0);
    let scrolled = services.snapshot(PageId::Widgets);
    std::fs::write(
        dir.join("widgets-scrolled.bmp"),
        bmp(&render_snapshot(
            &FrameSnapshot {
                page: PageId::Widgets,
                pages: scrolled,
                ..FrameSnapshot::default()
            },
            false,
        )),
    )
    .unwrap();
}

/// A page with numbers in every reading: the state the golden table's empty snapshot cannot
/// show, and the one the dial is drawn from.
fn motion() -> FrameSnapshot {
    FrameSnapshot {
        page: PageId::Attitude,
        motion: Some(MotionSample {
            raw_accel: [-1700, 400, -900],
            raw_gyro: [150, -80, 40],
            accel_mg: [-355, 120, -940],
            gyro_dps_x10: [-1799, 870, 25],
            tilt_deg_x10: [-1799, 640, 0],
            status: 3,
            tap_residual_mg: -32768,
            gravity_deviation_mg: 12345,
            shake_residual_mg: -7,
            valid: true,
        }),
        ..FrameSnapshot::default()
    }
}

#[test]
fn the_attitude_page_with_numbers_draws_the_recorded_picture() {
    let actual = fingerprint(&render_snapshot(&motion(), false));
    if std::env::var_os("PAGE_GOLDEN_UPDATE").is_some() {
        std::println!("attitude-motion 0x{actual:08x}");
        return;
    }
    assert_eq!(
        actual, 0xa8ba8c4b,
        "regenerate only for an intended pixel change"
    );
}

fn bmp(frame: &[u8]) -> Vec<u8> {
    const HEADER: usize = 54;
    let row = WIDTH * 3;
    let size = HEADER + row * HEIGHT;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(HEADER as u32).to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(WIDTH as i32).to_le_bytes());
    out.extend_from_slice(&(HEIGHT as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);
    for y in (0..HEIGHT).rev() {
        for x in 0..WIDTH {
            let offset = (y * WIDTH + x) * 2;
            let packed = u16::from_be_bytes([frame[offset], frame[offset + 1]]);
            let (r, g, b) = (
                u32::from(packed >> 11 & 0x1f) * 255 / 31,
                u32::from(packed >> 5 & 0x3f) * 255 / 63,
                u32::from(packed & 0x1f) * 255 / 31,
            );
            out.extend_from_slice(&[b as u8, g as u8, r as u8]);
        }
    }
    out
}

#[test]
fn every_page_paints_something_and_does_it_the_same_way_twice() {
    for page in PageId::ALL {
        let first = render(page, true);
        let second = render(page, true);
        assert!(
            first.iter().any(|byte| *byte != 0),
            "{page:?} painted nothing"
        );
        assert_eq!(first, second, "{page:?} is not deterministic");
    }
}

#[test]
fn every_page_answers_every_render_question() {
    for page in PageId::ALL {
        assert_eq!(
            descriptor(page).ground(),
            matches!(page, PageId::Camera | PageId::Network | PageId::Video)
                .then_some(Rgb(0, 0, 0)),
            "{page:?} grounds"
        );
        assert_eq!(
            descriptor(page).camera_frames(),
            page == PageId::Camera,
            "{page:?} frames"
        );
    }
}

#[test]
fn a_button_hold_goes_home_from_every_page_that_keeps_it() {
    let mut services = Services::default();
    for page in cycled() {
        assert_eq!(
            translate(
                &op(InputEvent::Button(ButtonEvent::LongPress)),
                &state_on(page, BREATH),
                &mut services
            ),
            Some(BusinessIntent::Navigation(NavigationIntent::Go(
                PageId::Menu.code()
            ))),
            "{page:?} kept the hold"
        );
    }
}

#[test]
fn a_button_click_turns_every_page_that_has_one() {
    let mut services = Services::default();
    let click = op(InputEvent::Button(ButtonEvent::Click));
    for page in cycled() {
        assert_eq!(
            translate(&click, &state_on(page, BREATH), &mut services),
            Some(BusinessIntent::Navigation(NavigationIntent::NextPage)),
            "{page:?} kept the click"
        );
    }
    assert_eq!(
        translate(&click, &state_on(PageId::Splash, BREATH), &mut services),
        None,
        "a transient page owns the panel"
    );
    assert_eq!(
        translate(&click, &state_on(PageId::Headless, BREATH), &mut services),
        Some(BusinessIntent::Light {
            instance: 0,
            action: LightAction::NextEffect,
        }),
        "a board with no panel has no page to turn"
    );
}

/// The held control is the framework's answer: a finger still down names its tag in the
/// snapshot, and the lift takes it back.
#[test]
fn the_framework_supplies_the_pressed_control() {
    use crate::services::widgets::WidgetsPage;
    use crate::state::LightState;

    let layout = layout_of(&WidgetsPage::default(), PageId::Widgets);
    let state = state_on(PageId::Widgets, LightState::Off);
    let (tag, rect) = layout
        .tags()
        .find(|(_, rect)| rect.w > 0 && rect.h > 0)
        .expect("the widgets page draws a control");
    let x = u16::try_from(rect.x + rect.w / 2).unwrap();
    let y = u16::try_from(rect.y + rect.h / 2).unwrap();

    let mut services = Services::default();
    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Press { id: 0, x, y }),
        },
        &state,
        &layout,
    );
    assert_eq!(
        services.snapshot(PageId::Widgets).widgets.pressed,
        tag,
        "the held lease names the control the finger landed on"
    );

    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 40,
                at_ms: 80,
            }),
        },
        &state,
        &layout,
    );
    assert_eq!(
        services.snapshot(PageId::Widgets).widgets.pressed,
        0,
        "the lift lets go"
    );
}

/// A page turn takes every finger still down with it: the lift owed to the old page dies, so it
/// cannot activate whatever sits under the same point on the new one.
#[test]
fn a_page_turn_drops_the_finger_that_was_still_down() {
    use crate::services::planner::PlannerPage;
    use crate::services::widgets::WidgetsPage;
    use crate::state::LightState;

    let widgets = layout_of(&WidgetsPage::default(), PageId::Widgets);
    let planner = layout_of(&PlannerPage::default(), PageId::Planner);
    let on_widgets = state_on(PageId::Widgets, LightState::Off);
    let on_planner = state_on(PageId::Planner, LightState::Off);

    let tap_at = |x: u16, y: u16| {
        let mut services = Services::default();
        services.on_input(
            &InputIntent {
                source: 0,
                event: InputEvent::Gesture(GestureEvent::Tap {
                    id: 9,
                    x,
                    y,
                    held_ms: 40,
                    at_ms: 80,
                }),
            },
            &on_widgets,
            &widgets,
        );
        services.snapshot(PageId::Widgets)
    };
    let untouched = Services::default().snapshot(PageId::Widgets);
    let point = widgets
        .tags()
        .find_map(|(_, rect)| {
            let x = u16::try_from(rect.x + rect.w / 2).ok()?;
            let y = u16::try_from(rect.y + rect.h / 2).ok()?;
            (tap_at(x, y) != untouched).then_some((x, y))
        })
        .expect("a control on the widgets page changes it");

    let mut services = Services::default();
    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Press {
                id: 9,
                x: point.0,
                y: point.1,
            }),
        },
        &on_planner,
        &planner,
    );
    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 9,
                x: point.0,
                y: point.1,
                held_ms: 40,
                at_ms: 80,
            }),
        },
        &on_widgets,
        &widgets,
    );
    assert_eq!(
        services.snapshot(PageId::Widgets),
        untouched,
        "the lift owed to the old page never reaches the new one"
    );
}

/// The lift is read against the frame the finger landed on: a fling between touch-down and
/// lift must not slide another control under the same point.
#[test]
fn a_lift_is_read_against_the_frame_the_finger_landed_on() {
    use crate::services::planner::PlannerPage;
    use crate::state::LightState;

    let state = state_on(PageId::Planner, LightState::Off);
    let mut page = PlannerPage::default();
    let down = layout_of(&page, PageId::Planner);
    page.scroll.park(300);
    let lifted = layout_of(&page, PageId::Planner);

    let tap_at = |layout: &Layout, x: u16, y: u16| {
        let mut services = Services::default();
        services.on_input(
            &InputIntent {
                source: 0,
                event: InputEvent::Gesture(GestureEvent::Tap {
                    id: 9,
                    x,
                    y,
                    held_ms: 40,
                    at_ms: 80,
                }),
            },
            &state,
            layout,
        );
        services.snapshot(PageId::Planner).planner
    };

    let point = (0..PANEL_ROWS)
        .flat_map(|y| [60u16, 120, 180].map(move |x| (x, y as u16)))
        .find(|&(x, y)| tap_at(&down, x, y) != tap_at(&lifted, x, y))
        .expect("the scroll moves a control under some point");

    let mut services = Services::default();
    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Press {
                id: 9,
                x: point.0,
                y: point.1,
            }),
        },
        &state,
        &down,
    );
    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 9,
                x: point.0,
                y: point.1,
                held_ms: 40,
                at_ms: 80,
            }),
        },
        &state,
        &lifted,
    );
    assert_eq!(
        services.snapshot(PageId::Planner).planner,
        tap_at(&down, point.0, point.1),
        "the lift belongs to the frame the finger landed on"
    );
}

/// A touch on a gliding box stops it and still taps the control it landed on: the tap reads
/// the frame the finger landed on, so it is not the row that slid under it.
#[test]
fn a_tap_that_stops_a_glide_taps_what_it_landed_on() {
    use crate::services::planner::PlannerPage;
    use crate::state::LightState;

    let state = state_on(PageId::Planner, LightState::Off);
    let page = PlannerPage::default();
    let layout = layout_of(&page, PageId::Planner);
    let area = layout
        .scroll(AREA)
        .expect("the planner declares a scroll box");
    let x = u16::try_from(area.rect.x + area.rect.w / 2).unwrap();
    let y = u16::try_from(area.rect.y + area.rect.h - 10).unwrap();

    let tap_at = |layout: &Layout, x: u16, y: u16| {
        let mut services = Services::default();
        services.on_input(
            &InputIntent {
                source: 0,
                event: InputEvent::Gesture(GestureEvent::Tap {
                    id: 9,
                    x,
                    y,
                    held_ms: 40,
                    at_ms: 80,
                }),
            },
            &state,
            layout,
        );
        services.snapshot(PageId::Planner).planner
    };

    let baseline = Services::default().snapshot(PageId::Planner).planner;
    let point = layout
        .tags()
        .filter_map(|(_, rect)| {
            let x = u16::try_from(rect.x + rect.w / 2).ok()?;
            let y = u16::try_from(rect.y + rect.h / 2).ok()?;
            (tap_at(&layout, x, y) != baseline).then_some((x, y))
        })
        .next()
        .expect("some control changes the planner");

    let mut services = Services::default();
    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Swipe {
                id: 9,
                direction: SwipeDirection::Up,
                x,
                y,
                end_x: x,
                end_y: y.saturating_sub(80),
                held_ms: 40,
                distance_px: 80,
                at_ms: 200,
            }),
        },
        &state,
        &layout,
    );
    assert!(
        services.snapshot(PageId::Planner).scroll.moving,
        "the swipe starts a glide"
    );

    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Press {
                id: 9,
                x: point.0,
                y: point.1,
            }),
        },
        &state,
        &layout,
    );
    assert!(
        !services.snapshot(PageId::Planner).scroll.moving,
        "the touch stops the glide"
    );
    let stopped = services.snapshot(PageId::Planner).planner;

    services.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 9,
                x: point.0,
                y: point.1,
                held_ms: 40,
                at_ms: 240,
            }),
        },
        &state,
        &layout,
    );
    assert_ne!(
        services.snapshot(PageId::Planner).planner,
        stopped,
        "the lift that stopped the glide taps what the finger landed on"
    );
    assert_ne!(
        tap_at(&layout, point.0, point.1),
        baseline,
        "the same point does activate the page when nothing is gliding"
    );
}

#[test]
fn shared_renderer_matches_the_device_page_paint() {
    let resources = alloc::collections::BTreeMap::new();
    for page in PageId::ALL {
        let snapshot = page_snapshot(page);
        let device = render_snapshot(&snapshot, false);
        let mut shared = vec![0u8; WIDTH * HEIGHT * 2];
        assert!(
            iot_ui_core::render::render_snapshot_rgb565(
                &snapshot,
                &resources,
                WIDTH,
                HEIGHT,
                &mut shared
            ),
            "{} shared render",
            page.path()
        );
        assert_eq!(
            shared,
            device,
            "{} differs between the device paint and the shared renderer",
            page.path()
        );
    }
}
