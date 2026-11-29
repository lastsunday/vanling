use super::*;
use crate::services::{LocalPage, Service};
use crate::shared::route::PageId;
use crate::shared::ui::scroll::{LINE_PX, STEP_LINES};
use iot_core::drivers::input::SwipeDirection;
use iot_core::ui::{Layout, MAX_NODES, TEXT_BYTES};

fn sample(points: &[(iot_core::drivers::input::TouchStatus, u8, u16, u16)]) -> InputEvent {
    use iot_core::drivers::input::{MAX_TOUCH_POINTS, TouchEvent, TouchPoint, TouchStatus};
    let mut event = TouchEvent {
        points: [TouchPoint {
            status: TouchStatus::Release,
            id: 0,
            x: 0,
            y: 0,
        }; MAX_TOUCH_POINTS],
        len: points.len() as u8,
    };
    for (slot, &(status, id, x, y)) in points.iter().enumerate() {
        event.points[slot] = TouchPoint { status, id, x, y };
    }
    InputEvent::Touch(event)
}

/// Feeds one raw sample and routes every folded gesture, including the ones the
/// aggregator buffered behind the first.
fn drive(
    agg: &mut iot_core::drivers::input::TouchGestures,
    page: &mut TextPage,
    event: InputEvent,
    now_ms: u64,
) {
    use iot_core::drivers::input::EventAggregator;
    let mut next = agg.feed(event, now_ms);
    while let Some(event) = next {
        if let Some(intent) = hit(page, &InputIntent { source: 0, event }) {
            apply(page, expect_text(intent));
        }
        next = agg.tick(now_ms);
    }
}

#[test]
fn two_fingers_land_and_scroll_both_regions_end_to_end() {
    use iot_core::drivers::input::{TouchGestures, TouchStatus};

    let mut page = TextPage::default();
    let (x0, y0) = center(&page.scroll.areas()[0]);
    let (x1, y1) = center(&page.scroll.areas()[1]);
    let mut agg = TouchGestures::new();
    drive(
        &mut agg,
        &mut page,
        sample(&[
            (TouchStatus::Down, 0, x0, y0),
            (TouchStatus::Down, 1, x1, y1),
        ]),
        0,
    );
    for step in 1..=4u16 {
        drive(
            &mut agg,
            &mut page,
            sample(&[
                (TouchStatus::Contact, 0, x0, y0 - step * 4),
                (TouchStatus::Contact, 1, x1, y1 - step * 2),
            ]),
            u64::from(step) * 10,
        );
    }
    assert_eq!(page.scroll.areas()[0].offset, 16);
    assert_eq!(page.scroll.areas()[1].offset, 8);
}

fn gesture(event: GestureEvent) -> InputIntent {
    InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    }
}

fn swipe(direction: SwipeDirection, x: u16, y: u16) -> InputIntent {
    gesture(GestureEvent::Swipe {
        id: 0,
        direction,
        x,
        y,
        end_x: x,
        end_y: y,
        held_ms: 100,
        distance_px: 120,
        at_ms: 500,
    })
}

fn center(area: &iot_core::ui::ScrollInfo) -> (u16, u16) {
    (
        u16::try_from(area.rect.x + area.rect.w / 2).expect("a panel x"),
        u16::try_from(area.rect.y + area.rect.h / 2).expect("a panel y"),
    )
}

fn hit(page: &mut TextPage, intent: &InputIntent) -> Option<BusinessIntent> {
    page.bind(intent, &DeviceState::default(), &Layout::EMPTY)
}

fn apply(page: &mut TextPage, intent: TextIntent) {
    let mut state = DeviceState::default();
    page.apply(&BusinessIntent::Text(intent), &mut state);
}

#[test]
fn a_lone_feed_and_a_carriage_pair_both_break_at_the_same_width() {
    const RUN: &[u8] = b"one\r\ntwo\nthree";
    let page = TextPage::default();
    let width = usize::try_from(page.scroll.areas()[0].rect.w).expect("a panel width");
    let paragraph = iot_core::ui::typeset::wrap(
        RUN,
        width,
        iot_core::ui::typeset::MAX_LINES,
        FontMetrics::at(u16::from(WRAP_PX)),
    );
    let lines = &paragraph.lines[..paragraph.count];
    let starts: alloc::vec::Vec<usize> = lines.iter().map(|line| line.start).collect();
    let ends: alloc::vec::Vec<usize> = lines.iter().map(|line| line.end).collect();
    assert_eq!(starts, [0, 5, 9], "neither break swallows the next line");
    assert_eq!(
        ends,
        [3, 8, 14],
        "the pair breaks at the return, the feed at itself"
    );
    let rendered: alloc::vec::Vec<&str> = lines
        .iter()
        .map(|line| core::str::from_utf8(&RUN[line.start..line.end]).expect("UTF-8"))
        .collect();
    assert_eq!(rendered, ["one", "two", "three"]);
}

#[test]
fn the_wrap_paragraph_is_covered_by_the_bitmap_face() {
    let face = iot_core::ui::font::Face::new();
    let missing: alloc::string::String = core::str::from_utf8(WRAP_RUN)
        .expect("the sample is UTF-8")
        .chars()
        .filter(|ch| !ch.is_control() && !face.has(*ch))
        .collect();
    assert!(
        missing.is_empty(),
        "the bitmap table lacks {missing}; rerun `cargo run -p iot-tool -- font`"
    );
}

#[test]
fn the_row_count_matches_the_snapshot() {
    assert_eq!(ROWS.len(), TEXT_ROWS);
}

#[test]
fn every_row_fits_the_glyph_region() {
    let page = TextPage::default();
    let face = Face::new();
    let width = usize::try_from(page.scroll.areas()[1].rect.w).expect("a panel width");
    assert!(width > 0);
    for row in ROWS {
        assert!(
            face.measure(row) <= width,
            "{:?} is {} px",
            core::str::from_utf8(row).unwrap_or("?"),
            face.measure(row)
        );
    }
}

#[test]
fn both_regions_have_somewhere_to_go() {
    let page = TextPage::default();
    for area in page.scroll.areas() {
        assert!(area.max() > 0, "region {:?} fits its box", area.id);
    }
}

#[test]
fn the_regions_scroll_independently() {
    let mut page = TextPage::default();
    page.scroll.scroll(0, STEP_LINES, 0);
    let wrap = page.scroll.areas()[0].offset;
    assert_eq!(
        wrap,
        i16::from(STEP_LINES) * wrap_line_px(),
        "the Wrap region steps by its own line, not the table's 12 px one"
    );
    assert_eq!(page.scroll.areas()[1].offset, 0);
    page.scroll.scroll(1, STEP_LINES, 0);
    assert_eq!(
        page.scroll.areas()[1].offset,
        i16::from(STEP_LINES) * LINE_PX
    );
    assert_eq!(page.scroll.areas()[0].offset, wrap);
}

#[test]
fn a_swipe_inside_a_region_asks_that_region_to_release() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    assert_eq!(
        hit(&mut page, &swipe(SwipeDirection::Up, x, y)),
        Some(BusinessIntent::Text(TextIntent::Release {
            id: 0,
            area: 1,
            lines: STEP_LINES,
            speed: 1_200,
            at_ms: Some(500),
        }))
    );
}

#[test]
fn a_horizontal_swipe_releases_without_stepping_and_an_outside_one_is_ignored() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[0]);
    assert_eq!(
        hit(&mut page, &swipe(SwipeDirection::Left, x, y)),
        Some(BusinessIntent::Text(TextIntent::Release {
            id: 0,
            area: 0,
            lines: 0,
            speed: 0,
            at_ms: Some(500),
        }))
    );
    assert_eq!(hit(&mut page, &swipe(SwipeDirection::Up, 0, 0)), None);
}

#[test]
fn a_drag_moves_the_region_with_the_finger() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    let press = hit(&mut page, &gesture(GestureEvent::Press { id: 0, x, y }))
        .expect("a press inside the region");
    apply(&mut page, expect_text(press));
    let drag = hit(
        &mut page,
        &gesture(GestureEvent::Drag {
            id: 0,
            x,
            y: y - 24,
            at_ms: 100,
        }),
    )
    .expect("a drag");
    apply(&mut page, expect_text(drag));
    assert_eq!(page.scroll.areas()[1].offset, 24, "the content follows up");
}

#[test]
fn a_release_after_a_drag_flings_without_stepping() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    apply(
        &mut page,
        TextIntent::Press {
            id: 0,
            area: 1,
            y: i16::try_from(y).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 0,
            x,
            y: y - 20,
            at_ms: 100,
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 0,
            x,
            y: y - 40,
            at_ms: 120,
        },
    );
    let moved = page.scroll.areas()[1].offset;
    apply(
        &mut page,
        TextIntent::Release {
            id: 0,
            area: 1,
            lines: STEP_LINES,
            speed: 1_600,
            at_ms: Some(130),
        },
    );
    assert!(page.scroll.areas()[1].offset >= moved, "no step was added");
    assert!(page.scroll.moving(), "the release flings");
}

#[test]
fn a_release_long_after_the_last_sample_does_not_fling() {
    let mut page = TextPage::default();
    apply(
        &mut page,
        TextIntent::Press {
            id: 0,
            area: 1,
            y: 40,
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 0,
            x: 0,
            y: 20,
            at_ms: 100,
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 0,
            x: 0,
            y: 0,
            at_ms: 120,
        },
    );
    apply(
        &mut page,
        TextIntent::Release {
            id: 0,
            area: 1,
            lines: 0,
            speed: 0,
            at_ms: Some(900),
        },
    );
    assert!(
        !page.scroll.moving(),
        "a finger that stopped moving before the lift must not fling"
    );
}

#[test]
fn a_hold_never_flings_whatever_the_drag_tail_measured() {
    let mut page = TextPage::default();
    apply(
        &mut page,
        TextIntent::Press {
            id: 0,
            area: 1,
            y: 40,
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 0,
            x: 0,
            y: 20,
            at_ms: 100,
        },
    );
    apply(
        &mut page,
        TextIntent::Release {
            id: 0,
            area: 1,
            lines: 0,
            speed: 0,
            at_ms: None,
        },
    );
    assert!(!page.scroll.moving(), "a long press is not a flick");
}

#[test]
fn a_fast_swipe_without_a_drag_still_steps() {
    let mut page = TextPage::default();
    apply(
        &mut page,
        TextIntent::Release {
            id: 0,
            area: 1,
            lines: STEP_LINES,
            speed: 0,
            at_ms: Some(0),
        },
    );
    assert_eq!(
        page.scroll.areas()[1].offset,
        i16::from(STEP_LINES) * LINE_PX
    );
}

#[test]
fn a_tap_after_a_drag_does_not_step() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    apply(
        &mut page,
        TextIntent::Press {
            id: 0,
            area: 1,
            y: i16::try_from(y).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 0,
            x,
            y: y - 10,
            at_ms: 100,
        },
    );
    let moved = page.scroll.areas()[1].offset;
    apply(
        &mut page,
        TextIntent::Release {
            id: 0,
            area: 1,
            lines: 0,
            speed: 0,
            at_ms: Some(110),
        },
    );
    assert_eq!(page.scroll.areas()[1].offset, moved);
}

#[test]
fn two_fingers_drag_two_regions_at_once() {
    let mut page = TextPage::default();
    let (x0, y0) = center(&page.scroll.areas()[0]);
    let (x1, y1) = center(&page.scroll.areas()[1]);
    apply(
        &mut page,
        TextIntent::Press {
            id: 1,
            area: 0,
            y: i16::try_from(y0).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Press {
            id: 2,
            area: 1,
            y: i16::try_from(y1).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 1,
            x: x0,
            y: y0 - 20,
            at_ms: 100,
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 2,
            x: x1,
            y: y1 - 8,
            at_ms: 100,
        },
    );
    assert_eq!(page.scroll.areas()[0].offset, 20);
    assert_eq!(
        page.scroll.areas()[1].offset,
        8,
        "the second finger moved its own region"
    );
}

#[test]
fn lifting_one_finger_leaves_the_other_dragging() {
    let mut page = TextPage::default();
    let (x0, y0) = center(&page.scroll.areas()[0]);
    let (x1, y1) = center(&page.scroll.areas()[1]);
    apply(
        &mut page,
        TextIntent::Press {
            id: 1,
            area: 0,
            y: i16::try_from(y0).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Press {
            id: 2,
            area: 1,
            y: i16::try_from(y1).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 1,
            x: x0,
            y: y0 - 10,
            at_ms: 100,
        },
    );
    apply(
        &mut page,
        TextIntent::Release {
            id: 1,
            area: 0,
            lines: 0,
            speed: 0,
            at_ms: Some(110),
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 2,
            x: x1,
            y: y1 - 16,
            at_ms: 200,
        },
    );
    assert_eq!(page.scroll.areas()[0].offset, 10);
    assert_eq!(page.scroll.areas()[1].offset, 16);
}

#[test]
fn both_regions_fling_when_both_fingers_lift() {
    let mut page = TextPage::default();
    for (id, area) in [(1u8, 0u8), (2, 1)] {
        apply(&mut page, TextIntent::Press { id, area, y: 40 });
        apply(
            &mut page,
            TextIntent::Drag {
                id,
                x: 0,
                y: 20,
                at_ms: 100,
            },
        );
        apply(
            &mut page,
            TextIntent::Drag {
                id,
                x: 0,
                y: 0,
                at_ms: 120,
            },
        );
    }
    apply(
        &mut page,
        TextIntent::Release {
            id: 1,
            area: 0,
            lines: 0,
            speed: 1_600,
            at_ms: Some(130),
        },
    );
    apply(
        &mut page,
        TextIntent::Release {
            id: 2,
            area: 1,
            lines: 0,
            speed: 1_600,
            at_ms: Some(130),
        },
    );
    assert!(page.scroll.moving(), "both regions kept their speed");
    let before = (page.scroll.areas()[0].offset, page.scroll.areas()[1].offset);
    page.tick(16);
    assert!(page.scroll.areas()[0].offset > before.0);
    assert!(page.scroll.areas()[1].offset > before.1);
}

#[test]
fn a_drag_without_a_press_claims_its_region_where_it_lands() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    let first = hit(
        &mut page,
        &gesture(GestureEvent::Drag {
            id: 7,
            x,
            y,
            at_ms: 100,
        }),
    )
    .expect("a drag inside the region");
    let intent = expect_text(first);
    assert!(
        matches!(intent, TextIntent::Drag { id: 7, .. }),
        "the drag reaches the page unclaimed"
    );
    apply(&mut page, intent);
    assert_eq!(
        page.scroll.areas()[1].offset,
        0,
        "claiming sets the baseline at the current point, not the lost press"
    );
    let second = hit(
        &mut page,
        &gesture(GestureEvent::Drag {
            id: 7,
            x,
            y: y - 18,
            at_ms: 120,
        }),
    )
    .expect("a second drag");
    apply(&mut page, expect_text(second));
    assert_eq!(
        page.scroll.areas()[1].offset,
        18,
        "the region follows the finger that never pressed"
    );
    assert_eq!(page.scroll.areas()[0].offset, 0);
}

#[test]
fn a_press_outside_a_box_that_drags_in_still_releases_it() {
    use iot_core::drivers::input::{TouchGestures, TouchStatus};

    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let (x, y) = center(&area);
    let header = u16::try_from(area.rect.y - 1).expect("a header row");
    let mut agg = TouchGestures::new();
    drive(
        &mut agg,
        &mut page,
        sample(&[(TouchStatus::Down, 0, x, header)]),
        0,
    );
    drive(
        &mut agg,
        &mut page,
        sample(&[(TouchStatus::Contact, 0, x, header + 20)]),
        10,
    );
    drive(
        &mut agg,
        &mut page,
        sample(&[(TouchStatus::Release, 0, x, header + 20)]),
        40,
    );
    assert!(
        page.drag.iter().all(Option::is_none),
        "the lift frees the region the drag claimed, not the header it landed on"
    );
    drive(
        &mut agg,
        &mut page,
        sample(&[(TouchStatus::Down, 1, x, y)]),
        100,
    );
    drive(
        &mut agg,
        &mut page,
        sample(&[(TouchStatus::Contact, 1, x, y - 10)]),
        110,
    );
    assert_eq!(page.scroll.areas()[0].offset, 10);
}

#[test]
fn a_drag_outside_both_regions_claims_nothing() {
    let mut page = TextPage::default();
    apply(
        &mut page,
        TextIntent::Drag {
            id: 9,
            x: 0,
            y: 0,
            at_ms: 100,
        },
    );
    assert!(page.drag.iter().all(Option::is_none));
    assert_eq!(page.scroll.areas()[0].offset, 0);
    assert_eq!(page.scroll.areas()[1].offset, 0);
}

#[test]
fn a_third_finger_is_ignored() {
    let mut page = TextPage::default();
    let (x0, y0) = center(&page.scroll.areas()[0]);
    apply(
        &mut page,
        TextIntent::Press {
            id: 1,
            area: 0,
            y: i16::try_from(y0).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Press {
            id: 3,
            area: 0,
            y: i16::try_from(y0).unwrap(),
        },
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 3,
            x: x0,
            y: y0 - 30,
            at_ms: 100,
        },
    );
    assert_eq!(
        page.scroll.areas()[0].offset,
        0,
        "the held finger still owns the region"
    );
    apply(
        &mut page,
        TextIntent::Drag {
            id: 1,
            x: x0,
            y: y0 - 12,
            at_ms: 100,
        },
    );
    assert_eq!(page.scroll.areas()[0].offset, 12);
}

#[test]
fn hiding_the_page_drops_the_offsets_and_the_glide() {
    let mut page = TextPage::default();
    page.scroll.scroll(0, STEP_LINES, 1_600);
    assert!(page.scroll.moving());
    page.on_hide();
    assert_eq!(page.scroll.areas()[0].offset, 0);
    assert!(!page.scroll.moving());
}

#[test]
fn the_sample_rows_have_no_missing_glyphs() {
    assert_eq!(missing(&Face::new()), 0);
    assert!(ascii_complete(&Face::new()));
}

#[test]
fn the_declaration_fits_its_arena() {
    let page = TextPage::default();
    let mut snapshot = FrameSnapshot::default();
    snapshot.pages.text = page.text;
    let mut ui = headless();
    declare(&snapshot, &mut ui);
    assert_eq!(
        usize::from(page.text.line_count),
        TEXT_LINES,
        "the sample must fill the window, or the truncation test proves nothing"
    );
    assert!(
        ui.node_count() <= MAX_NODES,
        "the text page declared {} nodes",
        ui.node_count()
    );
    assert!(
        ui.text_bytes() <= TEXT_BYTES,
        "the text page copied {} B of run",
        ui.text_bytes()
    );
}

#[test]
fn the_ascii_rows_are_one_cell_wide() {
    let face = Face::new();
    for row in &ROWS[..4] {
        for ch in core::str::from_utf8(row).unwrap_or_default().chars() {
            if ch != ' ' {
                assert_eq!(face.advance(ch), 6, "{ch} is not one cell");
            }
        }
    }
}

#[test]
fn the_bars_land_on_the_same_column() {
    let face = Face::new();
    let ends: alloc::vec::Vec<usize> = ROWS[5..9]
        .iter()
        .map(|row| face.measure(&row[..row.len() - 1]))
        .collect();
    assert_eq!(ends, [120, 120, 120, 120]);
}

#[test]
fn a_pure_scroll_shifts_by_the_offset_delta() {
    let shift =
        crate::shared::scroll::shift(&scroll_frame(10), &scroll_frame(16)).expect("a scroll");
    assert_eq!(shift.shifts(), [6, 6]);
}

#[test]
fn a_change_beyond_the_offset_is_not_a_scroll() {
    let before = scroll_frame(10);
    let mut after = scroll_frame(16);
    after.pages.text.line_count = 3;
    assert_eq!(crate::shared::scroll::shift(&before, &after), None);
    let mut after = scroll_frame(16);
    after.page = PageId::Network;
    assert_eq!(crate::shared::scroll::shift(&before, &after), None);
}

#[test]
fn the_frame_that_ends_a_fling_moves_nothing() {
    let before = scroll_frame(10);
    let mut after = scroll_frame(10);
    after.pages.text.moving = false;
    let shift = crate::shared::scroll::shift(&before, &after).expect("the frame that ends a fling");
    assert_eq!(shift.shifts(), [0, 0]);
}

fn scroll_frame(offset: i16) -> FrameSnapshot {
    let area = |x| ScrollAreaViewData {
        rect: Rect::new(x, 40, 100, 30),
        header: Rect::new(x, 27, 104, 13),
        gutter: Rect::new(x + 102, 40, 2, 30),
        offset,
        max: 100,
        bar: true,
    };
    FrameSnapshot {
        page: PageId::Text,
        pages: PageSnapshot {
            text: TextSnapshot {
                areas: [area(10), area(170)],
                moving: true,
                ..TextSnapshot::default()
            },
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    }
}

fn expect_text(intent: BusinessIntent) -> TextIntent {
    match intent {
        BusinessIntent::Text(intent) => intent,
        other => panic!("expected a text intent, got {other:?}"),
    }
}
