//! The Audio page: the record control, the capture fallback, and the saved-clip list.

use super::localpage::{Action, AudioPage, DELETE_BASE, PLAY_BASE, RECORD_TAG};
use crate::services::tests::render_snapshot;
use crate::services::{LocalPage, Services, descriptor, testkit};
use crate::shared::i18n::Lang;
use crate::shared::intent::{AudioIntent, BusinessIntent, InputIntent, RecordingIntent};
use crate::shared::model::{AudioPhase, DeviceState, MAX_RECORDINGS, RecordingSummary};
use crate::shared::route::PageId;
use crate::shared::snapshot::FrameSnapshot;
use crate::shared::surface::{finish, headless};
use crate::state::test_support::*;
use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Layout, MAX_NODES};

fn listed(ids: &[u8]) -> DeviceState {
    let items: alloc::vec::Vec<RecordingSummary> = ids
        .iter()
        .map(|&id| RecordingSummary {
            id,
            ms: 1_500 + u32::from(id) * 1_000,
            bytes: 16 * 1_024 + u32::from(id),
        })
        .collect();
    let mut state = DeviceState::default();
    state.backed.recording = true;
    state.recording.set_summaries(&items);
    state
}

fn audio_only() -> DeviceState {
    let mut state = DeviceState::default();
    state.backed.audio = true;
    state
}

fn snapshot(state: &DeviceState) -> FrameSnapshot {
    FrameSnapshot {
        page: PageId::Audio,
        backed: state.backed,
        audio: state.audio_snapshot(),
        recording: state.recording_snapshot(),
        pages: Services::default().snapshot(PageId::Audio),
        ..FrameSnapshot::default()
    }
}

fn layout_for(snapshot: &FrameSnapshot) -> Layout {
    let mut ui = headless();
    descriptor(PageId::Audio).view()(snapshot, &mut ui);
    finish(&mut ui);
    let mut layout = ui.geometry();
    layout.set_page(PageId::Audio.code());
    layout
}

fn press(page: &mut AudioPage, tag: u16, state: &DeviceState) -> Option<BusinessIntent> {
    page.on_action(tag, 0, state)
}

fn routed_tap(layout: &Layout, tag: u16, state: &DeviceState) -> Option<BusinessIntent> {
    let rect = layout.rect(tag)?;
    let op = InputIntent {
        source: 0,
        event: InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: u16::try_from(rect.x + rect.w / 2).ok()?,
            y: u16::try_from(rect.y + rect.h / 2).ok()?,
            held_ms: 0,
            at_ms: 0,
        }),
    };
    Services::default().on_input(&op, state, layout)
}

#[test]
fn a_button_click_only_turns_the_page() {
    assert_eq!(
        translate(
            &op(InputEvent::Button(ButtonEvent::Click)),
            &state_on(PageId::Audio, BREATH),
            &mut Services::default()
        ),
        Some(BusinessIntent::Navigation(NavigationIntent::NextPage)),
        "the button is the page cycle, not the record control"
    );
}

#[test]
fn a_page_tap_no_longer_starts_capture_on_its_own() {
    let tap = tap_gesture(0);
    assert_eq!(
        translate(
            &op(tap),
            &state_on(PageId::Audio, BREATH),
            &mut Services::default()
        ),
        None,
        "the old whole-page tap no longer records"
    );
    assert_eq!(
        translate(&op(tap), &state(LightState::Off), &mut Services::default()),
        None
    );
    assert_eq!(
        target_in(tap, &state_on(PageId::Attitude, BREATH)),
        None,
        "the attitude page has no light verb"
    );
}

#[test]
fn the_whole_page_fits_one_declaration() {
    testkit::assert_single_declaration::<AudioPage>(PageId::Audio);
}

#[test]
fn every_control_has_a_distinct_tag() {
    let mut tags = alloc::vec::Vec::new();
    for index in 0..MAX_RECORDINGS {
        let play = Action::play(index);
        let delete = Action::delete(index);
        assert_eq!(play, PLAY_BASE + index as u16);
        assert_eq!(delete, DELETE_BASE + index as u16);
        assert!((PLAY_BASE..DELETE_BASE).contains(&play));
        assert!(delete >= DELETE_BASE);
        assert!(delete < 32, "tag {delete} leaves the one-byte tag range");
        tags.push(play);
        tags.push(delete);
    }
    tags.push(Action::Refresh as u16);
    tags.push(RECORD_TAG);
    let count = tags.len();
    tags.sort_unstable();
    tags.dedup();
    assert_eq!(tags.len(), count, "two controls share a tag");
}

#[test]
fn the_record_control_starts_and_stops_the_recorder_when_storage_exists() {
    let mut state = listed(&[]);
    let mut page = AudioPage::default();
    assert_eq!(
        press(&mut page, RECORD_TAG, &state),
        Some(BusinessIntent::Recording(RecordingIntent::Start))
    );
    state.recording.active = true;
    assert_eq!(
        press(&mut page, RECORD_TAG, &state),
        Some(BusinessIntent::Recording(RecordingIntent::Stop))
    );
}

#[test]
fn playback_locks_the_record_control_until_it_stops() {
    let mut state = listed(&[2]);
    state.recording.playing = Some(2);
    let mut page = AudioPage::default();
    assert_eq!(press(&mut page, RECORD_TAG, &state), None);
    state.recording.playing = None;
    assert_eq!(
        press(&mut page, RECORD_TAG, &state),
        Some(BusinessIntent::Recording(RecordingIntent::Start))
    );
}

#[test]
fn without_recording_storage_the_record_control_falls_back_to_capture() {
    let mut state = audio_only();
    let mut page = AudioPage::default();
    assert_eq!(
        press(&mut page, RECORD_TAG, &state),
        Some(BusinessIntent::Audio(AudioIntent::Start))
    );
    state.audio.phase = AudioPhase::Recording;
    assert_eq!(
        press(&mut page, RECORD_TAG, &state),
        Some(BusinessIntent::Audio(AudioIntent::Stop))
    );
    assert_eq!(
        press(&mut page, RECORD_TAG, &DeviceState::default()),
        None,
        "a board with neither audio nor recordings has no record action"
    );
}

#[test]
fn only_recording_backing_is_enough_for_the_audio_route() {
    let mut recording = DeviceState::default().backed;
    recording.recording = true;
    assert!(PageId::Audio.is_backed(recording));
    let mut audio = DeviceState::default().backed;
    audio.audio = true;
    assert!(PageId::Audio.is_backed(audio));
    assert!(!PageId::Audio.is_backed(DeviceState::default().backed));
}

#[test]
fn a_recording_only_page_draws_no_meter() {
    let mut state = listed(&[2]);
    state.backed.audio = false;
    let base = snapshot(&state);
    let mut moved = base;
    moved.audio.phase = AudioPhase::Recording;
    moved.audio.dba_lsb = 12_000;
    moved.audio.elapsed_ms = 9_000;
    assert_eq!(
        render_snapshot(&base, false),
        render_snapshot(&moved, false),
        "no audio capability means no level or timer is drawn"
    );
}

#[test]
fn a_routed_tap_on_the_record_button_reaches_the_recorder() {
    let mut state = listed(&[]);
    let backed = state.backed;
    state.nav.go(PageId::Audio, backed, state.surface_roles);
    let layout = layout_for(&snapshot(&state));
    assert_eq!(
        routed_tap(&layout, RECORD_TAG, &state),
        Some(BusinessIntent::Recording(RecordingIntent::Start))
    );
    state.recording.active = true;
    assert_eq!(
        routed_tap(&layout, RECORD_TAG, &state),
        Some(BusinessIntent::Recording(RecordingIntent::Stop))
    );
}

#[test]
fn a_routed_tap_on_the_record_button_falls_back_to_capture_without_storage() {
    let mut state = audio_only();
    state.recording.set_summaries(&[]);
    let backed = state.backed;
    state.nav.go(PageId::Audio, backed, state.surface_roles);
    let layout = layout_for(&snapshot(&state));
    assert_eq!(
        routed_tap(&layout, RECORD_TAG, &state),
        Some(BusinessIntent::Audio(AudioIntent::Start))
    );
    state.audio.phase = AudioPhase::Recording;
    assert_eq!(
        routed_tap(&layout, RECORD_TAG, &state),
        Some(BusinessIntent::Audio(AudioIntent::Stop))
    );
}

#[test]
fn refresh_asks_for_the_store_list_and_needs_storage() {
    let mut page = AudioPage::default();
    let state = listed(&[]);
    assert_eq!(
        press(&mut page, Action::Refresh as u16, &state),
        Some(BusinessIntent::Recording(RecordingIntent::Refresh))
    );
    assert_eq!(
        press(&mut page, Action::Refresh as u16, &DeviceState::default()),
        None
    );
}

#[test]
fn playing_and_stopping_each_row_carries_its_recording_id() {
    let mut state = listed(&[3, 7, 1]);
    let mut page = AudioPage::default();
    for (index, id) in [3u8, 7, 1].into_iter().enumerate() {
        assert_eq!(
            press(&mut page, Action::play(index), &state),
            Some(BusinessIntent::Recording(RecordingIntent::Play(id))),
            "row {index}"
        );
    }
    state.recording.playing = Some(7);
    assert_eq!(
        press(&mut page, Action::play(1), &state),
        Some(BusinessIntent::Recording(RecordingIntent::StopPlay))
    );
    assert_eq!(
        press(&mut page, Action::play(0), &state),
        Some(BusinessIntent::Recording(RecordingIntent::Play(3)))
    );
    assert_eq!(
        press(&mut page, Action::play(3), &state),
        None,
        "a slot past the list has no recording"
    );
}

#[test]
fn deleting_each_row_carries_its_recording_id() {
    let state = listed(&[3, 7, 1]);
    let mut page = AudioPage::default();
    for (index, id) in [3u8, 7, 1].into_iter().enumerate() {
        assert_eq!(
            press(&mut page, Action::delete(index), &state),
            Some(BusinessIntent::Recording(RecordingIntent::Delete(id))),
            "row {index}"
        );
    }
    assert_eq!(press(&mut page, Action::delete(3), &state), None);
    assert_eq!(press(&mut page, RECORD_TAG + 1, &state), None);
}

#[test]
fn recording_locks_play_but_still_allows_delete() {
    let mut state = listed(&[2, 5]);
    state.recording.active = true;
    let mut page = AudioPage::default();
    assert_eq!(press(&mut page, Action::play(0), &state), None);
    assert_eq!(press(&mut page, Action::play(1), &state), None);
    assert_eq!(
        press(&mut page, Action::delete(0), &state),
        Some(BusinessIntent::Recording(RecordingIntent::Delete(2)))
    );
}

#[test]
fn a_board_without_recording_storage_ignores_every_action() {
    let mut state = listed(&[2]);
    state.backed.recording = false;
    let mut page = AudioPage::default();
    for tag in [Action::Refresh as u16, Action::play(0), Action::delete(0)] {
        assert_eq!(press(&mut page, tag, &state), None, "tag {tag}");
    }
}

#[test]
fn a_routed_tap_reaches_the_row_button_under_it() {
    let mut state = listed(&[4, 9]);
    let backed = state.backed;
    state.nav.go(PageId::Audio, backed, state.surface_roles);
    let layout = layout_for(&snapshot(&state));
    assert_eq!(
        routed_tap(&layout, Action::play(0), &state),
        Some(BusinessIntent::Recording(RecordingIntent::Play(4)))
    );
}

#[test]
fn the_empty_storage_locked_and_listed_pictures_differ() {
    let empty = { render_snapshot(&snapshot(&listed(&[])), false) };
    let locked = {
        let mut state = listed(&[2]);
        state.recording.active = true;
        render_snapshot(&snapshot(&state), false)
    };
    let listed_picture = render_snapshot(&snapshot(&listed(&[2])), false);
    assert_ne!(empty, listed_picture);
    assert_ne!(empty, locked);
    assert_ne!(listed_picture, locked);

    let mut missing = listed(&[2]);
    missing.backed.recording = false;
    let no_store = render_snapshot(&snapshot(&missing), false);
    assert_ne!(empty, no_store);
}

#[test]
fn a_full_list_fits_every_language_budget() {
    let ids: alloc::vec::Vec<u8> = (0..MAX_RECORDINGS as u8).collect();
    let mut state = listed(&ids);
    state.recording.playing = Some(4);
    let base = snapshot(&state);
    for lang in Lang::ALL {
        let snapshot = FrameSnapshot {
            lang: *lang,
            ..base
        };
        let mut ui = headless();
        descriptor(PageId::Audio).view()(&snapshot, &mut ui);
        assert!(
            ui.node_count() <= MAX_NODES,
            "{lang:?}: {} nodes",
            ui.node_count()
        );
        assert!(
            ui.text_bytes() <= 2048,
            "{lang:?}: {} bytes",
            ui.text_bytes()
        );
        finish(&mut ui);
        let layout = ui.geometry();
        for (index, _) in ids.iter().enumerate() {
            assert!(layout.rect(Action::play(index)).is_some(), "row {index}");
            assert!(layout.rect(Action::delete(index)).is_some(), "row {index}");
        }
    }
}
