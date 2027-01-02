use super::*;
use crate::services::LocalPage;
use crate::services::files::{FilesPageListing, FilesRow};
use crate::services::testkit;
use crate::services::tests::render_snapshot;
use crate::shared::i18n::Lang;
use crate::shared::intent::{BusinessIntent, ClipboardIntent, MediaIntent, NavigationIntent};
use crate::shared::model::{Backed, Command, FilePath, LocalMediaKind, MediaCommand};
use crate::shared::route::PageId;
use crate::shared::snapshot::{ScrollFrame, shift};
use crate::shared::ui::foundation::selection::word_at;
use crate::shared::ui::interaction::recognize::TouchGestures;
use crate::shared::ui::interaction::scroll::{LINE_PX, STEP_LINES};
use crate::state::{Boot, DeviceManager};
use iot_core::drivers::input::{GestureEvent, InputEvent, SwipeDirection, TouchStatus};
use iot_core::ui::font::Face;
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::typeset;
use iot_core::ui::{Layout, MAX_NODES, PX, Rect, ScrollInfo, TEXT_BYTES};

fn page_data(text: &str, page: u16, more: bool, limited: bool) -> TextPageData {
    let bytes = text.as_bytes();
    assert!(bytes.len() <= TEXT_WINDOW_BYTES);
    let mut data = TextPageData::cleared();
    data.file = true;
    data.page = page;
    data.more = more;
    data.limited = limited;
    data.len = bytes.len() as u16;
    data.window[..bytes.len()].copy_from_slice(bytes);
    data
}

fn relayout(page: &mut TextPage) {
    let layout = testkit::layout(page, PageId::Text);
    page.remeasure(&layout);
}

fn sample(points: &[(TouchStatus, u8, u16, u16)]) -> InputEvent {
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
fn drive(agg: &mut TouchGestures, page: &mut TextPage, event: InputEvent, now_ms: u64) {
    use iot_core::drivers::input::EventAggregator;
    let mut next = agg.feed(event, now_ms);
    while let Some(event) = next {
        send_input(page, event);
        next = agg.tick(now_ms);
    }
}

#[test]
fn two_fingers_land_and_scroll_both_regions_end_to_end() {
    use crate::shared::ui::interaction::recognize::TouchGestures;
    use iot_core::drivers::input::TouchStatus;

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

fn swipe(direction: SwipeDirection, x: u16, y: u16) -> GestureEvent {
    GestureEvent::Swipe {
        id: 0,
        direction,
        x,
        y,
        end_x: x,
        end_y: y,
        held_ms: 100,
        distance_px: 120,
        at_ms: 500,
    }
}

fn center(area: &ScrollInfo) -> (u16, u16) {
    (
        u16::try_from(area.rect.x + area.rect.w / 2).expect("a panel x"),
        u16::try_from(area.rect.y + area.rect.h / 2).expect("a panel y"),
    )
}

fn send(page: &mut TextPage, event: GestureEvent) {
    send_input(page, InputEvent::Gesture(event));
}

fn send_input(page: &mut TextPage, event: InputEvent) {
    page.on_input(
        &InputIntent { source: 0, event },
        &DeviceState::default(),
        &Layout::default(),
    );
}

fn send_in(page: &mut TextPage, event: GestureEvent, layout: &Layout) -> Option<BusinessIntent> {
    page.on_input(
        &InputIntent {
            source: 0,
            event: InputEvent::Gesture(event),
        },
        &DeviceState::default(),
        layout,
    )
}

#[test]
fn a_lone_feed_and_a_carriage_pair_both_break_at_the_same_width() {
    const RUN: &[u8] = b"one\r\ntwo\nthree";
    let page = TextPage::default();
    let width = usize::try_from(page.scroll.areas()[0].rect.w).expect("a panel width");
    let paragraph = typeset::wrap(
        RUN,
        width,
        typeset::MAX_LINES,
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
    let face = Face::new();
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
fn a_swipe_inside_a_region_steps_that_region() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    send(&mut page, swipe(SwipeDirection::Up, x, y));
    assert_eq!(
        page.scroll.areas()[1].offset,
        i16::from(STEP_LINES) * LINE_PX,
        "the swipe is the region's, not the other region's"
    );
    assert_eq!(page.scroll.areas()[0].offset, 0);
}

#[test]
fn a_horizontal_swipe_releases_without_stepping_and_an_outside_one_is_ignored() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[0]);
    send(&mut page, swipe(SwipeDirection::Left, x, y));
    assert_eq!(
        page.scroll.areas()[0].offset,
        0,
        "a sideways swipe is not the box's"
    );
    assert!(!page.scroll.moving());
    send(&mut page, swipe(SwipeDirection::Up, 0, 0));
    assert_eq!(page.scroll.areas()[0].offset, 0);
    assert_eq!(page.scroll.areas()[1].offset, 0);
}

#[test]
fn a_drag_moves_the_region_with_the_finger() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 24,
            at_ms: 100,
        },
    );
    assert_eq!(page.scroll.areas()[1].offset, 24, "the content follows up");
}

#[test]
fn a_release_after_a_drag_flings_without_stepping() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 20,
            at_ms: 100,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 40,
            at_ms: 120,
        },
    );
    let moved = page.scroll.areas()[1].offset;
    send(
        &mut page,
        GestureEvent::Swipe {
            id: 0,
            direction: SwipeDirection::Up,
            x,
            y,
            end_x: x,
            end_y: y - 40,
            held_ms: 120,
            distance_px: 40,
            at_ms: 130,
        },
    );
    assert!(page.scroll.areas()[1].offset >= moved, "no step was added");
    assert!(page.scroll.moving(), "the release flings");
}

#[test]
fn a_release_long_after_the_last_sample_does_not_fling() {
    let mut page = TextPage::default();
    send(&mut page, GestureEvent::Press { id: 0, x: 0, y: 40 });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x: 0,
            y: 20,
            at_ms: 100,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x: 0,
            y: 0,
            at_ms: 120,
        },
    );
    send(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x: 0,
            y: 0,
            held_ms: 900,
            at_ms: 900,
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
    send(&mut page, GestureEvent::Press { id: 0, x: 0, y: 40 });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x: 0,
            y: 20,
            at_ms: 100,
        },
    );
    send(
        &mut page,
        GestureEvent::LongPress {
            id: 0,
            x: 0,
            y: 20,
            held_ms: 400,
        },
    );
    assert!(!page.scroll.moving(), "a long press is not a flick");
}

#[test]
fn a_fast_swipe_without_a_drag_still_steps() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    send(&mut page, swipe(SwipeDirection::Up, x, y));
    assert_eq!(
        page.scroll.areas()[1].offset,
        i16::from(STEP_LINES) * LINE_PX
    );
}

#[test]
fn a_tap_after_a_drag_does_not_step() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 10,
            at_ms: 100,
        },
    );
    let moved = page.scroll.areas()[1].offset;
    send(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x,
            y: y - 10,
            held_ms: 110,
            at_ms: 110,
        },
    );
    assert_eq!(page.scroll.areas()[1].offset, moved);
}

#[test]
fn two_fingers_drag_two_regions_at_once() {
    let mut page = TextPage::default();
    let (x0, y0) = center(&page.scroll.areas()[0]);
    let (x1, y1) = center(&page.scroll.areas()[1]);
    send(
        &mut page,
        GestureEvent::Press {
            id: 1,
            x: x0,
            y: y0,
        },
    );
    send(
        &mut page,
        GestureEvent::Press {
            id: 2,
            x: x1,
            y: y1,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
            id: 1,
            x: x0,
            y: y0 - 20,
            at_ms: 100,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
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
    send(
        &mut page,
        GestureEvent::Press {
            id: 1,
            x: x0,
            y: y0,
        },
    );
    send(
        &mut page,
        GestureEvent::Press {
            id: 2,
            x: x1,
            y: y1,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
            id: 1,
            x: x0,
            y: y0 - 10,
            at_ms: 100,
        },
    );
    send(
        &mut page,
        GestureEvent::Tap {
            id: 1,
            x: x0,
            y: y0 - 10,
            held_ms: 110,
            at_ms: 110,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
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
    let (x0, y0) = center(&page.scroll.areas()[0]);
    let (x1, y1) = center(&page.scroll.areas()[1]);
    for (id, x, y) in [(1u8, x0, y0), (2, x1, y1)] {
        send(&mut page, GestureEvent::Press { id, x, y });
        send(
            &mut page,
            GestureEvent::Drag {
                id,
                x,
                y: y - 20,
                at_ms: 100,
            },
        );
        send(
            &mut page,
            GestureEvent::Drag {
                id,
                x,
                y: y - 40,
                at_ms: 120,
            },
        );
    }
    for (id, x, y) in [(1u8, x0, y0), (2, x1, y1)] {
        send(
            &mut page,
            GestureEvent::Swipe {
                id,
                direction: SwipeDirection::Up,
                x,
                y,
                end_x: x,
                end_y: y - 40,
                held_ms: 120,
                distance_px: 40,
                at_ms: 130,
            },
        );
    }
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
    send(
        &mut page,
        GestureEvent::Drag {
            id: 7,
            x,
            y,
            at_ms: 100,
        },
    );
    assert_eq!(
        page.scroll.areas()[1].offset,
        0,
        "claiming sets the baseline at the current point, not the lost press"
    );
    send(
        &mut page,
        GestureEvent::Drag {
            id: 7,
            x,
            y: y - 18,
            at_ms: 120,
        },
    );
    assert_eq!(
        page.scroll.areas()[1].offset,
        18,
        "the region follows the finger that never pressed"
    );
    assert_eq!(page.scroll.areas()[0].offset, 0);
}

#[test]
fn a_press_outside_a_box_that_drags_in_still_releases_it() {
    use crate::shared::ui::interaction::recognize::TouchGestures;
    use iot_core::drivers::input::TouchStatus;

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
        !page.scroll.owns(0),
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
    send(
        &mut page,
        GestureEvent::Drag {
            id: 9,
            x: 0,
            y: 0,
            at_ms: 100,
        },
    );
    assert!(!page.scroll.owns(9));
    assert_eq!(page.scroll.areas()[0].offset, 0);
    assert_eq!(page.scroll.areas()[1].offset, 0);
}

#[test]
fn a_third_finger_is_ignored() {
    let mut page = TextPage::default();
    let (x0, y0) = center(&page.scroll.areas()[0]);
    send(
        &mut page,
        GestureEvent::Press {
            id: 1,
            x: x0,
            y: y0,
        },
    );
    send(
        &mut page,
        GestureEvent::Press {
            id: 3,
            x: x0,
            y: y0,
        },
    );
    send(
        &mut page,
        GestureEvent::Drag {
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
    send(
        &mut page,
        GestureEvent::Drag {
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
    page.on_leave();
    assert_eq!(page.scroll.areas()[0].offset, 0);
    assert!(!page.scroll.moving());
}

#[test]
fn a_hold_selects_the_word_under_the_finger() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let (x, y) = (area.rect.x + 2, area.rect.y + 2);
    let at = page.offset_at(0, x, y);
    send(
        &mut page,
        GestureEvent::LongPress {
            id: 0,
            x: u16::try_from(x).expect("a panel x"),
            y: u16::try_from(y).expect("a panel y"),
            held_ms: 700,
        },
    );
    let (start, end) = word_at(WRAP_RUN, usize::from(at));
    assert_eq!(
        page.session.selection().map(Selection::range),
        Some((usize::from(start), usize::from(end))),
        "the paragraph selected the word, not the page"
    );
    assert!(!page.scroll.moving(), "a hold is not a flick");
}

#[test]
fn a_selection_reads_across_a_line_break_and_copies_the_same_bytes() {
    let mut page = TextPage::default();
    let lines = &page.text.lines[..usize::from(page.text.line_count)];
    let start = usize::from(lines[0].start) + 1;
    let end = usize::from(lines[1].start) + 1;
    assert!(start < end);
    page.session.press(start as u16, None);
    page.session.drag(end as u16);
    assert_eq!(page.session.selected(WRAP_RUN), Some(&WRAP_RUN[start..end]));
    let Some(BusinessIntent::Clipboard(ClipboardIntent::Copy { bytes, len })) = page.copy() else {
        panic!("a selection did not offer its bytes to the clipboard");
    };
    assert_eq!(usize::from(len), end - start);
    assert_eq!(&bytes[..usize::from(len)], &WRAP_RUN[start..end]);
}

#[test]
fn a_hold_in_the_glyph_region_selects_from_the_joined_rows() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[1];
    let (x, y) = (area.rect.x + 2, area.rect.y + 2);
    let at = page.offset_at(1, x, y);
    send(
        &mut page,
        GestureEvent::LongPress {
            id: 0,
            x: u16::try_from(x).expect("a panel x"),
            y: u16::try_from(y).expect("a panel y"),
            held_ms: 700,
        },
    );
    assert_eq!(page.active, 1, "the glyph rows own the selection");
    let (start, end) = word_at(&GLYPH_DOC, usize::from(at));
    assert_eq!(
        page.session.selection().map(Selection::range),
        Some((usize::from(start), usize::from(end))),
        "the row the finger landed on, read from the whole document"
    );
    assert_eq!(page.session.selected(&GLYPH_DOC), Some(&GLYPH_DOC[..26]));
}

#[test]
fn a_glyph_selection_crosses_rows_and_copies_the_break() {
    let mut page = TextPage::default();
    page.active = 1;
    page.session.press(25, None);
    page.session.drag(30);
    assert_eq!(page.session.selected(&GLYPH_DOC), Some(&b"Z\nabc"[..]));
    let Some(BusinessIntent::Clipboard(ClipboardIntent::Copy { bytes, len })) = page.copy() else {
        panic!("a glyph selection did not offer its bytes to the clipboard");
    };
    assert_eq!(&bytes[..usize::from(len)], b"Z\nabc");
    assert_eq!(page.session.selection(), None, "the copy closes the bar");
}

#[test]
fn a_press_in_the_other_region_clears_the_selection_and_moves_the_owner() {
    let mut page = TextPage::default();
    let wrap = page.scroll.areas()[0];
    let at = page.offset_at(0, wrap.rect.x + 2, wrap.rect.y + 2);
    page.session.select_word(WRAP_RUN, at);
    assert!(page.session.active());
    let area = page.scroll.areas()[1];
    let (x, y) = (area.rect.x + 2, area.rect.y + 2);
    send(
        &mut page,
        GestureEvent::Press {
            id: 0,
            x: u16::try_from(x).expect("a panel x"),
            y: u16::try_from(y).expect("a panel y"),
        },
    );
    assert_eq!(page.active, 1, "the other region takes over");
    assert_eq!(page.session.selection(), None, "the old selection is gone");
}

#[test]
fn holding_a_glyph_selection_at_the_edge_pulls_the_rows_along() {
    use crate::shared::ui::foundation::select::EDGE_MS;
    let mut page = TextPage::default();
    page.active = 1;
    page.session.press(0, None);
    let area = page.scroll.areas()[1];
    page.session.track(area.rect.x + 2, area.rect.bottom() - 1);
    page.session.drag(0);
    let start = page.scroll.areas()[1].offset;
    page.tick(EDGE_MS - 1);
    assert_eq!(page.scroll.areas()[1].offset, start, "not before the dwell");
    page.tick(1);
    assert_eq!(
        page.scroll.areas()[1].offset,
        start + i16::from(GLYPH_PX),
        "one line per dwell"
    );
    for _ in 0..200 {
        page.tick(EDGE_MS);
    }
    let area = page.scroll.areas()[1];
    assert_eq!(area.offset, area.max(), "the end parks instead of bouncing");
    assert!(
        page.session.selection().is_some_and(|sel| sel.end() > 0),
        "the focus followed the rows in"
    );
}

#[test]
fn the_handles_grab_their_own_end_and_drag_it() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let lines = &page.text.lines[..usize::from(page.text.line_count)];
    let line_h = i32::from(wrap_line_px()).max(1);
    let len = u16::try_from(WRAP_RUN.len()).expect("the paragraph fits");
    page.session.select_all(WRAP_RUN.len());
    let (sx, sy) = wrap_point_of(lines, line_h, 0);
    let (ex, ey) = wrap_point_of(lines, line_h, len);
    assert_eq!(
        page.handle_at(area.rect.x + sx, area.rect.y + sy + 1),
        Some(Side::Left)
    );
    assert_eq!(
        page.handle_at(area.rect.x + ex, area.rect.y + ey + 1),
        Some(Side::Right)
    );
    page.session.press(0, Some(Side::Right));
    assert_eq!(page.session.grab(), Some(Side::Right));
    page.session.drag(lines[1].start);
    assert_eq!(
        page.session.selection().map(Selection::range),
        Some((0, usize::from(lines[1].start))),
        "the right end moved and the left stayed"
    );
}

#[test]
fn a_short_selection_picks_the_nearer_handle() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[1];
    page.active = 1;
    // A run narrow enough that a press between the bars is within reach of both.
    let mut end = 1u16;
    while page.point_of(1, end).0 - page.point_of(1, 0).0 <= 4 {
        end += 1;
    }
    let (sx, sy) = page.point_of(1, 0);
    let (ex, _) = page.point_of(1, end);
    let width = ex - sx;
    assert!(width <= GRAB + 2, "a short run: {width}");
    page.session.press(0, None);
    page.session.drag(end);
    let top = area.rect.y + sy;
    assert_eq!(
        page.handle_at(area.rect.x + ex - 2, top + 1),
        Some(Side::Right),
        "the press sits nearer the end"
    );
    assert_eq!(
        page.handle_at(area.rect.x + sx + 2, top + 1),
        Some(Side::Left),
        "the press sits nearer the start"
    );
}

#[test]
fn a_handle_answers_just_above_and_below_its_bar() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let lines = &page.text.lines[..usize::from(page.text.line_count)];
    let line_h = i32::from(wrap_line_px()).max(1);
    let len = u16::try_from(WRAP_RUN.len()).expect("the paragraph fits");
    page.session.select_all(WRAP_RUN.len());
    let (ex, ey) = wrap_point_of(lines, line_h, len);
    let top = area.rect.y + ey;
    let x = area.rect.x + ex;
    assert_eq!(page.handle_at(x, top - GRAB_Y), Some(Side::Right));
    assert_eq!(
        page.handle_at(x, top + line_h + GRAB_Y),
        Some(Side::Right),
        "the slop is symmetric"
    );
    assert_eq!(page.handle_at(x, top - GRAB_Y - 1), None);
}

#[test]
fn a_resting_press_selects_the_word_when_the_hold_ripens() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[1];
    let (x, y) = (
        u16::try_from(area.rect.x + 2).expect("a panel x"),
        u16::try_from(area.rect.y + 2).expect("a panel y"),
    );
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    page.tick(HOLD_MS - 1);
    assert_eq!(page.session.selection(), None, "not before the hold");
    page.tick(1);
    assert!(
        page.session
            .selection()
            .is_some_and(|sel| sel.end() > sel.start()),
        "the word under the finger is open"
    );
    assert!(!page.scroll.owns(0), "the box let the finger go");
}

#[test]
fn a_hold_then_drag_grows_the_selection_without_scrolling() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let (x, y) = (
        u16::try_from(area.rect.x + 1).expect("a panel x"),
        u16::try_from(area.rect.y + 1).expect("a panel y"),
    );
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    page.tick(HOLD_MS);
    let before = page
        .session
        .selection()
        .map(Selection::range)
        .expect("open");
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x: x + 80,
            y,
            at_ms: 700,
        },
    );
    let after = page
        .session
        .selection()
        .map(Selection::range)
        .expect("still open");
    assert_eq!(after.0, before.0, "the near end stayed");
    assert!(after.1 > before.1, "the far end followed the finger");
    assert_eq!(page.scroll.areas()[0].offset, 0, "the lines stayed still");
}

#[test]
fn a_live_hold_swallows_its_own_release() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let (x, y) = (
        u16::try_from(area.rect.x + 1).expect("a panel x"),
        u16::try_from(area.rect.y + 1).expect("a panel y"),
    );
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    page.tick(HOLD_MS);
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x: x + 80,
            y,
            at_ms: 700,
        },
    );
    let grown = page
        .session
        .selection()
        .map(Selection::range)
        .expect("open");
    send(
        &mut page,
        GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 620,
        },
    );
    assert_eq!(
        page.session.selection().map(Selection::range),
        Some(grown),
        "the lift kept the dragged range instead of reselecting the word"
    );
    assert_eq!(page.scroll.areas()[0].offset, 0);
    assert!(!page.scroll.moving(), "an absorbed lift never flings");
}

#[test]
fn a_press_that_travels_never_ripens_into_a_selection() {
    let mut page = TextPage::default();
    let (x, y) = center(&page.scroll.areas()[1]);
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 24,
            at_ms: 100,
        },
    );
    page.tick(HOLD_MS);
    assert_eq!(page.session.selection(), None, "it was a scroll");
    assert_eq!(page.scroll.areas()[1].offset, 24);
}

#[test]
fn a_body_drag_scrolls_even_with_a_run_up() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let (x, y) = center(&area);
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 20,
            at_ms: 100,
        },
    );
    send(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x,
            y: y - 20,
            held_ms: 120,
            at_ms: 120,
        },
    );
    assert_eq!(
        page.scroll.areas()[0].offset,
        20,
        "no selection, it scrolls"
    );
    let at = page.offset_at(0, area.rect.x + 2, area.rect.y + 2);
    page.session.select_word(WRAP_RUN, at);
    let area = page.scroll.areas()[0];
    let (x, y) = center(&area);
    let before = area.offset;
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x,
            y: y - 20,
            at_ms: 200,
        },
    );
    assert_eq!(
        page.scroll.areas()[0].offset,
        before + 20,
        "a drag on the body scrolls, run or no run"
    );
    assert!(page.session.selection().is_some(), "and the run stays up");
}

/// Presses the right handle of the fully selected paragraph and lets it go to `(x, y)`.
fn drag_right_handle(
    page: &mut TextPage,
    release: impl FnOnce(u16, u16) -> GestureEvent,
) -> Option<(usize, usize)> {
    let area = page.scroll.areas()[0];
    let lines = &page.text.lines[..usize::from(page.text.line_count)];
    let line_h = i32::from(wrap_line_px()).max(1);
    let len = u16::try_from(WRAP_RUN.len()).expect("the paragraph fits");
    page.session.select_all(WRAP_RUN.len());
    let (ex, ey) = wrap_point_of(lines, line_h, len);
    let x = u16::try_from(area.rect.x + ex).expect("a panel x");
    let y = u16::try_from(area.rect.y + ey + 1).expect("a panel y");
    assert_eq!(
        page.handle_at(i32::from(x), i32::from(y)),
        Some(Side::Right)
    );
    send(page, GestureEvent::Press { id: 0, x, y });
    assert_eq!(page.session.grab(), Some(Side::Right));
    let (nx, ny) = (x.saturating_sub(40), y);
    send(
        page,
        GestureEvent::Drag {
            id: 0,
            x: nx,
            y: ny,
            at_ms: 700,
        },
    );
    let dragged = page.session.selection().map(Selection::range);
    send(page, release(nx, ny));
    dragged
}

#[test]
fn a_handle_let_go_slowly_keeps_the_run_it_dragged() {
    let mut page = TextPage::default();
    let dragged = drag_right_handle(&mut page, |x, y| GestureEvent::LongPress {
        id: 0,
        x,
        y,
        held_ms: 700,
    });
    assert_eq!(
        page.session.selection().map(Selection::range),
        dragged,
        "a slow lift only lets the handle go"
    );
    assert_eq!(page.scroll.areas()[0].offset, 0, "it never scrolled");
}

#[test]
fn a_handle_flick_neither_flings_the_rows_nor_steps_them() {
    let mut page = TextPage::default();
    let dragged = drag_right_handle(&mut page, |x, y| GestureEvent::Swipe {
        id: 0,
        direction: SwipeDirection::Left,
        x,
        y,
        end_x: x.saturating_sub(80),
        end_y: y,
        held_ms: 100,
        distance_px: 120,
        at_ms: 500,
    });
    assert_eq!(
        page.session.selection().map(Selection::range),
        dragged,
        "a quick lift only lets the handle go"
    );
    assert_eq!(page.scroll.areas()[0].offset, 0, "it never stepped a line");
    assert!(!page.scroll.moving(), "and never flung");
}

#[test]
fn a_tap_on_the_body_drops_the_run() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let at = page.offset_at(0, area.rect.x + 2, area.rect.y + 2);
    page.session.select_word(WRAP_RUN, at);
    let (x, y) = center(&area);
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    send(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 80,
            at_ms: 80,
        },
    );
    assert_eq!(
        page.session.selection(),
        None,
        "a press that never moved clears"
    );
}

#[test]
fn a_resting_press_on_the_body_opens_the_word_under_it() {
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let at = page.offset_at(0, area.rect.x + 2, area.rect.y + 2);
    page.session.select_word(WRAP_RUN, at);
    let (x, y) = (
        u16::try_from(area.rect.x + 80).expect("a panel x"),
        u16::try_from(area.rect.y + 2).expect("a panel y"),
    );
    send(&mut page, GestureEvent::Press { id: 0, x, y });
    page.tick(HOLD_MS);
    let at = page.offset_at(0, i32::from(x), i32::from(y));
    let (start, end) = word_at(WRAP_RUN, usize::from(at));
    assert_eq!(
        page.session.selection().map(Selection::range),
        Some((usize::from(start), usize::from(end))),
        "the resting finger re-selected the word it holds"
    );
}

#[test]
fn the_copy_bar_acts_on_a_real_press_and_tap() {
    use crate::shared::ui::widgets::SelectionAction;
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let at = page.offset_at(0, area.rect.x + 2, area.rect.y + 2);
    page.session.select_word(WRAP_RUN, at);
    let layout = testkit::layout(&page, PageId::Text);
    let point = |action: SelectionAction| {
        let rect = layout.rect(action.tag()).expect("the bar is up");
        (
            u16::try_from(rect.x + rect.w / 2).expect("a panel x"),
            u16::try_from(rect.y + rect.h / 2).expect("a panel y"),
        )
    };
    let press_tap = |page: &mut TextPage, action: SelectionAction| {
        let (x, y) = point(action);
        send_in(page, GestureEvent::Press { id: 0, x, y }, &layout);
        send_in(
            page,
            GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 80,
                at_ms: 80,
            },
            &layout,
        )
    };
    assert!(press_tap(&mut page, SelectionAction::SelectAll).is_none());
    assert_eq!(
        page.session.selection().map(Selection::range),
        Some((0, WRAP_RUN.len()))
    );
    assert!(press_tap(&mut page, SelectionAction::Cancel).is_none());
    assert_eq!(page.session.selection(), None);

    let at = page.offset_at(0, area.rect.x + 2, area.rect.y + 2);
    page.session.select_word(WRAP_RUN, at);
    let selected = page.session.selected(WRAP_RUN).map(<[u8]>::len).unwrap();
    let intent = press_tap(&mut page, SelectionAction::Copy);
    assert!(matches!(
        intent,
        Some(BusinessIntent::Clipboard(ClipboardIntent::Copy { len, .. }))
            if usize::from(len) == selected
    ));
    assert_eq!(
        page.session.selection(),
        None,
        "a read-only copy closes the bar"
    );
    let layout = testkit::layout(&page, PageId::Text);
    assert!(layout.rect(SelectionAction::Copy.tag()).is_none());
}

#[test]
fn a_press_between_the_bar_buttons_keeps_the_selection() {
    use crate::shared::ui::widgets::SelectionAction;
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let at = page.offset_at(0, area.rect.x + 2, area.rect.y + 2);
    assert!(page.session.select_word(WRAP_RUN, at));
    let layout = testkit::layout(&page, PageId::Text);
    let copy = layout
        .rect(SelectionAction::Copy.tag())
        .expect("the bar is up");
    let all = layout
        .rect(SelectionAction::SelectAll.tag())
        .expect("the bar is up");
    assert!(copy.right() < all.x, "the buttons are apart");
    let x = u16::try_from(copy.right() + 1).expect("a panel x");
    let y = u16::try_from(copy.y + copy.h / 2).expect("a panel y");
    let before = page.session.selection();
    send_in(&mut page, GestureEvent::Press { id: 0, x, y }, &layout);
    assert_eq!(page.session.selection(), before, "the press is the bar's");
    send_in(
        &mut page,
        GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 80,
            at_ms: 80,
        },
        &layout,
    );
    assert_eq!(page.session.selection(), before, "the gap keeps the bar");

    let (x, y) = (
        u16::try_from(copy.x + copy.w / 2).expect("a panel x"),
        u16::try_from(copy.y + copy.h / 2).expect("a panel y"),
    );
    send_in(&mut page, GestureEvent::Press { id: 0, x, y }, &layout);
    send_in(
        &mut page,
        GestureEvent::Drag {
            id: 0,
            x: 4,
            y,
            at_ms: 80,
        },
        &layout,
    );
    assert_eq!(
        page.session.selection(),
        before,
        "a drag from the bar never moves the text ends"
    );
    send_in(
        &mut page,
        GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 600,
        },
        &layout,
    );
    assert_eq!(
        page.session.selection(),
        before,
        "a hold on the bar does not reselect the text under it"
    );
}

#[test]
fn the_copy_bar_paints_its_own_paper_behind_the_buttons() {
    use crate::shared::ui::foundation::theme::Theme;
    use crate::shared::ui::widgets::SelectionAction;
    use iot_core::light::rgb565;
    use iot_core::ui::panel::{PANEL_COLUMNS, PANEL_ROWS};
    let mut page = TextPage::default();
    let area = page.scroll.areas()[0];
    let at = page.offset_at(0, area.rect.x + 2, area.rect.y + 2);
    assert!(page.session.select_word(WRAP_RUN, at));
    let layout = testkit::layout(&page, PageId::Text);
    let copy = layout
        .rect(SelectionAction::Copy.tag())
        .expect("the bar is up");
    let all = layout
        .rect(SelectionAction::SelectAll.tag())
        .expect("the bar is up");
    let x = copy.right() + 1;
    let y = copy.y + copy.h / 2;
    assert!(x < all.x && y < PANEL_ROWS as i32);

    let mut snapshot = FrameSnapshot::default();
    snapshot.page = PageId::Text;
    page.publish(&mut snapshot.pages);
    snapshot.pages.scroll = page.frame();
    let frame = render_snapshot(&snapshot, false);
    let at = (y as usize * PANEL_COLUMNS + x as usize) * 2;
    assert_eq!(
        u16::from_be_bytes([frame[at], frame[at + 1]]),
        rgb565(Theme::PANEL.surface.rgb888()),
        "the gap between the buttons is the bar's own paper"
    );
}

#[test]
fn a_file_window_wraps_selects_and_copies_only_its_own_bytes() {
    let mut page = TextPage::default();
    let data = page_data("alpha beta\ngamma delta", 1, true, false);
    page.load_document(&data);
    assert_eq!(page.doc(0), b"alpha beta\ngamma delta");
    assert!(page.text.file);
    assert_eq!(page.text.page, 1);
    assert!(page.text.more);
    assert!(!page.text.limited);
    assert_eq!(page.text.line_count, 2, "only the window's lines wrap");
    let area = page.scroll.areas()[0];
    let at = page.offset_at(0, area.rect.x + 1, area.rect.y + 1);
    assert!(
        at < 5,
        "a point on the first line lands inside the first word"
    );
    page.session.press(0, None);
    page.session.drag(5);
    assert_eq!(page.session.selected(page.doc(0)), Some(&b"alpha"[..]));
    let Some(BusinessIntent::Clipboard(ClipboardIntent::Copy { bytes, len })) = page.copy() else {
        panic!("a file-window selection did not offer its bytes");
    };
    assert_eq!(usize::from(len), 5);
    assert_eq!(&bytes[..5], b"alpha");
    assert_eq!(page.session.selection(), None, "copy closes the selection");
}

#[test]
fn a_file_window_counts_its_missing_glyphs_for_the_reading_cue() {
    assert!(!Face::new().has('\u{1F600}'));
    let mut page = TextPage::default();
    let data = page_data("ok \u{1F600} 中", 2, false, true);
    page.load_document(&data);
    assert_eq!(page.text.missing, 1);
    assert_eq!(missing_of(&Face::new(), page.doc(0)), 1);
    let mut snapshot = FrameSnapshot::default();
    snapshot.page = PageId::Text;
    page.publish(&mut snapshot.pages);
    assert!(snapshot.pages.text.file);
    assert_eq!(snapshot.pages.text.page, 2);
    assert!(!snapshot.pages.text.more);
    assert!(snapshot.pages.text.limited);
    assert_eq!(snapshot.pages.text.window_len as usize, data.len as usize);
}

#[test]
fn a_page_with_more_requests_the_next_window_only_at_bottom() {
    let mut page = TextPage::default();
    let mut text = alloc::string::String::new();
    for index in 0..12 {
        text.push_str(&alloc::format!("line {index:02} text\n"));
    }
    page.load_document(&page_data(&text, 1, true, false));
    relayout(&mut page);
    assert!(
        page.scroll.areas()[0].max() > 0,
        "the fixture must overflow the viewport"
    );
    page.tick(0);
    assert!(
        !page.take_next_request(),
        "the top of the page asks for nothing"
    );

    for _ in 0..64 {
        page.scroll.scroll(0, 10, 0);
    }
    page.tick(0);
    assert!(page.take_next_request(), "the bottom earns one request");
    assert!(!page.take_next_request(), "the request is taken once");
    page.tick(0);
    assert!(
        !page.take_next_request(),
        "a waiting page does not ask the worker again"
    );

    page.load_document(&page_data("second", 2, false, false));
    relayout(&mut page);
    assert_eq!(page.doc(0), b"second");
    assert_eq!(page.scroll.areas()[0].offset, 0);
    assert_eq!(page.session.selection(), None);
    assert!(!page.take_next_request());
    for _ in 0..64 {
        page.scroll.scroll(0, 10, 0);
    }
    page.tick(0);
    assert!(
        !page.take_next_request(),
        "a last page asks for no successor"
    );
}

#[test]
fn a_reading_window_declares_a_back_control_that_the_specimen_lacks() {
    let mut page = TextPage::default();
    assert!(
        testkit::layout(&page, PageId::Text)
            .rect(TAG_FILES)
            .is_none(),
        "the specimen keeps its original menu layout"
    );
    page.load_document(&page_data("read me", 1, false, false));
    let layout = testkit::layout(&page, PageId::Text);
    let rect = layout
        .rect(TAG_FILES)
        .expect("the back control is declared");
    let x = u16::try_from(rect.x + rect.w / 2).expect("a panel x");
    let y = u16::try_from(rect.y + rect.h / 2).expect("a panel y");
    assert_eq!(
        send_in(
            &mut page,
            GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 0,
                at_ms: 0,
            },
            &layout,
        ),
        Some(BusinessIntent::Navigation(NavigationIntent::Go(
            PageId::Files.code()
        )))
    );
}

#[test]
fn a_reading_declaration_fits_its_arena_in_every_language() {
    let mut page = TextPage::default();
    let mut text = alloc::string::String::new();
    for index in 0..12 {
        text.push_str(&alloc::format!("line {index:02} 中文内容 12px 文本阅读\n"));
    }
    page.load_document(&page_data(&text, 1, true, false));
    for lang in Lang::ALL {
        let mut snapshot = FrameSnapshot::default();
        snapshot.page = PageId::Text;
        snapshot.lang = *lang;
        page.publish(&mut snapshot.pages);
        snapshot.pages.scroll = page.frame();
        let mut ui = headless();
        declare(&PageContext::new(&snapshot, PaintScreen::default())).build(&mut ui);
        assert!(
            ui.node_count() <= MAX_NODES,
            "{lang:?}: declared {} nodes",
            ui.node_count()
        );
        assert!(
            ui.text_bytes() <= TEXT_BYTES,
            "{lang:?}: copied {} B of run",
            ui.text_bytes()
        );
        finish(&mut ui);
        for rect in ui.rects() {
            assert!(
                rect.x >= 0
                    && rect.y >= 0
                    && rect.x + rect.w <= PANEL_COLUMNS as i32 * PX
                    && rect.y + rect.h <= CONTENT_BOTTOM as i32 * PX,
                "{lang:?}: {rect:?} leaves the panel"
            );
        }
    }
}

#[test]
fn a_text_page_lands_in_the_snapshot_and_leaving_the_mode_stops_it() {
    let mut manager = DeviceManager::boot(Boot {
        backed: Backed {
            files: true,
            recording: true,
            ..Backed::NONE
        },
        ..Boot::default()
    });
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
        PageId::Files.code(),
    )));
    let mut listing = FilesPageListing {
        path: FilePath::parse("notes").unwrap(),
        row_count: 1,
        total: 1,
        has_space: true,
        space_total: 1024,
        space_free: 512,
        ..FilesPageListing::default()
    };
    let mut row = FilesRow::default();
    row.set_name("readme.txt");
    row.size = 12;
    row.playable = true;
    listing.rows[0] = row;
    manager.apply_files_listing(listing);
    assert!(!manager.services().snapshot(PageId::Files).files.rows[0].playing);

    let path = FilePath::parse("notes/readme.txt").unwrap();
    let opened = manager.apply_business(BusinessIntent::Media(MediaIntent::OpenText(path)));
    assert_eq!(
        opened,
        Some(Command::Media(MediaCommand::Open {
            kind: LocalMediaKind::Text,
            path,
            generation: 1,
        }))
    );
    assert_eq!(manager.state_ref().page(), PageId::Text);
    assert_eq!(manager.state_ref().local_media.kind, LocalMediaKind::Text);
    assert!(manager.state_ref().local_media.is_busy());
    assert!(
        manager.services().snapshot(PageId::Files).files.rows[0].playing,
        "the open text stays marked in the file listing"
    );

    let data = page_data("hello window", 1, true, false);
    manager.apply_text_page(&data);
    let text = manager.services().snapshot(PageId::Text).text;
    assert!(text.file);
    assert_eq!(text.page, 1);
    assert!(text.more);
    assert!(!text.limited);
    assert_eq!(text.window_len, data.len);
    assert_eq!(&text.window[..usize::from(data.len)], b"hello window");

    let leave = manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
        PageId::Files.code(),
    )));
    assert_eq!(leave, Some(Command::Media(MediaCommand::Stop)));
    assert_eq!(manager.state_ref().page(), PageId::Files);
    assert!(manager.state_ref().local_media.is_idle());
    assert!(
        !manager.services().snapshot(PageId::Files).files.rows[0].playing,
        "leaving the text page clears the file highlight"
    );
    let text = manager.services().snapshot(PageId::Text).text;
    assert!(!text.file, "leaving restores the default specimen");
    assert_eq!(text.page, 0);
    assert_eq!(
        text.window_len as usize,
        WRAP_RUN.len().min(TEXT_WINDOW_BYTES)
    );
}

#[test]
fn local_music_keeps_playing_after_leaving_files_until_stopped() {
    let mut manager = DeviceManager::boot(Boot {
        backed: Backed {
            files: true,
            ..Backed::NONE
        },
        ..Boot::default()
    });
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
        PageId::Files.code(),
    )));
    let mut listing = FilesPageListing {
        path: FilePath::parse("music").unwrap(),
        row_count: 1,
        total: 1,
        has_space: true,
        space_total: 1024,
        space_free: 512,
        ..FilesPageListing::default()
    };
    let mut row = FilesRow::default();
    row.set_name("loop.flac");
    row.size = 100;
    row.playable = true;
    listing.rows[0] = row;
    manager.apply_files_listing(listing);

    let track = FilePath::parse("music/loop.flac").unwrap();
    assert_eq!(
        manager.apply_business(BusinessIntent::Media(MediaIntent::PlayMusic(track))),
        Some(Command::Media(MediaCommand::Open {
            kind: LocalMediaKind::Music,
            path: track,
            generation: 1,
        }))
    );
    assert_eq!(manager.state_ref().page(), PageId::Files);
    assert!(
        manager.services().snapshot(PageId::Files).files.rows[0].playing,
        "the playing row stays highlighted"
    );

    let leave = manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
        PageId::Text.code(),
    )));
    assert_eq!(leave, None, "leaving Files does not stop local music");
    assert_eq!(manager.state_ref().page(), PageId::Text);
    assert!(
        manager
            .state_ref()
            .local_media
            .is_active(LocalMediaKind::Music, &track)
    );

    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::Go(
        PageId::Files.code(),
    )));
    let mut listing = FilesPageListing {
        path: FilePath::parse("music").unwrap(),
        row_count: 1,
        total: 1,
        has_space: true,
        space_total: 1024,
        space_free: 512,
        ..FilesPageListing::default()
    };
    let mut row = FilesRow::default();
    row.set_name("loop.flac");
    row.size = 100;
    row.playable = true;
    listing.rows[0] = row;
    manager.apply_files_listing(listing);
    assert!(manager.services().snapshot(PageId::Files).files.rows[0].playing);

    assert_eq!(
        manager.apply_business(BusinessIntent::Media(MediaIntent::Stop)),
        Some(Command::Media(MediaCommand::Stop))
    );
    assert!(manager.state_ref().local_media.is_idle());
    assert!(!manager.services().snapshot(PageId::Files).files.rows[0].playing);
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
    snapshot.pages.text = page.text.published();
    let mut ui = headless();
    declare(&PageContext::new(&snapshot, PaintScreen::default())).build(&mut ui);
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
    let shift = shift(&scroll_frame(10), &scroll_frame(16)).expect("a scroll");
    assert_eq!(shift.shifts(), [6, 6]);
}

#[test]
fn a_change_beyond_the_offset_is_not_a_scroll() {
    let before = scroll_frame(10);
    let mut after = scroll_frame(16);
    after.pages.text.line_count = 3;
    assert_eq!(shift(&before, &after), None);
    let mut after = scroll_frame(16);
    after.page = PageId::Network;
    assert_eq!(shift(&before, &after), None);
}

#[test]
fn the_frame_that_ends_a_fling_moves_nothing() {
    let before = scroll_frame(10);
    let mut after = scroll_frame(10);
    after.pages.scroll.moving = false;
    let shift = shift(&before, &after).expect("the frame that ends a fling");
    assert_eq!(shift.shifts(), [0, 0]);
}

fn scroll_frame(offset: i16) -> FrameSnapshot {
    let area = |x| ScrollAreaViewData {
        rect: Rect::new(x, 40, 100, 30),
        header: Rect::new(x, 27, 104, 13),
        gutter: Rect::new(x + 102, 40, 2, 30),
        offset,
        max: 100,
        bar_alpha: 0xFF,
    };
    FrameSnapshot {
        page: PageId::Text,
        pages: PageSnapshot {
            scroll: ScrollFrame::new(&[area(10), area(170)], true),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    }
}
