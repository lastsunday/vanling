//! The Speaker page's input contract: five tagged tones play, tapping elsewhere does nothing,
//! holding anywhere mutes, the button only navigates, and no gesture moves a light.

use crate::services::speaker::SpeakerService;
use crate::services::{LocalPage, Services, testkit};
use crate::shared::intent::{InputIntent, NavigationIntent, PlaybackAction};
use crate::state::test_support::*;
use iot_core::drivers::playback::Sound;
use iot_core::ui::Layout;

fn on_speaker() -> DeviceState {
    state_on(PageId::Speaker, BREATH)
}

fn speaker_layout() -> Layout {
    testkit::layout(&SpeakerService, PageId::Speaker)
}

fn touch(event: InputEvent, state: &DeviceState, layout: &Layout) -> Option<BusinessIntent> {
    let op = InputIntent { source: 0, event };
    let mut services = Services::default();
    services.on_input(&op, state, layout)
}

fn tap_at(x: u16, y: u16, state: &DeviceState, layout: &Layout) -> Option<BusinessIntent> {
    touch(
        InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x,
            y,
            held_ms: 10,
            at_ms: 0,
        }),
        state,
        layout,
    )
}

fn long_press_at(x: u16, y: u16, state: &DeviceState, layout: &Layout) -> Option<BusinessIntent> {
    touch(
        InputEvent::Gesture(GestureEvent::LongPress {
            id: 0,
            x,
            y,
            held_ms: 800,
        }),
        state,
        layout,
    )
}

#[test]
fn each_tagged_tone_button_plays_its_own_sound() {
    let state = on_speaker();
    let layout = speaker_layout();
    for (index, sound) in Sound::CYCLE.into_iter().enumerate() {
        let tag = index as u16 + 1;
        let rect = layout.rect(tag).expect("the tone button is drawn");
        assert!(
            rect.w >= iot_core::ui::panel::TOUCH_MIN as i32
                && rect.h >= iot_core::ui::panel::TOUCH_MIN as i32,
            "{sound:?} is smaller than a touch target"
        );
        assert_eq!(
            tap_at(
                (rect.x + rect.w / 2) as u16,
                (rect.y + rect.h / 2) as u16,
                &state,
                &layout
            ),
            Some(BusinessIntent::Playback(PlaybackAction::Play(sound))),
            "{sound:?}"
        );
    }
}

#[test]
fn tags_outside_the_catalogue_are_ignored() {
    let state = on_speaker();
    let mut page = SpeakerService;
    for tag in [0, 6, 99] {
        assert_eq!(page.on_action(tag, 0, &state), None, "tag {tag}");
    }
}

#[test]
fn a_tap_off_the_tone_buttons_does_not_play() {
    let state = on_speaker();
    let layout = speaker_layout();
    let title = layout.rect(1).expect("a tone button");
    for (x, y) in [(2, 2), (20, 40), (title.x as u16 - 2, title.y as u16)] {
        assert_eq!(tap_at(x, y, &state, &layout), None, "({x}, {y})");
    }
}

#[test]
fn a_hold_anywhere_mutes_and_the_button_only_navigates() {
    let state = on_speaker();
    let layout = speaker_layout();
    let tone = layout.rect(1).expect("a tone button");
    for (x, y) in [
        (2, 2),
        ((tone.x + tone.w / 2) as u16, (tone.y + tone.h / 2) as u16),
    ] {
        assert_eq!(
            long_press_at(x, y, &state, &layout),
            Some(BusinessIntent::Playback(PlaybackAction::SetMuted(true))),
            "({x}, {y})"
        );
    }
    assert_eq!(
        translate(
            &op(InputEvent::Button(ButtonEvent::Click)),
            &state,
            &mut Services::default()
        ),
        Some(BusinessIntent::Navigation(NavigationIntent::NextPage)),
        "the button is the page cycle, not a tone"
    );
    assert_eq!(
        translate(&op(long_press_event()), &state, &mut Services::default()),
        Some(BusinessIntent::Navigation(NavigationIntent::Go(
            PageId::Menu.code()
        ))),
        "the button's hold goes home instead of muting"
    );
}

#[test]
fn a_second_request_from_the_page_names_its_own_sound() {
    let state = on_speaker();
    let layout = speaker_layout();
    let notice = layout.rect(2).expect("the notice button");
    assert_eq!(
        tap_at(
            (notice.x + notice.w / 2) as u16,
            (notice.y + notice.h / 2) as u16,
            &state,
            &layout
        ),
        Some(BusinessIntent::Playback(PlaybackAction::Play(
            Sound::Notice
        )))
    );
}

#[test]
fn the_whole_page_fits_one_declaration() {
    testkit::assert_single_declaration::<SpeakerService>(PageId::Speaker);
}

#[test]
fn the_page_never_moves_a_light() {
    assert_eq!(
        target_in(InputEvent::Button(ButtonEvent::DoubleClick), &on_speaker()),
        target(InputEvent::Button(ButtonEvent::DoubleClick), BREATH),
        "the double-click still steps the table"
    );
    for direction in [
        SwipeDirection::Up,
        SwipeDirection::Down,
        SwipeDirection::Left,
        SwipeDirection::Right,
    ] {
        assert_eq!(
            target_in(swipe_event(direction), &on_speaker()),
            target(swipe_event(direction), BREATH),
            "{direction:?} still moves the light"
        );
    }
    assert_eq!(
        translate(
            &op(InputEvent::Button(ButtonEvent::TripleClick)),
            &on_speaker(),
            &mut Services::default()
        ),
        None,
        "three clicks no longer turn the page"
    );
}

#[test]
fn a_tap_off_the_speaker_page_never_plays() {
    assert_eq!(target(tap_gesture(0), BREATH), None);
}

#[test]
fn a_finished_play_is_never_recognized_from_an_event() {
    for event in [
        InputEvent::Button(ButtonEvent::Click),
        long_press_event(),
        tap_gesture(0),
        InputEvent::Gesture(GestureEvent::LongPress {
            id: 0,
            x: 1,
            y: 2,
            held_ms: 800,
        }),
    ] {
        assert_ne!(
            translate(&op(event), &on_speaker(), &mut Services::default()),
            Some(BusinessIntent::Playback(PlaybackAction::Finished)),
            "{event:?} must not fake a driver report"
        );
    }
}
