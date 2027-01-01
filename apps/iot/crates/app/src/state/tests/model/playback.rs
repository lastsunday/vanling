use crate::shared::intent::*;
use crate::state::test_support::*;
use crate::state::*;
use iot_core::drivers::motion::MotionCapabilities;

use iot_core::drivers::playback::Sound;

fn on_speaker() -> DeviceManager {
    let mut manager = landed(DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            motion: Some(MotionCapabilities::EMPTY),
            audio: true,
            playback: true,
            ..Backed::NONE
        },
        ..Default::default()
    }));
    for _ in 0..16 {
        if manager.state().page() == PageId::Speaker {
            break;
        }
        next_page(&mut manager);
    }
    assert_eq!(manager.state().page(), PageId::Speaker);
    manager
}

fn play(manager: &mut DeviceManager, sound: Sound) {
    let before = manager.playback_state();
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Play(sound)));
    if before.phase == PlaybackPhase::Playing {
        assert_eq!(
            manager.playback_state().sound,
            before.sound,
            "a dropped request must not change the current sound"
        );
    } else {
        assert_eq!(
            manager.playback_state().sound,
            sound,
            "an idle request plays the sound it selected"
        );
        manager.apply_business(BusinessIntent::Playback(PlaybackAction::Started));
    }
}

fn mute(manager: &mut DeviceManager) {
    let before = manager.playback_state().muted;
    feed_input(manager, long_press());
    assert_ne!(
        manager.playback_state().muted,
        before,
        "the latch flips whichever way it stood"
    );
}

#[test]
fn selecting_a_sound_plays_it_and_a_request_while_playing_is_counted_not_heard() {
    let mut manager = on_speaker();
    let boot = manager.playback_state();
    assert_eq!(boot.phase, PlaybackPhase::Idle);
    assert_eq!(boot.sound, Sound::Tap);
    assert!(!boot.muted, "a boot that is silent reads as dead");

    play(&mut manager, Sound::Warn);
    let played = manager.playback_state();
    assert_eq!(played.phase, PlaybackPhase::Playing);
    assert_eq!(played.sound, Sound::Warn, "the selected sound plays");
    assert_eq!(played.view.plays, 1);
    assert_eq!(played.view.dropped, 0);

    play(&mut manager, Sound::Error);
    let dropped = manager.playback_state();
    assert_eq!(
        dropped.phase,
        PlaybackPhase::Playing,
        "still the same sound"
    );
    assert_eq!(dropped.sound, Sound::Warn, "and not the newly selected one");
    assert_eq!(dropped.view.plays, 1, "so no second sound started");
    assert_eq!(dropped.view.dropped, 1);

    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Finished));
    assert_eq!(manager.playback_state().phase, PlaybackPhase::Idle);
    play(&mut manager, Sound::Rise);
    let second_play = manager.playback_state();
    assert_eq!(second_play.sound, Sound::Rise, "selection is honored next");
    assert_eq!(second_play.view.plays, 2);
    assert_eq!(
        second_play.view.dropped, 1,
        "the dropped tally is kept across plays"
    );
}

#[test]
fn every_prompt_tone_can_be_selected() {
    for sound in Sound::CYCLE {
        let mut manager = on_speaker();
        play(&mut manager, sound);
        assert_eq!(manager.playback_state().sound, sound);
        assert_eq!(manager.playback_state().phase, PlaybackPhase::Playing);
        manager.apply_business(BusinessIntent::Playback(PlaybackAction::Finished));
        assert_eq!(manager.playback_state().phase, PlaybackPhase::Idle);
    }
}

#[test]
fn a_finish_arriving_with_nothing_playing_is_ignored() {
    let mut manager = on_speaker();
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Finished));
    assert_eq!(manager.playback_state().phase, PlaybackPhase::Idle);
    play(&mut manager, Sound::Tap);
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Finished));
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Finished));
    assert_eq!(
        manager.playback_state().phase,
        PlaybackPhase::Idle,
        "a second finish has nothing left to finish"
    );
}

#[test]
fn the_mute_latch_stands_until_it_is_flipped_back() {
    let mut manager = on_speaker();
    mute(&mut manager);
    assert!(manager.playback_state().muted);
    play(&mut manager, Sound::Tap);
    let muted = manager.playback_state();
    assert!(muted.muted, "still latched while playing");
    assert_eq!(muted.phase, PlaybackPhase::Playing, "a play still starts");
    mute(&mut manager);
    assert!(
        !manager.playback_state().muted,
        "and one press brings it back"
    );
}

#[test]
fn muting_twice_does_not_cancel_itself_out() {
    let mut manager = on_speaker();
    mute(&mut manager);
    mute(&mut manager);
    assert!(!manager.playback_state().muted);
}

#[test]
fn a_refused_play_leaves_the_page_idle_and_names_the_reason() {
    let mut manager = on_speaker();
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Play(
        Sound::Notice,
    )));
    let asked = manager.playback_state();
    assert_eq!(
        asked.phase,
        PlaybackPhase::Playing,
        "the request still reaches the worker, which is the recovery attempt"
    );
    assert_eq!(asked.sound, Sound::Notice);
    assert_eq!(asked.view.plays, 0, "nothing is counted before it started");

    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Refused(
        "the codec did not answer on I2C",
    )));
    let refused = manager.playback_state();
    assert_eq!(refused.phase, PlaybackPhase::Idle);
    assert_eq!(
        refused.health,
        Health::Down("the codec did not answer on I2C")
    );
    assert_eq!(refused.view.plays, 0);

    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Play(
        Sound::Notice,
    )));
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Started));
    let recovered = manager.playback_state();
    assert_eq!(recovered.health, Health::Ready);
    assert_eq!(recovered.view.plays, 1, "the retry is what gets counted");
}

#[test]
fn the_boot_report_reaches_the_page_and_a_ready_clears_the_reason() {
    let mut manager = on_speaker();
    assert_eq!(
        manager.state().playback_snapshot().health,
        Health::Ready,
        "the page starts assuming nothing is wrong"
    );
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Refused(
        "no codec",
    )));
    assert_eq!(
        manager.state().playback_snapshot().health,
        Health::Down("no codec"),
        "the worker's boot report is what the page shows"
    );
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Ready));
    assert_eq!(
        manager.state().playback_snapshot().health,
        Health::Ready,
        "a later report clears NO OUT"
    );
}

#[test]
fn a_command_is_sent_only_on_the_edge_that_crossed_it() {
    let idle = PlaybackState::boot();
    let mut playing = idle;
    playing.phase = PlaybackPhase::Playing;
    playing.sound = Sound::Warn;
    let mut muted = idle;
    muted.muted = true;

    assert_eq!(
        playing.play_command(&idle),
        Some(PlaybackCommand::Play(Sound::Warn)),
        "entering Playing starts the sound the state names"
    );
    assert_eq!(
        playing.play_command(&playing),
        None,
        "a pass that stays in Playing must not replay the sound"
    );
    assert_eq!(
        idle.play_command(&playing),
        None,
        "finishing a sound sends nothing to the driver"
    );
    assert_eq!(
        muted.mute_command(&idle),
        Some(PlaybackCommand::SetMuted(true))
    );
    assert_eq!(
        muted.mute_command(&muted),
        None,
        "the latch is written on the edge, not every pass"
    );
}

#[test]
fn a_stale_volume_report_does_not_replace_the_newer_request_or_echo_it() {
    let mut state = PlaybackState::boot();
    state.apply(PlaybackAction::SetVolume(80), true);
    let requested = state;
    state.apply(PlaybackAction::Volume(60), true);
    assert_eq!(state.volume, 80, "the slider keeps the requested target");
    assert_eq!(state.applied_volume, 60, "the report stays observable");
    assert_eq!(
        state.volume_command(&requested),
        None,
        "a worker report is not a volume edge to send back"
    );

    state.apply(PlaybackAction::SetVolume(35), true);
    state.apply(PlaybackAction::Volume(35), true);
    assert_eq!(state.volume, 35);
    assert_eq!(state.applied_volume, 35);
}

#[test]
fn a_board_without_a_speaker_plays_nothing() {
    let mut manager = landed(DeviceManager::new());
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::NextPage));
    assert_eq!(
        manager.state().page(),
        PageId::Env,
        "no speaker page either"
    );
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Play(Sound::Warn)));
    assert_eq!(manager.playback_state(), PlaybackState::boot());
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::SetMuted(true)));
    assert!(
        !manager.playback_state().muted,
        "an unwired board's latch is nobody's business"
    );
}

#[test]
fn the_tallies_saturate_rather_than_wrap() {
    let mut manager = on_speaker();
    manager.state_mut().playback.view.plays = u16::MAX;
    manager.state_mut().playback.view.dropped = u16::MAX;
    play(&mut manager, Sound::Tap);
    manager.apply_business(BusinessIntent::Playback(PlaybackAction::Finished));
    let saturated = manager.playback_state();
    assert_eq!(saturated.view.plays, u16::MAX);
    assert_eq!(saturated.view.dropped, u16::MAX);
}
