//! The Speaker page's input contract: five tagged tones play, tapping elsewhere does nothing,
//! holding anywhere mutes, the button only navigates, and no gesture moves a light.

use crate::services::speaker::SpeakerPage;
use crate::services::speaker::localpage::VOLUME_TAG;
use crate::services::{LocalPage, Services, testkit};
use crate::shared::intent::{InputIntent, NavigationIntent, PlaybackAction};
use crate::state::test_support::*;
use iot_core::drivers::playback::Sound;
use iot_core::ui::Layout;

fn on_speaker() -> DeviceState {
    state_on(PageId::Speaker, BREATH)
}

fn speaker_layout() -> Layout {
    let page = SpeakerPage::default();
    testkit::layout(&page, PageId::Speaker)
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

fn send(
    services: &mut Services,
    event: InputEvent,
    state: &DeviceState,
    layout: &Layout,
) -> Option<BusinessIntent> {
    let op = InputIntent { source: 0, event };
    services.on_input(&op, state, layout)
}

fn drag_at(id: u8, x: u16, y: u16) -> InputEvent {
    InputEvent::Gesture(GestureEvent::Drag { id, x, y, at_ms: 1 })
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
    let mut page = SpeakerPage::default();
    for tag in [0, VOLUME_TAG, 7, 99] {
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
fn the_volume_slider_reports_the_position_under_the_finger() {
    let state = on_speaker();
    let layout = speaker_layout();
    let track = layout.rect(VOLUME_TAG).expect("the volume slider is drawn");
    let left = u16::try_from(track.x).unwrap();
    let right = u16::try_from(track.x + track.w).unwrap();
    let mid = u16::try_from(track.x + track.w / 2).unwrap();
    let y = u16::try_from(track.y + track.h / 2).unwrap();
    let mut services = Services::default();
    let volume = |pct| Some(BusinessIntent::Playback(PlaybackAction::SetVolume(pct)));
    assert_eq!(
        send(
            &mut services,
            InputEvent::Gesture(GestureEvent::Press { id: 0, x: left, y }),
            &state,
            &layout
        ),
        volume(0)
    );
    assert_eq!(
        send(&mut services, drag_at(0, right, y), &state, &layout),
        volume(100)
    );
    assert_eq!(
        send(&mut services, drag_at(0, mid, y), &state, &layout),
        volume(50)
    );
}

#[test]
fn a_press_off_the_slider_clears_the_volume_hold() {
    let state = on_speaker();
    let layout = speaker_layout();
    let track = layout.rect(VOLUME_TAG).expect("the volume slider is drawn");
    let x = u16::try_from(track.x + track.w / 2).unwrap();
    let y = u16::try_from(track.y + track.h / 2).unwrap();
    let mut services = Services::default();
    assert!(
        send(
            &mut services,
            InputEvent::Gesture(GestureEvent::Press { id: 0, x, y }),
            &state,
            &layout
        )
        .is_some()
    );
    assert_eq!(
        send(
            &mut services,
            InputEvent::Gesture(GestureEvent::Press { id: 0, x: 2, y: 2 }),
            &state,
            &layout
        ),
        None
    );
    assert_eq!(send(&mut services, drag_at(0, x, y), &state, &layout), None);
}

#[test]
fn only_the_finger_that_held_the_slider_drags_it() {
    let state = on_speaker();
    let layout = speaker_layout();
    let track = layout.rect(VOLUME_TAG).expect("the volume slider is drawn");
    let left = u16::try_from(track.x).unwrap();
    let right = u16::try_from(track.x + track.w).unwrap();
    let y = u16::try_from(track.y + track.h / 2).unwrap();
    let mut services = Services::default();
    assert_eq!(
        send(
            &mut services,
            InputEvent::Gesture(GestureEvent::Press { id: 0, x: left, y }),
            &state,
            &layout
        ),
        Some(BusinessIntent::Playback(PlaybackAction::SetVolume(0)))
    );
    assert_eq!(
        send(&mut services, drag_at(1, right, y), &state, &layout),
        None,
        "a second finger does not take the slider"
    );
    assert_eq!(
        send(&mut services, drag_at(0, right, y), &state, &layout),
        Some(BusinessIntent::Playback(PlaybackAction::SetVolume(100)))
    );
}

#[test]
fn a_played_tone_or_leaving_the_page_drops_the_volume_hold() {
    let state = on_speaker();
    let layout = speaker_layout();
    let track = layout.rect(VOLUME_TAG).expect("the volume slider is drawn");
    let tone = layout.rect(1).expect("a tone button");
    let x = u16::try_from(track.x + track.w / 2).unwrap();
    let y = u16::try_from(track.y + track.h / 2).unwrap();
    let mut services = Services::default();
    assert!(
        send(
            &mut services,
            InputEvent::Gesture(GestureEvent::Press { id: 0, x, y }),
            &state,
            &layout
        )
        .is_some()
    );
    assert_eq!(
        send(
            &mut services,
            InputEvent::Gesture(GestureEvent::Tap {
                id: 2,
                x: (tone.x + tone.w / 2) as u16,
                y: (tone.y + tone.h / 2) as u16,
                held_ms: 10,
                at_ms: 0,
            }),
            &state,
            &layout
        ),
        Some(BusinessIntent::Playback(PlaybackAction::Play(
            Sound::CYCLE[0]
        )))
    );
    assert_eq!(
        send(&mut services, drag_at(0, x, y), &state, &layout),
        None,
        "playing a tone drops the volume hold"
    );
    assert!(
        send(
            &mut services,
            InputEvent::Gesture(GestureEvent::Press { id: 1, x, y }),
            &state,
            &layout
        )
        .is_some()
    );
    assert_eq!(
        send(&mut services, drag_at(1, x, y), &state, &layout),
        Some(BusinessIntent::Playback(PlaybackAction::SetVolume(50))),
        "the drag is live before leaving"
    );
    services.leave(PageId::Speaker);
    assert_eq!(
        send(&mut services, drag_at(1, x, y), &state, &layout),
        None,
        "leaving drops the hold"
    );
}

#[test]
fn the_whole_page_fits_one_declaration() {
    testkit::assert_single_declaration::<SpeakerPage>(PageId::Speaker);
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
