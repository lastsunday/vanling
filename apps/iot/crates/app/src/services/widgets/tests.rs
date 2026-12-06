use super::*;
use crate::services::LocalPage;
use crate::services::Services;
use crate::shared::intent::{InputIntent, Key};
use crate::shared::route::PageId;
use crate::shared::surface::{finish, headless};
use crate::shared::ui::interaction::recognize::TouchGestures;
use alloc::vec::Vec;
use iot_core::drivers::input::{
    GestureEvent, InputEvent, RawPoint, SwipeDirection, TouchContinuity,
};
use iot_core::ui::Layout;
use iot_core::ui::panel::CONTENT_BOTTOM;

fn op(event: GestureEvent) -> InputIntent {
    InputIntent {
        source: 0,
        event: InputEvent::Gesture(event),
    }
}

fn tap(x: u16, y: u16) -> InputIntent {
    op(GestureEvent::Tap {
        id: 0,
        x,
        y,
        held_ms: 0,
        at_ms: 0,
    })
}

fn layout(page: &WidgetsPage) -> Layout {
    crate::services::testkit::layout(page, PageId::Widgets)
}

fn send(page: &mut WidgetsPage, intent: InputIntent) -> Option<BusinessIntent> {
    let layout = layout(page);
    page.remeasure(&layout);
    page.on_input(&intent, &DeviceState::default(), &layout)
}

fn tap_key(page: &mut WidgetsPage, cell: usize) {
    let keys = layout(page).rect(keyboard::TAG).expect("a keyboard");
    let (x, y) = keyboard::key_centre(keys, cell);
    send(page, tap(x, y));
}

/// Scrolls until `tag` sits in the middle of the viewport.
fn center_on(page: &mut WidgetsPage, tag: u16) {
    let area = page.scroll.areas()[0];
    let rect = layout(page).rect(tag).expect("the control was laid out");
    let middle = rect.y + rect.h / 2 + i32::from(area.offset);
    let target = middle - (area.rect.y + area.rect.bottom()) / 2;
    let delta = target - i32::from(area.offset);
    if delta != 0 {
        page.scroll.scroll(0, (delta / 12) as i8, 0);
    }
}

/// Brings a control into the viewport, then taps it where the gallery now draws it.
fn tap_tag(page: &mut WidgetsPage, tag: u16) {
    center_on(page, tag);
    let rect = layout(page).rect(tag).expect("the control was laid out");
    let x = (rect.x + rect.w / 2) as u16;
    let y = (rect.y + rect.h / 2) as u16;
    send(page, tap(x, y));
}

/// One raw panel sample through the driver's continuity tracker and the gesture
/// classifier, into the page: the chain a finger actually runs.
fn drive_raw(
    continuity: &mut TouchContinuity,
    gestures: &mut TouchGestures,
    page: &mut WidgetsPage,
    raw: &[RawPoint],
    now_ms: u64,
) {
    use iot_core::drivers::input::EventAggregator;
    let Some(sample) = continuity.update(raw) else {
        return;
    };
    let mut next = gestures.feed(InputEvent::Touch(sample), now_ms);
    while let Some(event) = next {
        send(page, InputIntent { source: 0, event });
        next = gestures.tick(now_ms);
    }
}

/// A finger that lands again right after a slide must be a new contact. Merged into the
/// slide's tracker it arrives as a contact, no press is reported for it, and the tap it
/// becomes carries the slider's own coordinates — the control the finger chose never hears.
#[test]
fn a_tap_right_after_a_slide_reaches_the_control_it_lands_on() {
    let mut page = WidgetsPage::default();
    let mut continuity = TouchContinuity::new();
    let mut gestures = TouchGestures::new();
    let slider = layout(&page).rect(WidgetsAction::Slider.tag()).unwrap();
    let chip = layout(&page).rect(WidgetsAction::ChipB.tag()).unwrap();
    let point = |x: u16, y: u16| RawPoint::new(x, y, RawPoint::NO_ID);
    let y = (slider.y + slider.h / 2) as u16;
    let start = (slider.x + 20) as u16;

    drive_raw(
        &mut continuity,
        &mut gestures,
        &mut page,
        &[point(start, y)],
        0,
    );
    for step in 1..=5u16 {
        let x = start + step * 20;
        drive_raw(
            &mut continuity,
            &mut gestures,
            &mut page,
            &[point(x, y)],
            u64::from(step) * 10,
        );
    }
    assert!(page.slider.value() > 0, "the finger slid the slider");

    // Lift, then land on the chip inside the window a release is still confirmed in.
    drive_raw(&mut continuity, &mut gestures, &mut page, &[], 60);
    let (x, y) = ((chip.x + chip.w / 2) as u16, (chip.y + chip.h / 2) as u16);
    drive_raw(
        &mut continuity,
        &mut gestures,
        &mut page,
        &[point(x, y)],
        70,
    );
    for step in 1..=3u64 {
        drive_raw(
            &mut continuity,
            &mut gestures,
            &mut page,
            &[],
            70 + step * 10,
        );
    }
    assert!(
        page.view.selected & SEL_CHIP_B != 0,
        "the tap after a slide reached the chip"
    );
    assert!(!page.scroll.owns(0), "and the slide let go");
}

#[test]
fn the_whole_page_fits_one_declaration() {
    crate::services::testkit::assert_single_declaration::<WidgetsPage>(PageId::Widgets);
}

#[test]
fn every_action_is_drawn_once() {
    let page = WidgetsPage::default();
    let drawn: Vec<u16> = layout(&page).tags().map(|(tag, _)| tag).collect();
    let expected: Vec<u16> = WidgetsAction::ALL
        .iter()
        .map(|action| action.tag())
        .collect();
    assert_eq!(drawn, expected);
}

#[test]
fn a_focused_field_takes_keys_and_ok_leaves() {
    let mut page = WidgetsPage::default();
    tap_tag(&mut page, WidgetsAction::Field.tag());
    assert!(page.field.focused());
    tap_key(&mut page, 1);
    assert_eq!(page.field.text().as_bytes(), b"a");
    tap_key(&mut page, 14);
    assert!(!page.field.focused(), "OK puts the gallery back");
}

#[test]
fn the_gallery_field_prints_what_was_typed() {
    let mut page = WidgetsPage::default();
    assert_eq!(field_text(&page.field.text(), Lang::En), b"VALUE");
    page.field
        .key(Key::Char(crate::shared::intent::Layer::Abc.face(1)), 0);
    assert_eq!(field_text(&page.field.text(), Lang::En), b"a");
}

#[test]
fn the_keyboard_is_drawn_only_while_the_field_is_focused() {
    let mut ui = headless();
    WidgetsPage::view(&FrameSnapshot::default(), &mut ui);
    assert!(ui.tags().next().is_some(), "the gallery is up");
    let mut focused = FrameSnapshot::default();
    focused.pages.widgets.focus = true;
    let mut ui = headless();
    WidgetsPage::view(&focused, &mut ui);
    finish(&mut ui);
    let keyboard_rect = ui
        .tags()
        .find_map(|(tag, rect)| (tag == keyboard::TAG).then_some(rect))
        .expect("a focused field raises the keyboard");
    assert_eq!(keyboard_rect.h, i32::from(keyboard::H));
    let field_rect = ui
        .tags()
        .find_map(|(tag, rect)| (tag == WidgetsAction::Field.tag()).then_some(rect))
        .expect("a focused field");
    assert_eq!(
        field_rect.bottom(),
        keyboard_rect.y,
        "the field sits on the keyboard"
    );
    assert_eq!(keyboard_rect.bottom(), CONTENT_BOTTOM as i32);
    let tags: Vec<u16> = ui.tags().map(|(tag, _)| tag).collect();
    assert_eq!(
        tags,
        [WidgetsAction::Field.tag(), keyboard::TAG],
        "typing shows the field and the keyboard, not the gallery"
    );
}

#[test]
fn focusing_drops_the_scroll_box_and_the_keyboard_drag_does_not_scroll() {
    let mut page = WidgetsPage::default();
    tap_tag(&mut page, WidgetsAction::Field.tag());
    assert!(page.field.focused());
    let layout = layout(&page);
    page.remeasure(&layout);
    assert!(page.scroll.area().id.is_none(), "the gallery is gone");
    let before = page.scroll.area().offset;
    let keys = layout.rect(keyboard::TAG).expect("a keyboard");
    let (x, y) = keyboard::key_centre(keys, 5);
    send(&mut page, op(GestureEvent::Press { id: 0, x, y }));
    send(
        &mut page,
        op(GestureEvent::Drag {
            id: 0,
            x,
            y: y.saturating_sub(30),
            at_ms: 20,
        }),
    );
    assert_eq!(page.scroll.area().offset, before, "no stale box to scroll");
}

#[test]
fn the_tags_stay_put_across_languages_and_values() {
    let page = WidgetsPage::default();
    let expected: Vec<_> = layout(&page).tags().collect();
    let states = [
        WidgetsSnapshot::default(),
        WidgetsSnapshot {
            selected: SEL_FILLED | SEL_CHIP_B,
            switch: true,
            check: true,
            radio: 2,
            slider: 5,
            choice: 2,
            tile: true,
            spinner: 3,
            ..WidgetsSnapshot::default()
        },
    ];
    for lang in Lang::ALL {
        for values in states {
            let mut ui = headless();
            WidgetsPage::view(
                &FrameSnapshot {
                    lang: *lang,
                    pages: PageSnapshot {
                        widgets: values,
                        ..PageSnapshot::default()
                    },
                    ..FrameSnapshot::default()
                },
                &mut ui,
            );
            finish(&mut ui);
            assert_eq!(ui.tags().collect::<Vec<_>>(), expected, "{lang:?}");
        }
    }
}

#[test]
fn a_tap_toggles_the_control_it_lands_on() {
    let mut page = WidgetsPage::default();
    tap_tag(&mut page, WidgetsAction::Switch.tag());
    assert!(page.view.switch);
    tap_tag(&mut page, WidgetsAction::Check.tag());
    assert!(page.view.check);
    tap_tag(&mut page, WidgetsAction::ChipA.tag());
    assert!(page.view.selected & SEL_CHIP_A != 0);
    tap_tag(&mut page, WidgetsAction::Tile.tag());
    assert!(page.view.tile);
    tap_tag(&mut page, WidgetsAction::Icon.tag());
    assert!(page.view.spinning);
    tap_tag(&mut page, WidgetsAction::Select.tag());
    assert_eq!(page.view.choice, 1);
    tap_tag(&mut page, WidgetsAction::Field.tag());
    assert!(page.field.focused());
}

#[test]
fn a_radio_stays_chosen_until_another_is_tapped() {
    let mut page = WidgetsPage::default();
    tap_tag(&mut page, WidgetsAction::Radio2.tag());
    assert_eq!(page.view.radio, 2);
    tap_tag(&mut page, WidgetsAction::Radio2.tag());
    assert_eq!(page.view.radio, 2);
    tap_tag(&mut page, WidgetsAction::Radio1.tag());
    assert_eq!(page.view.radio, 1);
}

#[test]
fn a_slider_follows_the_finger() {
    let mut page = WidgetsPage::default();
    center_on(&mut page, WidgetsAction::Slider.tag());
    let rect = layout(&page).rect(WidgetsAction::Slider.tag()).unwrap();
    let y = (rect.y + rect.h / 2) as u16;
    send(
        &mut page,
        op(GestureEvent::Press {
            id: 0,
            x: rect.x as u16,
            y,
        }),
    );
    let drag = |x: i32| {
        op(GestureEvent::Drag {
            id: 0,
            x: x as u16,
            y,
            at_ms: 0,
        })
    };
    send(&mut page, drag(rect.x));
    assert_eq!(page.slider.value(), 0);
    send(&mut page, drag(rect.right() - 1));
    assert_eq!(page.slider.value(), 100);
}

#[test]
fn a_slider_lets_go_of_the_finger_when_it_lifts() {
    let mut page = WidgetsPage::default();
    center_on(&mut page, WidgetsAction::Slider.tag());
    let rect = layout(&page).rect(WidgetsAction::Slider.tag()).unwrap();
    let y = (rect.y + rect.h / 2) as u16;
    send(
        &mut page,
        op(GestureEvent::Press {
            id: 0,
            x: (rect.x + 20) as u16,
            y,
        }),
    );
    send(
        &mut page,
        op(GestureEvent::Drag {
            id: 0,
            x: (rect.x + 120) as u16,
            y,
            at_ms: 40,
        }),
    );
    assert!(page.scroll.owns(0), "the slider is held");

    send(
        &mut page,
        op(GestureEvent::Swipe {
            id: 0,
            direction: SwipeDirection::Right,
            x: (rect.x + 20) as u16,
            y,
            end_x: (rect.x + 150) as u16,
            end_y: y,
            held_ms: 100,
            distance_px: 130,
            at_ms: 100,
        }),
    );
    assert!(
        !page.scroll.owns(0),
        "a slider the finger has left must not stay held"
    );

    // The next drag across the gallery is a scroll, not another slide.
    let slid = page.slider.value();
    let area = page.scroll.areas()[0].rect;
    send(
        &mut page,
        op(GestureEvent::Press {
            id: 1,
            x: area.x as u16 + 40,
            y: (area.y + 4) as u16,
        }),
    );
    send(
        &mut page,
        op(GestureEvent::Drag {
            id: 1,
            x: area.x as u16 + 40,
            y: (area.y - 16) as u16,
            at_ms: 300,
        }),
    );
    assert_eq!(page.slider.value(), slid, "the slider stayed where it was");
    assert!(
        page.scroll.areas()[0].offset > 0,
        "the gallery took the drag instead"
    );
}

#[test]
fn a_hold_that_never_became_a_swipe_also_lets_go() {
    let mut page = WidgetsPage::default();
    let rect = layout(&page).rect(WidgetsAction::Switch.tag()).unwrap();
    let (x, y) = ((rect.x + rect.w / 2) as u16, (rect.y + rect.h / 2) as u16);
    send(&mut page, op(GestureEvent::Press { id: 0, x, y }));
    assert!(page.scroll.holds(0), "the switch is held");
    send(
        &mut page,
        op(GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 600,
        }),
    );
    assert!(!page.scroll.holds(0));
}

#[test]
fn a_tap_on_empty_space_binds_nothing() {
    let mut page = WidgetsPage::default();
    assert_eq!(send(&mut page, tap(0, 0)), None);
    let area = page.scroll.areas()[0].rect;
    assert_eq!(send(&mut page, tap(area.x as u16, area.y as u16)), None);
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = WidgetsPage::default();
    page.scroll.scroll(0, 1, 0);
    let before = FrameSnapshot {
        page: PageId::Widgets,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            widgets: page.view,
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    page.scroll.scroll(0, 3, 0);
    let after = FrameSnapshot {
        page: PageId::Widgets,
        pages: PageSnapshot {
            scroll: crate::shared::snapshot::ScrollFrame::of(&page.scroll),
            widgets: page.view,
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    let moved = after.pages.scroll.first().offset - before.pages.scroll.first().offset;
    assert!(moved > 0);
    let shift = crate::shared::snapshot::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], moved);
}

#[test]
fn the_spinner_turns_only_while_its_button_is_on() {
    let mut page = WidgetsPage::default();
    let phase = page.view.spinner;
    page.tick(SPIN_MS);
    assert_eq!(
        page.view.spinner, phase,
        "a stopped spinner holds its frame"
    );
    tap_tag(&mut page, WidgetsAction::Icon.tag());
    assert!(page.view.spinning);
    page.tick(SPIN_MS);
    assert_eq!(page.view.spinner, (phase + 1) % 4);
    tap_tag(&mut page, WidgetsAction::Icon.tag());
    assert!(!page.view.spinning);
    let stopped = page.view.spinner;
    page.tick(SPIN_MS);
    assert_eq!(page.view.spinner, stopped);
}

#[test]
fn the_marquee_runs_until_a_tap_holds_it() {
    let mut page = WidgetsPage::default();
    assert!(page.view.marquee, "the gallery opens with a running line");
    let offset = page.view.marquee_offset;
    page.tick(MARQUEE_MS);
    assert!(page.view.marquee_offset > offset, "the line moved");
    tap_tag(&mut page, WidgetsAction::Marquee.tag());
    assert!(!page.view.marquee);
    let stopped = page.view.marquee_offset;
    page.tick(MARQUEE_MS);
    assert_eq!(
        page.view.marquee_offset, stopped,
        "a held marquee stays put"
    );
    tap_tag(&mut page, WidgetsAction::Marquee.tag());
    assert!(page.view.marquee);
    page.tick(MARQUEE_MS);
    assert!(page.view.marquee_offset > stopped, "the line runs again");
}

#[test]
fn the_marquee_sample_is_wider_than_its_box_in_every_language() {
    let metrics = iot_core::ui::font::Metrics::default();
    let box_width = usize::try_from(CONTENT_W).expect("the gallery has a positive width");
    for &lang in Lang::ALL {
        let width = metrics.measure(Msg::MarqueeSample.bytes(lang));
        assert!(width > box_width, "{lang:?} fits the box at {width} px");
    }
}

#[test]
fn the_marquee_box_is_a_touch_target() {
    let page = WidgetsPage::default();
    let rect = layout(&page)
        .rect(WidgetsAction::Marquee.tag())
        .expect("the marquee declares its box");
    assert_eq!(rect.w, i32::from(CONTENT_W));
    assert_eq!(rect.h, i32::from(page::TOUCH));
}

#[test]
fn a_hidden_page_drops_the_finger_and_the_glide() {
    let mut services = Services::default();
    services.widgets.scroll.scroll(0, 3, 1_600);
    services.widgets.scroll.drag(0, 2);
    services.tick(PageId::Widgets, 20);
    services.leave(PageId::Widgets);
    let mut pages = PageSnapshot::default();
    services.get(PageId::Widgets).publish(&mut pages);
    assert_eq!(pages.scroll.first().offset, 0);
    assert_eq!(pages.widgets.pressed, 0);
}
