use super::*;
use crate::services::Services;
use crate::services::{LocalPage, Service};
use crate::shared::route::PageId;
use crate::shared::surface::{finish, headless};
use alloc::vec::Vec;
use iot_core::drivers::input::{RawPoint, SwipeDirection, TouchContinuity, TouchGestures};
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Layout, PX};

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
    crate::services::layout_of(page, PageId::Widgets)
}

fn hit(page: &mut WidgetsPage, intent: &InputIntent) -> Option<BusinessIntent> {
    let layout = layout(page);
    page.bind(intent, &DeviceState::default(), &layout)
}

fn apply(page: &mut WidgetsPage, intent: BusinessIntent) {
    let mut state = DeviceState::default();
    let layout = layout(page);
    page.remeasure(&layout);
    page.apply(&intent, &mut state);
}

fn key_intent(page: &mut WidgetsPage, cell: usize) -> BusinessIntent {
    let keys = layout(page).rect(keyboard::TAG).expect("a keyboard");
    let (x, y) = keyboard::key_centre(keys, cell);
    hit(page, &tap(x, y)).expect("the key is inside the keyboard")
}

/// Brings a control into the viewport, then taps it where the gallery now draws it.
fn tap_tag(page: &mut WidgetsPage, tag: u16) {
    let area = page.scroll.areas()[0];
    let rect = layout(&page).rect(tag).expect("the control was laid out");
    let middle = rect.y + rect.h / 2 + i32::from(area.offset);
    let target = middle - (area.rect.y + area.rect.bottom()) / 2;
    let delta = target - i32::from(area.offset);
    if delta != 0 {
        page.scroll.scroll(0, (delta / 12) as i8, 0);
    }
    let rect = layout(&page).rect(tag).expect("the control was laid out");
    let x = (rect.x + rect.w / 2) as u16;
    let y = (rect.y + rect.h / 2) as u16;
    let intent = hit(page, &tap(x, y)).expect("the tap lands");
    apply(page, intent);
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
        if let Some(intent) = hit(page, &InputIntent { source: 0, event }) {
            apply(page, intent);
        }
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
    assert!(page.values.slider > 0, "the finger slid the slider");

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
        page.values.selected & SEL_CHIP_B != 0,
        "the tap after a slide reached the chip"
    );
    assert_eq!(page.values.pressed, 0, "and the slide let go");
}

#[test]
fn the_whole_page_fits_one_declaration() {
    for lang in Lang::ALL {
        let mut ui = headless();
        WidgetsPage::view(
            &FrameSnapshot {
                lang: *lang,
                ..FrameSnapshot::default()
            },
            &mut ui,
        );
        assert!(
            ui.node_count() <= iot_core::ui::MAX_NODES,
            "{lang:?}: {} nodes",
            ui.node_count()
        );
        assert!(
            ui.text_bytes() <= 2048,
            "{lang:?}: {} bytes",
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
    assert!(page.values.focus);
    let intent = key_intent(&mut page, 1);
    assert_eq!(
        intent,
        BusinessIntent::Widgets(WidgetsIntent::Key {
            key: Key::Char(b'2'),
            at_ms: 0
        })
    );
    apply(&mut page, intent);
    assert_eq!(page.values.text.as_bytes(), b"a");
    let ok = key_intent(&mut page, 14);
    apply(&mut page, ok);
    assert!(!page.values.focus, "OK puts the gallery back");
}

#[test]
fn the_gallery_field_prints_what_was_typed() {
    let mut page = WidgetsPage::default();
    assert_eq!(field_text(&page.values.text, Lang::En), b"VALUE");
    page.values
        .text
        .edit(Key::Char(crate::shared::intent::Layer::Abc.face(1)), 0);
    assert_eq!(field_text(&page.values.text, Lang::En), b"a");
}

#[test]
fn the_keyboard_is_drawn_only_while_the_field_is_focused() {
    let mut ui = headless();
    WidgetsPage::view(&FrameSnapshot::default(), &mut ui);
    assert!(ui.tags().next().is_some(), "the gallery is up");
    let mut focused = FrameSnapshot::default();
    focused.pages.widgets.focus = true;
    let mut ui = headless();
    let id = declare(&focused, &mut ui).expect("a focused field raises the keyboard");
    finish(&mut ui);
    assert_eq!(ui.rect(id).h, i32::from(keyboard::H));
    assert_eq!(ui.tags().count(), 1, "only the keyboard is up while typing");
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
    assert!(page.values.switch);
    tap_tag(&mut page, WidgetsAction::Check.tag());
    assert!(page.values.check);
    tap_tag(&mut page, WidgetsAction::ChipA.tag());
    assert!(page.values.selected & SEL_CHIP_A != 0);
    tap_tag(&mut page, WidgetsAction::Tile.tag());
    assert!(page.values.tile);
    tap_tag(&mut page, WidgetsAction::Icon.tag());
    assert!(page.values.spinning);
    tap_tag(&mut page, WidgetsAction::Select.tag());
    assert_eq!(page.values.choice, 1);
    tap_tag(&mut page, WidgetsAction::Field.tag());
    assert!(page.values.focus);
}

#[test]
fn a_radio_stays_chosen_until_another_is_tapped() {
    let mut page = WidgetsPage::default();
    tap_tag(&mut page, WidgetsAction::Radio2.tag());
    assert_eq!(page.values.radio, 2);
    tap_tag(&mut page, WidgetsAction::Radio2.tag());
    assert_eq!(page.values.radio, 2);
    tap_tag(&mut page, WidgetsAction::Radio1.tag());
    assert_eq!(page.values.radio, 1);
}

#[test]
fn a_slider_follows_the_finger() {
    let mut page = WidgetsPage::default();
    let rect = layout(&page).rect(WidgetsAction::Slider.tag()).unwrap();
    let press = hit(
        &mut page,
        &op(GestureEvent::Press {
            id: 0,
            x: rect.x as u16,
            y: (rect.y + rect.h / 2) as u16,
        }),
    )
    .expect("the slider takes the press");
    apply(&mut page, press);
    let drag = |x: i32| {
        op(GestureEvent::Drag {
            id: 0,
            x: x as u16,
            y: (rect.y + rect.h / 2) as u16,
            at_ms: 0,
        })
    };
    let left = hit(&mut page, &drag(rect.x)).unwrap();
    apply(&mut page, left);
    assert_eq!(page.values.slider, 0);
    let right = hit(&mut page, &drag(rect.right() - 1)).unwrap();
    apply(&mut page, right);
    assert_eq!(page.values.slider, 99);
}

#[test]
fn a_slider_lets_go_of_the_finger_when_it_lifts() {
    let mut page = WidgetsPage::default();
    let rect = layout(&page).rect(WidgetsAction::Slider.tag()).unwrap();
    let y = (rect.y + rect.h / 2) as u16;
    let press = hit(
        &mut page,
        &op(GestureEvent::Press {
            id: 0,
            x: (rect.x + 20) as u16,
            y,
        }),
    )
    .unwrap();
    apply(&mut page, press);
    let drag = hit(
        &mut page,
        &op(GestureEvent::Drag {
            id: 0,
            x: (rect.x + 120) as u16,
            y,
            at_ms: 40,
        }),
    )
    .unwrap();
    apply(&mut page, drag);
    assert_eq!(page.values.pressed, WidgetsAction::Slider.tag());

    let lift = hit(
        &mut page,
        &op(GestureEvent::Swipe {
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
    )
    .unwrap();
    apply(&mut page, lift);
    assert_eq!(
        page.values.pressed, 0,
        "a slider the finger has left must not stay held"
    );

    // The next drag across the gallery is a scroll, not another slide.
    let slid = page.values.slider;
    let area = page.scroll.areas()[0].rect;
    let grab = hit(
        &mut page,
        &op(GestureEvent::Press {
            id: 1,
            x: area.x as u16 + 40,
            y: (area.y + 4) as u16,
        }),
    )
    .unwrap();
    apply(&mut page, grab);
    let scroll = hit(
        &mut page,
        &op(GestureEvent::Drag {
            id: 1,
            x: area.x as u16 + 40,
            y: (area.y - 16) as u16,
            at_ms: 300,
        }),
    )
    .unwrap();
    apply(&mut page, scroll);
    assert_eq!(page.values.slider, slid, "the slider stayed where it was");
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
    let press = hit(&mut page, &op(GestureEvent::Press { id: 0, x, y })).unwrap();
    apply(&mut page, press);
    assert_eq!(page.values.pressed, WidgetsAction::Switch.tag());
    let hold = hit(
        &mut page,
        &op(GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 600,
        }),
    )
    .expect("a hold ends the press it started");
    apply(&mut page, hold);
    assert_eq!(page.values.pressed, 0);
}

#[test]
fn a_tap_on_empty_space_binds_nothing() {
    let mut page = WidgetsPage::default();
    assert_eq!(hit(&mut page, &tap(0, 0)), None);
    let area = page.scroll.areas()[0].rect;
    assert_eq!(hit(&mut page, &tap(area.x as u16, area.y as u16)), None);
}

#[test]
fn a_scroll_frame_moves_only_the_page() {
    let mut page = WidgetsPage::default();
    let before = FrameSnapshot {
        page: PageId::Widgets,
        pages: PageSnapshot {
            widgets: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    apply(
        &mut page,
        BusinessIntent::Widgets(WidgetsIntent::Scroll {
            area: 0,
            lines: 3,
            speed: 0,
        }),
    );
    let after = FrameSnapshot {
        page: PageId::Widgets,
        pages: PageSnapshot {
            widgets: page.snapshot(),
            ..PageSnapshot::default()
        },
        ..FrameSnapshot::default()
    };
    assert!(after.pages.widgets.area.offset > 0);
    let shift = crate::shared::scroll::shift(&before, &after).expect("a pure scroll");
    assert_eq!(shift.shifts()[0], after.pages.widgets.area.offset);
}

#[test]
fn the_spinner_turns_only_while_its_button_is_on() {
    let mut page = WidgetsPage::default();
    let phase = page.values.spinner;
    page.tick(SPIN_MS);
    assert_eq!(
        page.values.spinner, phase,
        "a stopped spinner holds its frame"
    );
    tap_tag(&mut page, WidgetsAction::Icon.tag());
    assert!(page.values.spinning);
    page.tick(SPIN_MS);
    assert_eq!(page.values.spinner, (phase + 1) % 4);
    tap_tag(&mut page, WidgetsAction::Icon.tag());
    assert!(!page.values.spinning);
    let stopped = page.values.spinner;
    page.tick(SPIN_MS);
    assert_eq!(page.values.spinner, stopped);
}

#[test]
fn a_hidden_page_drops_the_finger_and_the_glide() {
    let mut services = Services::default();
    let mut state = DeviceState::default();
    let press = BusinessIntent::Widgets(WidgetsIntent::Press {
        action: WidgetsAction::Filled,
        id: 1,
        x: 10,
        y: 10,
    });
    services.apply(&press, &mut state);
    let scroll = BusinessIntent::Widgets(WidgetsIntent::Scroll {
        area: 0,
        lines: 3,
        speed: 1_600,
    });
    services.apply(&scroll, &mut state);
    services.tick(PageId::Widgets, 20);
    services.leave(PageId::Widgets);
    let mut pages = PageSnapshot::default();
    services.get(PageId::Widgets).publish(&mut pages);
    assert_eq!(pages.widgets.area.offset, 0);
    assert_eq!(pages.widgets.pressed, 0);
}
