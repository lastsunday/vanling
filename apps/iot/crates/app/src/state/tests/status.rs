use super::*;
use crate::shared::intent::{SystemIntent, WebIntent};
use crate::shared::model::{
    ButtonMark, InputMark, LinkMark, RemoteMark, SERVER_PAUSE_SECS, TimeOfDay, TouchMark,
};
use iot_core::drivers::input::ButtonEvent;
use iot_core::drivers::network::{LinkPhase, LinkStatus, NetworkError};
use iot_core::ui::Layout;

fn networked() -> DeviceManager {
    DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        ..Default::default()
    })
}

fn link(phase: LinkPhase) -> BusinessIntent {
    BusinessIntent::Link(LinkIntent::Status(LinkStatus {
        phase,
        ..LinkStatus::default()
    }))
}

#[test]
fn a_gesture_posts_its_name_then_fades_for_three_seconds() {
    let mut manager = networked();
    manager.tick_status(1_000);
    assert!(manager.state_ref().status_snapshot().input.is_none());

    manager.apply_input(tap());
    manager.tick_status(1_000);
    let snapshot = manager.state_ref().status_snapshot();
    assert_eq!(snapshot.input, Some(InputMark::Touch(TouchMark::Tap)));
    assert_eq!(snapshot.input_alpha, 255);
    assert_eq!(manager.status_wake_ms(1_000), Some(1_050));

    manager.tick_status(2_500);
    assert_eq!(
        manager.state_ref().status_snapshot().input_alpha,
        128,
        "alpha follows the remaining half of the three-second window"
    );
    manager.tick_status(3_999);
    let almost = manager.state_ref().status_snapshot();
    assert_eq!(almost.input, Some(InputMark::Touch(TouchMark::Tap)));
    assert_eq!(almost.input_alpha, 1);
    assert_eq!(manager.status_wake_ms(3_999), Some(4_000));
    manager.tick_status(4_000);
    assert_eq!(manager.state_ref().status_snapshot().input, None);
    assert_eq!(manager.status_wake_ms(4_000), None);
}

#[test]
fn a_physical_button_event_posts_a_state_label() {
    let mut manager = networked();
    manager.apply_input(op(InputEvent::Button(ButtonEvent::DoubleClick)));
    manager.tick_status(1_000);
    let snapshot = manager.state_ref().status_snapshot();
    assert_eq!(
        snapshot.input,
        Some(InputMark::Button(ButtonMark::DoubleClick))
    );
    assert_eq!(snapshot.input_alpha, 255);
    assert_eq!(manager.status_wake_ms(1_000), Some(1_050));

    manager.apply_input(op(InputEvent::Button(ButtonEvent::LongPress)));
    manager.tick_status(4_000);
    let refreshed = manager.state_ref().status_snapshot();
    assert_eq!(
        refreshed.input,
        Some(InputMark::Button(ButtonMark::LongPress))
    );
    assert_eq!(refreshed.input_alpha, 255);
    manager.tick_status(7_000);
    assert_eq!(manager.state_ref().status_snapshot().input, None);
}

#[test]
fn saved_recording_playback_shows_playing_and_animates() {
    let mut manager = networked();
    manager.observe_playback_peaks([9; 32], 1_000);
    manager.state_mut().recording.playing = Some(2);
    let status = manager.state_ref().status_snapshot();
    assert!(status.playing && status.animating());
    assert_eq!(status.playback_wave, [9; 32]);
    assert_eq!(status.recording_wave, [0; 32]);
}

#[test]
fn a_reported_time_sets_the_clock_without_counting_as_an_action() {
    let mut manager = networked();
    let before = manager.state().actions;
    let late = TimeOfDay {
        hour: 23,
        minute: 59,
        second: 50,
    };
    let command = manager.apply_business(BusinessIntent::System(SystemIntent::SetTime(late)));
    assert_eq!(command, None);
    assert_eq!(manager.state().actions, before);

    manager.tick_status(1_000);
    let snapshot = manager.state_ref().status_snapshot();
    assert_eq!(
        snapshot.clock,
        Some(TimeOfDay {
            hour: 7,
            minute: 59,
            second: 50
        })
    );
    assert!(!snapshot.is_empty());
    assert_eq!(manager.status_wake_ms(1_000), Some(11_000));

    manager.tick_status(11_000);
    assert_eq!(
        manager.state_ref().status_snapshot().clock,
        Some(TimeOfDay {
            hour: 8,
            minute: 0,
            second: 0
        })
    );

    let rtc = TimeOfDay {
        hour: 8,
        minute: 15,
        second: 5,
    };
    manager.apply_wall_time(20_000, rtc);
    manager.tick_status(20_000);
    assert_eq!(
        manager.state_ref().status_snapshot().clock,
        Some(TimeOfDay {
            hour: 16,
            minute: 15,
            second: 5
        }),
        "the footer clock renders UTC in the configured local offset"
    );
}

#[test]
fn a_link_phase_change_posts_news_while_the_icon_stays_resident() {
    let mut manager = networked();
    manager.tick_status(1_000);
    let initial = manager.state_ref().status_snapshot();
    assert_eq!(initial.link, None);
    assert_eq!(initial.link_notice, None);

    manager.apply_business(link(LinkPhase::Connecting));
    manager.tick_status(2_000);
    let joining = manager.state_ref().status_snapshot();
    assert_eq!(joining.link, Some(LinkMark::Joining));
    assert_eq!(joining.link_notice, Some(LinkMark::Joining));
    assert_eq!(joining.link_alpha, 255);
    assert_eq!(manager.status_wake_ms(2_000), Some(2_050));

    manager.tick_status(7_000);
    let after = manager.state_ref().status_snapshot();
    assert_eq!(after.link, Some(LinkMark::Joining));
    assert_eq!(after.link_notice, None);

    manager.apply_business(link(LinkPhase::Connected));
    manager.tick_status(8_000);
    let up = manager.state_ref().status_snapshot();
    assert_eq!(up.link, Some(LinkMark::Up));
    assert_eq!(up.link_notice, Some(LinkMark::Up));

    manager.apply_business(link(LinkPhase::Connected));
    manager.tick_status(9_000);
    let repeated = manager.state_ref().status_snapshot();
    assert_eq!(repeated.link_notice, Some(LinkMark::Up));
    assert!(
        repeated.link_alpha < 255,
        "a repeated phase does not refresh the post"
    );
    manager.tick_status(13_000);
    assert_eq!(manager.state_ref().status_snapshot().link_notice, None);

    manager.apply_business(link(LinkPhase::Failed(NetworkError::Busy)));
    manager.tick_status(14_000);
    let failed = manager.state_ref().status_snapshot();
    assert_eq!(failed.link, Some(LinkMark::Failed));
    assert_eq!(failed.link_notice, Some(LinkMark::Failed));

    manager.apply_business(link(LinkPhase::Off));
    manager.tick_status(15_000);
    let off = manager.state_ref().status_snapshot();
    assert_eq!(off.link, None);
    assert_eq!(off.link_notice, Some(LinkMark::Off));
}

#[test]
fn the_footer_tracks_a_live_server_pause_only_with_network_backing() {
    let mut manager = networked();
    let serving = manager.state_ref().status_snapshot();
    assert!(serving.serving);
    assert_eq!(serving.resume_secs, 0);

    manager.apply_business(BusinessIntent::Web(WebIntent::Pause));
    let paused = manager.state_ref().status_snapshot();
    assert!(!paused.serving);
    assert_eq!(paused.resume_secs, SERVER_PAUSE_SECS);

    manager.apply_business(BusinessIntent::Web(WebIntent::ResumeIn(17)));
    assert_eq!(manager.state_ref().status_snapshot().resume_secs, 17);

    manager.apply_business(BusinessIntent::Web(WebIntent::AutoResume));
    let resumed = manager.state_ref().status_snapshot();
    assert!(resumed.serving);
    assert_eq!(resumed.resume_secs, 0);

    let mut unbacked = DeviceManager::boot(Boot::default());
    unbacked.apply_business(BusinessIntent::Web(WebIntent::Pause));
    assert_eq!(unbacked.state_ref().status_snapshot().resume_secs, 0);
}

#[test]
fn a_board_without_a_network_has_no_link_mark_or_news() {
    let mut manager = DeviceManager::boot(Boot::default());
    manager.apply_business(link(LinkPhase::Connected));
    manager.tick_status(1_000);
    let snapshot = manager.state_ref().status_snapshot();
    assert_eq!(snapshot.link, None);
    assert_eq!(snapshot.link_notice, None);
    assert_eq!(manager.status_wake_ms(1_000), None);
}

#[test]
fn traffic_arrows_follow_the_connected_link_and_clear_on_loss() {
    let mut manager = networked();
    let traffic = |upload, download| BusinessIntent::Link(LinkIntent::Traffic { upload, download });
    manager.apply_business(traffic(true, true));
    manager.tick_status(1_000);
    let offline = manager.state_ref().status_snapshot();
    assert!(!offline.upload && !offline.download);

    manager.apply_business(link(LinkPhase::Connected));
    manager.apply_business(traffic(true, false));
    manager.tick_status(1_250);
    let upload = manager.state_ref().status_snapshot();
    assert!(upload.upload && !upload.download);

    manager.apply_business(traffic(false, true));
    manager.tick_status(1_500);
    let download = manager.state_ref().status_snapshot();
    assert!(!download.upload && download.download);

    manager.apply_business(traffic(true, true));
    manager.tick_status(1_750);
    let both = manager.state_ref().status_snapshot();
    assert!(both.upload && both.download);

    manager.apply_business(link(LinkPhase::Connecting));
    manager.apply_business(traffic(true, true));
    manager.tick_status(2_000);
    let lost = manager.state_ref().status_snapshot();
    assert!(!lost.upload && !lost.download);
    assert_eq!(
        lost.link_notice,
        Some(LinkMark::Joining),
        "traffic windows do not add link news of their own"
    );
}

#[test]
fn a_remote_intent_marks_the_input_slot_while_local_actions_do_not() {
    let mut manager = networked();
    manager.tick_status(1_000);
    let light = BusinessIntent::Light {
        instance: 0,
        action: LightAction::Cycle,
    };
    manager.apply_intent(Intent::Remote(light), &Layout::EMPTY);
    manager.tick_status(1_000);
    let marked = manager.state_ref().status_snapshot();
    assert_eq!(marked.input, Some(InputMark::Remote(RemoteMark::Light)));
    assert_eq!(marked.input_alpha, 255);
    assert_eq!(manager.status_wake_ms(1_000), Some(1_050));

    manager.tick_status(4_000);
    assert_eq!(manager.state_ref().status_snapshot().input, None);

    manager.apply_intent(Intent::Business(light), &Layout::EMPTY);
    manager.tick_status(5_000);
    assert_eq!(
        manager.state_ref().status_snapshot().input,
        None,
        "a local action does not borrow the remote mark"
    );
}
