use super::*;
use crate::services::feedback::FeedbackPage;
use crate::services::planner::PlannerPage;
use crate::services::{Services, descriptor, layout_of};
use crate::shared::page::AREA;
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameOverrides;
use crate::shared::snapshot::{
    PageSnapshot, PickerOpen, ScrollAreaViewData, ScrollFrame, TEXT_AREAS, ToastSnapshot,
};
use crate::shared::ui::foundation::theme::Theme;
use crate::shared::ui::widgets::{self, ToastTone, WheelViewData};
use alloc::vec;
use iot_core::drivers::surface::FpsSource;
use iot_core::light::{Rgb, rgb565};
use iot_core::ui::Rect;
use iot_core::ui::panel::CONTENT_BOTTOM;

const WIDTH: usize = 320;
const HEIGHT: usize = 240;

fn context() -> ScreenContext {
    ScreenContext {
        instance: 0,
        fps: 60,
        fps_source: Default::default(),
        spl_offset_db: 100,
        stack_probe: None,
    }
}

/// Paints `previous` so the painter knows its fingerprints, the way the screen's last
/// frame does before the frame under test arrives.
fn seed(painter: &mut AppPainter, previous: &FrameSnapshot) {
    let mut scratch = vec![0u8; WIDTH * HEIGHT * 2];
    painter.paint(
        ScreenTarget {
            screen_id: 0,
            frame: &mut scratch,
            width: WIDTH,
            height: HEIGHT,
            ground: Some(Rgb(0, 0, 0)),
            band_top: 0,
            camera: None,
        },
        context(),
        previous,
    );
}

fn view(x: i32, y: i32, w: i32, h: i32, offset: i16) -> ScrollAreaViewData {
    ScrollAreaViewData {
        rect: Rect::new(x, y, w, h),
        header: Rect::new(x, y - 13, w + 4, 13),
        gutter: Rect::new(x + w + 2, y, 2, h),
        offset,
        max: 100,
        bar_alpha: 0xFF,
    }
}

fn frame(areas: [ScrollAreaViewData; TEXT_AREAS]) -> FrameSnapshot {
    FrameSnapshot {
        page: PageId::Text,
        pages: PageSnapshot {
            scroll: ScrollFrame::new(&areas, true),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    }
}

fn two(offset: i16) -> FrameSnapshot {
    frame([
        view(10, 40, 100, 30, offset),
        view(170, 40, 100, 30, offset),
    ])
}

fn shift(deltas: [i16; TEXT_AREAS]) -> ScrollShift {
    ScrollShift::new(two(10).pages.scroll.views(), &deltas)
}

fn pixel(frame: &[u8], x: usize, y: usize) -> u16 {
    let at = (y * WIDTH + x) * 2;
    u16::from_be_bytes([frame[at], frame[at + 1]])
}

fn set_pixel(frame: &mut [u8], x: usize, y: usize, value: u16) {
    let at = (y * WIDTH + x) * 2;
    frame[at..at + 2].copy_from_slice(&value.to_be_bytes());
}

/// The box rectangles in one damage set: its 100-px-wide marks, not header or gutter.
fn boxes(damage: FrameDamage, x: u16) -> Vec<(u16, u16)> {
    damage
        .rects()
        .iter()
        .filter(|rect| rect.x == x && rect.w == 100)
        .map(|rect| (rect.y, rect.h))
        .collect()
}

fn dialog_frame(minute: u16) -> FrameSnapshot {
    use crate::shared::ui::widgets::time_picker::TimeViewData;
    let mut frame = FrameSnapshot {
        page: PageId::Planner,
        ..FrameSnapshot::default()
    };
    let wheel = |position: i32| WheelViewData {
        position,
        count: 60,
        wrap: true,
        moving: true,
    };
    frame.pages.planner.dialog.open = PickerOpen::Time;
    frame.pages.planner.dialog.time = TimeViewData {
        wheels: [
            wheel(9 * 256),
            wheel(i32::from(minute) * 256),
            wheel(30 * 256),
        ],
        columns: 3,
    };
    frame
}

/// The minute column of the dialog the planner page declares over the whole panel.
fn minute_column() -> DamageRect {
    let body = widgets::picker::frame(Rect::new(0, 0, 320, 228)).body;
    let column = widgets::time_picker::column_rect(body, 3, 1);
    DamageRect::new(
        column.x as u16,
        column.y as u16,
        column.w as u16,
        column.h as u16,
    )
}

#[test]
fn a_dialog_wheel_frame_ships_only_the_column_that_moved() {
    let context = ScreenContext {
        instance: 0,
        fps: 60,
        fps_source: Default::default(),
        spl_offset_db: 100,
        stack_probe: None,
    };
    let mut painter = AppPainter::new(false);
    let mut frame = vec![0xABu8; WIDTH * HEIGHT * 2];
    seed(&mut painter, &dialog_frame(5));
    assert!(
        painter.keeps_frame(&dialog_frame(6)),
        "a wheel under an open card leaves the card's own pixels alone"
    );
    painter.paint(
        ScreenTarget {
            screen_id: 0,
            frame: &mut frame,
            width: WIDTH,
            height: HEIGHT,
            ground: Some(Rgb(0, 0, 0)),
            band_top: 0,
            camera: None,
        },
        context,
        &dialog_frame(6),
    );
    assert_eq!(painter.damage().rects(), &[minute_column()]);
    let column = minute_column();
    assert_eq!(
        pixel(&frame, usize::from(column.x) + 1, usize::from(column.y) + 1),
        rgb565(Theme::of(ThemeId::Dark).surface.rgb888()),
        "the column was laid back down as the card"
    );
    assert_eq!(
        pixel(&frame, 0, 0),
        0xABAB,
        "a pixel outside the column is still the one the last frame left"
    );
}

#[test]
fn a_partial_column_matches_the_same_frame_painted_whole() {
    let context = ScreenContext {
        instance: 0,
        fps: 60,
        fps_source: Default::default(),
        spl_offset_db: 100,
        stack_probe: None,
    };
    let ground = Some(Rgb(0, 0, 0));
    let whole = {
        let mut painter = AppPainter::new(false);
        let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame: &mut frame,
                width: WIDTH,
                height: HEIGHT,
                ground,
                band_top: 0,
                camera: None,
            },
            context,
            &dialog_frame(6),
        );
        frame
    };
    let mut painter = AppPainter::new(false);
    seed(&mut painter, &dialog_frame(5));
    let mut frame = vec![0xABu8; WIDTH * HEIGHT * 2];
    painter.paint(
        ScreenTarget {
            screen_id: 0,
            frame: &mut frame,
            width: WIDTH,
            height: HEIGHT,
            ground,
            band_top: 0,
            camera: None,
        },
        context,
        &dialog_frame(6),
    );
    let column = minute_column();
    for y in usize::from(column.y)..usize::from(column.bottom()) {
        for x in usize::from(column.x)..usize::from(column.right()) {
            assert_eq!(
                pixel(&frame, x, y),
                pixel(&whole, x, y),
                "the column at ({x}, {y}) is the one a whole repaint leaves"
            );
        }
    }
}

/// The planner page scrolled down to the inline hour wheel, at `hour`.
fn inline_frame(hour: u8) -> FrameSnapshot {
    let mut page = PlannerPage::default();
    page.scroll.park(300);
    let mut planner = page.snapshot();
    planner.time.hour = hour;
    planner.inline = WheelViewData {
        position: i32::from(hour) * 256,
        count: 24,
        wrap: true,
        moving: true,
    };
    let mut frame = FrameSnapshot {
        page: PageId::Planner,
        ..FrameSnapshot::default()
    };
    frame.pages.planner = planner;
    frame
}

#[test]
fn an_inline_wheel_frame_repaints_only_the_wheel_and_its_reading() {
    let ground = Some(Rgb(0, 0, 0));
    let whole = {
        let mut painter = AppPainter::new(false);
        let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame: &mut frame,
                width: WIDTH,
                height: HEIGHT,
                ground,
                band_top: 0,
                camera: None,
            },
            context(),
            &inline_frame(10),
        );
        frame
    };
    let mut painter = AppPainter::new(false);
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    for hour in [9, 10] {
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame: &mut frame,
                width: WIDTH,
                height: HEIGHT,
                ground,
                band_top: 0,
                camera: None,
            },
            context(),
            &inline_frame(hour),
        );
    }
    let damage = painter.damage();
    assert!(
        !damage.is_full(),
        "the wheel frame repaints a corner of the page"
    );
    let inside = |x: usize, y: usize| {
        damage.rects().iter().any(|rect| {
            (rect.x as usize..rect.right() as usize).contains(&x)
                && (rect.y as usize..rect.bottom() as usize).contains(&y)
        })
    };
    let mut painted = 0u32;
    for rect in damage.rects() {
        painted += u32::from(rect.w) * u32::from(rect.h);
        for y in rect.y as usize..rect.bottom() as usize {
            for x in rect.x as usize..rect.right() as usize {
                assert_eq!(
                    pixel(&frame, x, y),
                    pixel(&whole, x, y),
                    "the wheel at ({x}, {y}) is the one a whole repaint leaves"
                );
            }
        }
    }
    assert!(
        painted < (WIDTH * HEIGHT / 4) as u32,
        "the frame is a corner of the page, not the page"
    );
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            if pixel(&frame, x, y) != pixel(&whole, x, y) {
                assert!(
                    inside(x, y),
                    "a pixel outside the damage moved at ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn a_dialog_opening_repaints_every_pixel() {
    let mut painter = AppPainter::new(false);
    seed(&mut painter, &dialog_frame(5));
    let mut opened = dialog_frame(5);
    opened.pages.planner.dialog.open = PickerOpen::None;
    assert!(painter.keeps_frame(&opened), "the plan is still a diff");
    let mut frame = vec![0xABu8; WIDTH * HEIGHT * 2];
    painter.paint(
        ScreenTarget {
            screen_id: 0,
            frame: &mut frame,
            width: WIDTH,
            height: HEIGHT,
            ground: Some(Rgb(0, 0, 0)),
            band_top: 0,
            camera: None,
        },
        context(),
        &opened,
    );
    assert!(
        painter.damage().is_full(),
        "a different tree cannot be patched"
    );
}

#[test]
fn the_overlay_does_not_turn_a_scroll_into_a_full_repaint() {
    let mut painter = AppPainter::new(true);
    painter.last = Some(Box::new(two(10)));
    assert!(
        painter.keeps_frame(&two(16)),
        "the badge is a footer strip, not a reason to redraw every pixel"
    );
    assert!(
        painter.keeps_frame(&two(10)),
        "a still page keeps its frame and ships nothing"
    );
}

#[test]
fn the_badge_band_is_the_footer() {
    let rect = footer_damage_for(iot_core::ui::Viewport::new(320, 228, 12));
    assert_eq!((rect.y, rect.h), (228, 12));
    assert_eq!(rect.w, 320);
}

#[test]
fn a_fling_ending_with_no_offset_change_ships_nothing() {
    let before = two(10);
    let mut after = two(10);
    after.pages.scroll.moving = false;
    let shift = descriptor(PageId::Text)
        .scroll_shift(&before, &after)
        .expect("a no-op scroll frame");
    assert_eq!(
        scroll_damage(&shift, WIDTH as u16, HEIGHT as u16),
        (FrameDamage::NONE, FrameDamage::NONE)
    );
}

#[test]
fn scroll_blit_moves_each_box_up_and_leaves_the_rest() {
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    for y in 40..70 {
        for x in 10..110 {
            set_pixel(&mut frame, x, y, y as u16);
        }
    }
    scroll_blit(&mut frame, WIDTH, &shift([6, 0]));
    for y in 40..64 {
        assert_eq!(pixel(&frame, 10, y), (y + 6) as u16);
    }
    for y in 64..70 {
        assert_eq!(pixel(&frame, 10, y), y as u16, "the tail is not moved");
    }
    assert_eq!(pixel(&frame, 9, 50), 0, "left of the box is untouched");
    assert_eq!(pixel(&frame, 110, 50), 0, "right of the box is untouched");
    assert_eq!(pixel(&frame, 170, 50), 0, "the other box is untouched");
}

#[test]
fn scroll_blit_moves_content_down_too() {
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    for y in 40..70 {
        for x in 10..110 {
            set_pixel(&mut frame, x, y, y as u16);
        }
    }
    scroll_blit(&mut frame, WIDTH, &shift([-6, 0]));
    for y in 46..70 {
        assert_eq!(pixel(&frame, 10, y), (y - 6) as u16);
    }
    for y in 40..46 {
        assert_eq!(pixel(&frame, 10, y), y as u16, "the head is not moved");
    }
}

#[test]
fn both_boxes_damage_their_own_strip_header_and_thumb() {
    let (damage, _) = scroll_damage(&shift([6, -4]), WIDTH as u16, HEIGHT as u16);
    assert_eq!(damage.rects().len(), 6);
    let hit = |x: i32, y: i32| {
        damage
            .rects()
            .iter()
            .any(|rect| rect.contains(x as u16, y as u16))
    };
    assert!(hit(10, 64), "first box's bottom strip");
    assert!(hit(170, 40), "second box's top strip");
    assert!(hit(10, 27), "first header");
    assert!(hit(170, 27), "second header");
    assert!(hit(112, 50), "first thumb");
    assert!(hit(272, 50), "second thumb");
}

#[test]
fn the_panel_gets_the_whole_box_but_the_page_repaints_only_the_strip() {
    let (width, height) = (WIDTH as u16, HEIGHT as u16);
    let (repaint, ship) = scroll_damage(&shift([6, -4]), width, height);
    assert_eq!(boxes(repaint, 10), vec![(64, 6)]);
    assert_eq!(boxes(repaint, 170), vec![(40, 4)]);
    assert_eq!(boxes(ship, 10), vec![(40, 30)]);
    assert_eq!(boxes(ship, 170), vec![(40, 30)]);
    assert_eq!(
        ship.rects().len(),
        6,
        "a whole box replaces its strip, it does not add a rect"
    );
}

#[test]
fn a_fast_flick_keeps_the_scroll_path() {
    let before = two(10);
    let after = two(40);
    let mut painter = AppPainter::new(true);
    painter.last = Some(Box::new(before));
    assert!(
        painter.keeps_frame(&after),
        "a fast flick must not refill and repaint the whole page"
    );
    let (repaint, ship) = scroll_damage(&shift([30, 30]), WIDTH as u16, HEIGHT as u16);
    assert_eq!(boxes(repaint, 10), vec![(40, 30)], "the whole box repaints");
    assert_eq!(boxes(ship, 10), vec![(40, 30)]);
    assert_eq!(ship.rects().len(), 6);
}

#[test]
fn a_scroll_ships_every_row_the_panel_cannot_move_itself() {
    let base = Services::default().snapshot(PageId::Text);
    let frame_at = |left: i16, right: i16| {
        let mut pages = base;
        pages.scroll.areas[0].offset = left;
        pages.scroll.areas[1].offset = right;
        pages.scroll.moving = true;
        FrameSnapshot {
            page: PageId::Text,
            pages,
            ..FrameSnapshot::default()
        }
    };

    let context = ScreenContext {
        instance: 0,
        fps: 60,
        fps_source: Default::default(),
        spl_offset_db: 100,
        stack_probe: None,
    };
    let ground = descriptor(PageId::Text).ground();
    let mut painter = AppPainter::new(false);
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    // Stands in for the panel's GRAM: only what damage names ever changes.
    let mut panel = vec![0u8; WIDTH * HEIGHT * 2];

    let mut partial = 0usize;
    let mut ship =
        |painter: &mut AppPainter, frame: &mut [u8], panel: &mut [u8], snapshot: &FrameSnapshot| {
            painter.paint(
                ScreenTarget {
                    screen_id: 0,
                    frame,
                    width: WIDTH,
                    height: HEIGHT,
                    ground,
                    band_top: 0,
                    camera: None,
                },
                context,
                snapshot,
            );
            let damage = painter.damage();
            if damage.is_full() {
                panel.copy_from_slice(frame);
                return;
            }
            partial += 1;
            for rect in damage.rects() {
                let start_of_row = usize::from(rect.x) * 2;
                let row_bytes = usize::from(rect.w) * 2;
                for y in usize::from(rect.y)..usize::from(rect.bottom()) {
                    let start = y * WIDTH * 2 + start_of_row;
                    panel[start..start + row_bytes]
                        .copy_from_slice(&frame[start..start + row_bytes]);
                }
            }
        };

    let mut steps = vec![(0, 0)];
    for offset in (1..=40).step_by(2) {
        steps.push((offset as i16, 0));
    }
    // A jump at least as tall as the box: no row is reusable, so the box repaints whole.
    steps.push((40, 40));
    for offset in (1..=40).step_by(2) {
        steps.push((40, offset as i16));
    }
    for offset in (0..=40).rev().step_by(2) {
        steps.push((40, offset as i16));
    }
    for offset in (0..=40).rev().step_by(2) {
        steps.push((offset as i16, 0));
    }

    for &(left, right) in &steps {
        ship(&mut painter, &mut frame, &mut panel, &frame_at(left, right));
        if panel != frame {
            let at = panel
                .as_chunks::<2>()
                .0
                .iter()
                .zip(frame.as_chunks::<2>().0)
                .position(|(panel, frame)| panel != frame)
                .expect("the buffers differ");
            panic!(
                "at ({left}, {right}) the panel is stale at ({}, {})",
                at % WIDTH,
                at / WIDTH
            );
        }
    }
    assert!(partial > 20, "the path under test never scrolled partially");
}

/// The Feedback page's dismiss tag, the one its notice box answers.
const TOAST: u16 = 4000;

/// The Feedback page with its notice up and, when given, its real box at `offset`.
fn toast_frame(offset: i16, box_rect: Option<Rect>) -> FrameSnapshot {
    let mut pages = PageSnapshot {
        toast: ToastSnapshot {
            open: true,
            text: b"SAVED",
            tone: ToastTone::Success,
            tag: TOAST,
            ..ToastSnapshot::default()
        },
        ..PageSnapshot::default()
    };
    if let Some(rect) = box_rect {
        pages.scroll = ScrollFrame::new(
            &[ScrollAreaViewData {
                rect,
                offset,
                ..ScrollAreaViewData::default()
            }],
            true,
        );
    }
    FrameSnapshot {
        page: PageId::Feedback,
        pages,
        ..FrameSnapshot::default()
    }
}

#[test]
fn a_scroll_repaints_the_toast_the_blit_carried_along() {
    let layout = layout_of(&FeedbackPage::default(), PageId::Feedback);
    let area = layout.scroll(AREA).expect("the page's box").rect;
    let mut painter = AppPainter::new(false);
    let mut scrolled = vec![0u8; WIDTH * HEIGHT * 2];
    let ground = Some(Rgb(0, 0, 0));
    let paint = |painter: &mut AppPainter, frame: &mut Vec<u8>, snapshot: &FrameSnapshot| {
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame,
                width: WIDTH,
                height: HEIGHT,
                ground,
                band_top: 0,
                camera: None,
            },
            context(),
            snapshot,
        );
    };
    paint(&mut painter, &mut scrolled, &toast_frame(0, Some(area)));
    assert!(
        painter.keeps_frame(&toast_frame(6, Some(area))),
        "only the box moved"
    );
    paint(&mut painter, &mut scrolled, &toast_frame(6, Some(area)));

    // A painter with no frame to move draws the same picture from scratch.
    let mut reference = vec![0u8; WIDTH * HEIGHT * 2];
    let mut fresh = AppPainter::new(false);
    paint(&mut fresh, &mut reference, &toast_frame(6, Some(area)));
    if scrolled != reference {
        let at = (0..WIDTH * HEIGHT)
            .find(|&pixel| {
                scrolled[pixel * 2..pixel * 2 + 2] != reference[pixel * 2..pixel * 2 + 2]
            })
            .expect("the buffers differ");
        panic!(
            "first ghost at ({}, {}): {:?} vs {:?}",
            at % WIDTH,
            at / WIDTH,
            &scrolled[at * 2..at * 2 + 2],
            &reference[at * 2..at * 2 + 2]
        );
    }
}

#[test]
fn clearing_damage_lays_the_ground_back() {
    let mut frame = vec![0xFFu8; WIDTH * HEIGHT * 2];
    let (damage, _) = scroll_damage(&shift([6, 0]), WIDTH as u16, HEIGHT as u16);
    let ground = Rgb(0x12, 0x34, 0x56);
    let mut canvas = Canvas::new(&mut frame, WIDTH, HEIGHT, Some(ground));
    canvas.clear(damage);
    let ground = rgb565(ground);
    assert_eq!(pixel(&frame, 10, 64), ground);
    assert_eq!(pixel(&frame, 10, 27), ground);
    assert_eq!(pixel(&frame, 10, 50), 0xFFFF, "outside damage is untouched");
}

#[test]
fn a_footer_only_paint_restores_the_band_overwritten_by_the_camera() {
    let ground = Some(Rgb(0, 0, 0));
    let before = FrameSnapshot {
        page: PageId::Input,
        ..FrameSnapshot::default()
    };
    let mut after = before;
    after.status.camera = true;
    after.status.muted = true;

    let full = |snapshot: &FrameSnapshot| {
        let mut painter = AppPainter::new(false);
        let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame: &mut frame,
                width: WIDTH,
                height: HEIGHT,
                ground,
                band_top: 0,
                camera: None,
            },
            context(),
            snapshot,
        );
        frame
    };
    let baseline = full(&before);
    let after_full = full(&after);
    let footer_bytes = CONTENT_BOTTOM * WIDTH * 2;

    fn target(frame: &mut [u8], ground: Option<Rgb>) -> ScreenTarget<'_> {
        ScreenTarget {
            screen_id: 0,
            frame,
            width: WIDTH,
            height: HEIGHT,
            ground,
            band_top: 0,
            camera: None,
        }
    }

    let mut painter = AppPainter::new(false);
    let mut frame = baseline.clone();
    // The sensor wrote over the whole buffer, footer band included.
    frame[footer_bytes..].fill(0xCD);
    assert!(
        painter.paint_footer(target(&mut frame, ground), context(), &before, true),
        "a camera frame that overwrote the band forces its footer back"
    );
    assert_eq!(&frame[footer_bytes..], &baseline[footer_bytes..]);
    assert_eq!(&frame[..footer_bytes], &baseline[..footer_bytes]);

    let unchanged = frame.clone();
    assert!(
        !painter.paint_footer(target(&mut frame, ground), context(), &before, false),
        "an untouched buffer with an unchanged footer is not repainted"
    );
    assert_eq!(frame, unchanged);

    assert!(painter.paint_footer(target(&mut frame, ground), context(), &after, false));
    assert_eq!(&frame[footer_bytes..], &after_full[footer_bytes..]);
    assert_eq!(
        &frame[..footer_bytes],
        &baseline[..footer_bytes],
        "a footer-only repaint leaves the content rows alone"
    );

    let remote = ScreenContext {
        fps_source: FpsSource::Remote,
        ..context()
    };
    assert!(
        painter.paint_footer(target(&mut frame, ground), remote, &after, false),
        "a source-icon change repaints the footer"
    );
    let mut expected = vec![0u8; WIDTH * HEIGHT * 2];
    let mut reference = AppPainter::new(false);
    reference.paint(
        ScreenTarget {
            screen_id: 0,
            frame: &mut expected,
            width: WIDTH,
            height: HEIGHT,
            ground,
            band_top: 0,
            camera: None,
        },
        remote,
        &after,
    );
    assert_eq!(&frame[footer_bytes..], &expected[footer_bytes..]);
    assert_eq!(&frame[..footer_bytes], &baseline[..footer_bytes]);
    assert!(
        !painter.paint_footer(target(&mut frame, ground), remote, &after, false),
        "the same source and footer do not repaint twice"
    );
}

#[test]
fn camera_paint_offers_raw_frame_and_real_readout_before_page_ink() {
    use core::cell::RefCell;

    struct Recorder {
        offer: RefCell<Option<(Vec<u8>, FrameOverrides)>>,
    }

    impl crate::render::RemoteSink for Recorder {
        fn offer_frame(&self, _frame: iot_core::drivers::capture::CapturedFrame<'_>) {}
        fn has_demand(&self, _screen_id: u8) -> bool {
            true
        }
        fn take_snapshot_request(&self, _screen_id: u8) -> bool {
            false
        }
        fn offer_snapshot_with_pixels(
            &self,
            _screen_id: u8,
            _snapshot: &FrameSnapshot,
            pixels: Option<iot_core::remote::ScenePixels<'_>>,
            overrides: FrameOverrides,
        ) {
            self.offer.replace(Some((
                pixels
                    .map(|pixels| pixels.pixels.to_vec())
                    .unwrap_or_default(),
                overrides,
            )));
        }
    }

    let recorder: &'static Recorder = Box::leak(Box::new(Recorder {
        offer: RefCell::new(None),
    }));
    let mut painter = crate::render::screen::output::RemoteOutput::new(
        Box::new(AppPainter::new(true)),
        recorder,
        true,
    );
    let raw: Vec<u8> = (0..WIDTH * HEIGHT * 2)
        .map(|index| (index % 251) as u8)
        .collect();
    let mut buffer = raw.clone();
    let snapshot = FrameSnapshot {
        page: PageId::Camera,
        ..FrameSnapshot::default()
    };
    let readout = iot_core::drivers::camera::CameraSnapshot {
        counters: iot_core::drivers::camera::CameraCounters {
            frames: 7,
            repeated: 0,
            restarts: 1,
            finished: 8,
        },
        starting: false,
        ..iot_core::drivers::camera::CameraSnapshot::STARTING
    };
    painter.paint_camera(
        ScreenTarget {
            screen_id: 0,
            frame: &mut buffer,
            width: WIDTH,
            height: HEIGHT,
            ground: None,
            band_top: 0,
            camera: None,
        },
        readout,
        context(),
        &snapshot,
    );
    let (offered, overrides) = recorder.offer.borrow_mut().take().expect("offer");
    assert_eq!(offered, raw, "resource carries the raw camera frame");
    assert_ne!(
        buffer, raw,
        "page ink is painted after the resource capture"
    );
    assert_eq!(overrides.camera, Some(readout));
    assert_eq!(overrides.fps, Some(60));
    assert_eq!(overrides.fps_source, Some(FpsSource::Panel));
    assert_eq!(overrides.debug, Some(true));
    assert_eq!(overrides.ground, Some(Some(Rgb(0, 0, 0))));
}

#[test]
fn a_banded_paint_matches_the_whole_frame_paint() {
    const BAND_ROWS: usize = 24;
    let ground = Some(Rgb(0, 0, 0));
    let paint_whole = |painter: &mut AppPainter, frame: &mut [u8], snapshot: &FrameSnapshot| {
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame,
                width: WIDTH,
                height: HEIGHT,
                ground,
                band_top: 0,
                camera: None,
            },
            context(),
            snapshot,
        );
    };
    let paint_bands = |painter: &mut AppPainter, frame: &mut [u8], snapshot: &FrameSnapshot| {
        let mut damages = Vec::new();
        for top in (0..HEIGHT).step_by(BAND_ROWS) {
            let rows = BAND_ROWS.min(HEIGHT - top);
            let start = top * WIDTH * 2;
            let end = start + rows * WIDTH * 2;
            frame[start..end].fill(0);
            painter.paint(
                ScreenTarget {
                    screen_id: 0,
                    frame: &mut frame[start..end],
                    width: WIDTH,
                    height: HEIGHT,
                    ground,
                    band_top: top,
                    camera: None,
                },
                context(),
                snapshot,
            );
            damages.push(painter.damage());
        }
        assert!(
            damages.windows(2).all(|pair| pair[0] == pair[1]),
            "every band names the same frame damage"
        );
        damages[0]
    };
    let assert_same = |label: &str, a: &[u8], b: &[u8]| {
        let diffs: Vec<_> = (0..WIDTH * HEIGHT)
            .filter(|&i| a[i * 2..i * 2 + 2] != b[i * 2..i * 2 + 2])
            .take(8)
            .map(|i| {
                (
                    i % WIDTH,
                    i / WIDTH,
                    u16::from_be_bytes([a[i * 2], a[i * 2 + 1]]),
                    u16::from_be_bytes([b[i * 2], b[i * 2 + 1]]),
                )
            })
            .collect();
        assert!(diffs.is_empty(), "{label}: {diffs:?}");
    };

    let mut whole_painter = AppPainter::new(false);
    let mut whole = vec![0u8; WIDTH * HEIGHT * 2];
    let mut band_painter = AppPainter::new(false);
    let mut banded = vec![0u8; WIDTH * HEIGHT * 2];
    for snapshot in [dialog_frame(5), dialog_frame(6)] {
        paint_whole(&mut whole_painter, &mut whole, &snapshot);
        let band_damage = paint_bands(&mut band_painter, &mut banded, &snapshot);
        assert_same("dialog banded vs whole", &banded, &whole);
        assert_eq!(band_damage, whole_painter.damage());
    }
    assert_eq!(band_painter.layout(), whole_painter.layout());

    let base = Services::default().snapshot(PageId::Text);
    let text_at = |left: i16, right: i16| {
        let mut pages = base;
        pages.scroll.areas[0].offset = left;
        pages.scroll.areas[1].offset = right;
        pages.scroll.moving = true;
        FrameSnapshot {
            page: PageId::Text,
            pages,
            ..FrameSnapshot::default()
        }
    };
    let mut whole_scroll_painter = AppPainter::new(false);
    let mut whole_scroll = vec![0u8; WIDTH * HEIGHT * 2];
    let mut band_scroll_painter = AppPainter::new(false);
    let mut band_scroll = vec![0u8; WIDTH * HEIGHT * 2];
    for snapshot in [text_at(0, 0), text_at(8, 4), text_at(16, 12)] {
        paint_whole(&mut whole_scroll_painter, &mut whole_scroll, &snapshot);
        let band_damage = paint_bands(&mut band_scroll_painter, &mut band_scroll, &snapshot);
        let mut fresh = AppPainter::new(false);
        let mut fresh_frame = vec![0u8; WIDTH * HEIGHT * 2];
        paint_whole(&mut fresh, &mut fresh_frame, &snapshot);
        assert_same("scroll banded vs fresh", &band_scroll, &fresh_frame);
        assert_same("scroll whole vs fresh", &whole_scroll, &fresh_frame);
        assert_eq!(band_damage, whole_scroll_painter.damage());
    }
    assert_eq!(band_scroll_painter.layout(), whole_scroll_painter.layout());
}

#[test]
fn a_planned_band_frame_draws_only_damage_and_matches_whole_frame_pixels() {
    const BAND_ROWS: usize = 24;
    let ground = Some(Rgb(0, 0, 0));
    let ctx = context();
    let paint_whole = |painter: &mut AppPainter, frame: &mut [u8], snapshot: &FrameSnapshot| {
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame,
                width: WIDTH,
                height: HEIGHT,
                ground,
                band_top: 0,
                camera: None,
            },
            ctx,
            snapshot,
        );
    };
    let paint_planned =
        |painter: &mut AppPainter, frame: &mut [u8], snapshot: &FrameSnapshot| -> FrameDamage {
            let info = iot_core::drivers::surface::ScreenFrameInfo {
                screen_id: 0,
                width: WIDTH,
                height: HEIGHT,
                strip_rows: BAND_ROWS,
                ground,
            };
            let damage = painter
                .begin_frame(info, ctx, snapshot)
                .expect("banded page frame is planned");
            for top in (0..HEIGHT).step_by(BAND_ROWS) {
                let rows = BAND_ROWS.min(HEIGHT - top);
                let touched = damage.is_full()
                    || damage.rects().iter().any(|rect| {
                        usize::from(rect.y) < top + rows && usize::from(rect.bottom()) > top
                    });
                if !touched {
                    continue;
                }
                let start = top * WIDTH * 2;
                let end = start + rows * WIDTH * 2;
                frame[start..end].fill(0);
                painter.paint(
                    ScreenTarget {
                        screen_id: 0,
                        frame: &mut frame[start..end],
                        width: WIDTH,
                        height: HEIGHT,
                        ground,
                        band_top: top,
                        camera: None,
                    },
                    ctx,
                    snapshot,
                );
            }
            painter.end_frame(ctx, snapshot);
            damage
        };
    let assert_damage_same = |label: &str, a: &[u8], b: &[u8], damage: FrameDamage| {
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let inside = damage.is_full()
                    || damage.rects().iter().any(|rect| {
                        x >= usize::from(rect.x)
                            && x < usize::from(rect.right())
                            && y >= usize::from(rect.y)
                            && y < usize::from(rect.bottom())
                    });
                if inside {
                    let at = (y * WIDTH + x) * 2;
                    assert_eq!(
                        a[at..at + 2],
                        b[at..at + 2],
                        "{label} differs at ({x}, {y})"
                    );
                }
            }
        }
    };

    let mut whole_painter = AppPainter::new(false);
    let mut whole = vec![0u8; WIDTH * HEIGHT * 2];
    let mut band_painter = AppPainter::new(false);
    let mut banded = vec![0u8; WIDTH * HEIGHT * 2];
    let first = dialog_frame(5);
    paint_whole(&mut whole_painter, &mut whole, &first);
    let damage = paint_planned(&mut band_painter, &mut banded, &first);
    assert!(damage.is_full());
    assert_eq!(banded, whole, "a full frame is identical in both paths");
    assert_eq!(band_painter.layout(), whole_painter.layout());

    let second = dialog_frame(6);
    paint_whole(&mut whole_painter, &mut whole, &second);
    let damage = paint_planned(&mut band_painter, &mut banded, &second);
    assert!(!damage.is_full(), "the dialog change is a partial patch");
    assert_eq!(damage, whole_painter.damage());
    assert_damage_same("dialog", &banded, &whole, damage);
    assert_eq!(band_painter.layout(), whole_painter.layout());

    let base = Services::default().snapshot(PageId::Text);
    let text_at = |left: i16, right: i16| {
        let mut pages = base;
        pages.scroll.areas[0].offset = left;
        pages.scroll.areas[1].offset = right;
        pages.scroll.moving = true;
        FrameSnapshot {
            page: PageId::Text,
            pages,
            ..FrameSnapshot::default()
        }
    };
    let mut scroll_painter = AppPainter::new(false);
    let mut scroll = vec![0u8; WIDTH * HEIGHT * 2];
    let mut scroll_whole_painter = AppPainter::new(false);
    let mut scroll_whole = vec![0u8; WIDTH * HEIGHT * 2];
    for snapshot in [text_at(0, 0), text_at(8, 4), text_at(16, 12)] {
        paint_whole(&mut scroll_whole_painter, &mut scroll_whole, &snapshot);
        let damage = paint_planned(&mut scroll_painter, &mut scroll, &snapshot);
        assert_eq!(damage, scroll_whole_painter.damage());
        assert_damage_same("scroll", &scroll, &scroll_whole, damage);
        assert_eq!(scroll_painter.layout(), scroll_whole_painter.layout());
    }
}

#[test]
fn remote_output_reassembles_banded_frames_before_offering_them() {
    use crate::render::RemoteSink;
    use core::cell::{Cell, RefCell};

    struct Recorder {
        offered: RefCell<Option<(Vec<u8>, usize, usize)>>,
        offers: Cell<usize>,
    }

    impl RemoteSink for Recorder {
        fn offer_frame(&self, _frame: iot_core::drivers::capture::CapturedFrame<'_>) {}
        fn has_demand(&self, _screen_id: u8) -> bool {
            true
        }
        fn take_snapshot_request(&self, _screen_id: u8) -> bool {
            false
        }
        fn offer_snapshot_with_pixels(
            &self,
            _screen_id: u8,
            _snapshot: &FrameSnapshot,
            pixels: Option<iot_core::remote::ScenePixels<'_>>,
            _overrides: FrameOverrides,
        ) {
            self.offers.set(self.offers.get() + 1);
            let pixels = pixels.expect("scene pixels");
            self.offered
                .replace(Some((pixels.pixels.to_vec(), pixels.width, pixels.height)));
        }
    }

    let recorder: &'static Recorder = Box::leak(Box::new(Recorder {
        offered: RefCell::new(None),
        offers: Cell::new(0),
    }));
    let mut remote = crate::render::screen::output::RemoteOutput::new(
        Box::new(AppPainter::new(false)),
        recorder,
        false,
    );
    let snapshot = dialog_frame(6);
    let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
    for top in (0..HEIGHT).step_by(24) {
        let rows = 24.min(HEIGHT - top);
        let start = top * WIDTH * 2;
        let end = start + rows * WIDTH * 2;
        frame[start..end].fill(0);
        remote.paint(
            ScreenTarget {
                screen_id: 0,
                frame: &mut frame[start..end],
                width: WIDTH,
                height: HEIGHT,
                ground: Some(Rgb(0, 0, 0)),
                band_top: top,
                camera: None,
            },
            context(),
            &snapshot,
        );
        if end < frame.len() {
            assert!(
                recorder.offered.borrow().is_none(),
                "no partial band reaches the remote sink"
            );
        }
    }
    assert_eq!(recorder.offers.get(), 1);
    let (offered, width, height) = recorder.offered.borrow_mut().take().expect("offer");
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(offered, frame, "the offer holds every assembled band");
}

#[test]
fn remote_output_tracks_planned_band_damage_and_rebuilds_after_a_demand_gap() {
    use crate::render::RemoteSink;
    use core::cell::{Cell, RefCell};

    let _capture = crate::runtime::feature::remote::capture_test_lock();

    struct Recorder {
        offered: RefCell<Option<(Vec<u8>, usize, usize)>>,
        offers: Cell<usize>,
        demand: Cell<bool>,
    }

    impl RemoteSink for Recorder {
        fn offer_frame(&self, _frame: iot_core::drivers::capture::CapturedFrame<'_>) {}
        fn has_demand(&self, _screen_id: u8) -> bool {
            self.demand.get()
        }
        fn take_snapshot_request(&self, _screen_id: u8) -> bool {
            false
        }
        fn offer_snapshot_with_pixels(
            &self,
            _screen_id: u8,
            _snapshot: &FrameSnapshot,
            pixels: Option<iot_core::remote::ScenePixels<'_>>,
            _overrides: FrameOverrides,
        ) {
            self.offers.set(self.offers.get() + 1);
            let pixels = pixels.expect("scene pixels");
            self.offered
                .replace(Some((pixels.pixels.to_vec(), pixels.width, pixels.height)));
        }
    }

    let recorder: &'static Recorder = Box::leak(Box::new(Recorder {
        offered: RefCell::new(None),
        offers: Cell::new(0),
        demand: Cell::new(true),
    }));
    let mut remote = crate::render::screen::output::RemoteOutput::new(
        Box::new(AppPainter::new(false)),
        recorder,
        false,
    );
    let ctx = context();
    let ground = Some(Rgb(0, 0, 0));
    let mut band = vec![0u8; 24 * WIDTH * 2];
    let mut run = |remote: &mut crate::render::screen::output::RemoteOutput,
                   snapshot: &FrameSnapshot|
     -> FrameDamage {
        let info = iot_core::drivers::surface::ScreenFrameInfo {
            screen_id: 0,
            width: WIDTH,
            height: HEIGHT,
            strip_rows: 24,
            ground,
        };
        let damage = remote
            .begin_frame(info, ctx, snapshot)
            .expect("planned remote frame");
        for top in (0..HEIGHT).step_by(24) {
            let rows = 24.min(HEIGHT - top);
            let touched = damage.is_full()
                || damage.rects().iter().any(|rect| {
                    usize::from(rect.y) < top + rows && usize::from(rect.bottom()) > top
                });
            if !touched {
                continue;
            }
            band[..rows * WIDTH * 2].fill(0);
            remote.paint(
                ScreenTarget {
                    screen_id: 0,
                    frame: &mut band[..rows * WIDTH * 2],
                    width: WIDTH,
                    height: HEIGHT,
                    band_top: top,
                    ground,
                    camera: None,
                },
                ctx,
                snapshot,
            );
        }
        remote.end_frame(ctx, snapshot);
        damage
    };
    let whole = |snapshot: &FrameSnapshot| {
        let mut painter = AppPainter::new(false);
        let mut frame = vec![0u8; WIDTH * HEIGHT * 2];
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame: &mut frame,
                width: WIDTH,
                height: HEIGHT,
                band_top: 0,
                ground,
                camera: None,
            },
            ctx,
            snapshot,
        );
        frame
    };

    let first = dialog_frame(5);
    assert!(run(&mut remote, &first).is_full());
    let (offered, width, height) = recorder.offered.borrow_mut().take().expect("first offer");
    assert_eq!((width, height), (WIDTH, HEIGHT));
    assert_eq!(offered, whole(&first));

    let second = dialog_frame(6);
    assert!(!run(&mut remote, &second).is_full());
    let (offered, _, _) = recorder.offered.borrow_mut().take().expect("partial offer");
    assert_eq!(
        offered,
        whole(&second),
        "a partial frame patches the retained frame"
    );

    recorder.demand.set(false);
    let _ = run(&mut remote, &dialog_frame(7));
    assert_eq!(recorder.offers.get(), 2, "a demand gap offers nothing");

    recorder.demand.set(true);
    let last = dialog_frame(8);
    assert!(
        run(&mut remote, &last).is_full(),
        "demand returning rebuilds the retained frame whole"
    );
    let (offered, _, _) = recorder.offered.borrow_mut().take().expect("rebuilt offer");
    assert_eq!(offered, whole(&last));
    assert_eq!(recorder.offers.get(), 3);
}

#[cfg(feature = "remote")]
#[test]
fn remote_demand_gates_pixel_capture_and_projects_each_form() {
    use crate::runtime::feature::remote::hub::{Form, RemoteHub};
    use crate::runtime::feature::remote::wire::{CAP_JPEG, CAP_SCENE};
    use iot_core::drivers::capture;
    use iot_core::remote::FrameKind;

    let _capture = crate::runtime::feature::remote::capture_test_lock();
    let hub: &'static RemoteHub = Box::leak(Box::new(RemoteHub::new()));
    let current = hub.current_generations(0).expect("the physical screen");
    assert!(!capture::wanted(0));
    assert!(!hub.has_demand(0));

    let mut scratch = vec![0u8; WIDTH * HEIGHT * 2];
    let mut painter = crate::render::screen::output::RemoteOutput::new(
        Box::new(AppPainter::new(false)),
        hub,
        false,
    );
    let snapshot = FrameSnapshot::default();
    let paint = |painter: &mut crate::render::screen::output::RemoteOutput, buffer: &mut [u8]| {
        painter.paint(
            ScreenTarget {
                screen_id: 0,
                frame: buffer,
                width: WIDTH,
                height: HEIGHT,
                ground: Some(Rgb(0, 0, 0)),
                band_top: 0,
                camera: None,
            },
            context(),
            &snapshot,
        );
    };

    // No view: painting touches no remote path and requests no mirror capture.
    paint(&mut painter, &mut scratch);
    assert!(!capture::wanted(0));

    let (scene, _, _) = hub
        .attach(Form::Scene, 0, current, CAP_SCENE)
        .expect("scene view");
    paint(&mut painter, &mut scratch);
    let scene_frame = hub.take_outgoing(scene).expect("scene baseline");
    assert!(matches!(
        scene_frame.kind,
        FrameKind::Baseline | FrameKind::Patch
    ));
    hub.detach(scene);

    let (mirror, _, _) = hub
        .attach(Form::Mirror, 0, current, CAP_JPEG)
        .expect("mirror view");
    assert!(capture::wanted(0), "mirror views hold the capture demand");
    paint(&mut painter, &mut scratch);
    let keyframe = hub.take_outgoing(mirror).expect("mirror keyframe");
    assert_eq!(keyframe.kind, FrameKind::Keyframe);
    assert!(keyframe.payload.starts_with(&[0xff, 0xd8]));
    hub.detach(mirror);
    assert!(!capture::wanted(0), "the last mirror view drops the demand");
    assert!(!hub.has_demand(0));

    let camera = FrameSnapshot {
        page: PageId::Camera,
        ..FrameSnapshot::default()
    };
    let paint_camera = |painter: &mut crate::render::screen::output::RemoteOutput,
                        buffer: &mut [u8]| {
        painter.paint_camera(
            ScreenTarget {
                screen_id: 0,
                frame: buffer,
                width: WIDTH,
                height: HEIGHT,
                ground: None,
                band_top: 0,
                camera: None,
            },
            iot_core::drivers::camera::CameraSnapshot::STARTING,
            context(),
            &camera,
        );
    };

    let (scene, _, _) = hub
        .attach(Form::Scene, 0, current, CAP_SCENE)
        .expect("scene view");
    paint_camera(&mut painter, &mut scratch);
    let mut scene_frame = hub.take_outgoing(scene).expect("camera scene output");
    let mut saw_baseline = false;
    for _ in 0..128 {
        if matches!(scene_frame.kind, FrameKind::Baseline | FrameKind::Patch) {
            saw_baseline = true;
            break;
        }
        assert_eq!(
            scene_frame.kind,
            FrameKind::Resource,
            "camera frames lead with resource chunks before the snapshot baseline"
        );
        assert!(hub.ack(scene, scene_frame.seq));
        scene_frame = hub.take_outgoing(scene).expect("next camera scene chunk");
    }
    assert!(saw_baseline, "camera scene eventually sends a baseline");
    hub.detach(scene);

    let (mirror, _, _) = hub
        .attach(Form::Mirror, 0, current, CAP_JPEG)
        .expect("mirror view");
    paint_camera(&mut painter, &mut scratch);
    let keyframe = hub.take_outgoing(mirror).expect("camera mirror keyframe");
    assert_eq!(keyframe.kind, FrameKind::Keyframe);
    assert!(keyframe.payload.starts_with(&[0xff, 0xd8]));
    hub.detach(mirror);
    assert!(!capture::wanted(0));
    assert!(!hub.has_demand(0));
}
