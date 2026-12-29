use super::*;
use crate::shared::i18n::Lang;
use crate::state::{AudioPhase, PlaybackPhase};
use iot_core::demand::{Claim, Priority};
use iot_core::drivers::audio::{AudioEnvelope, SAMPLES_PER_COLUMN};
use iot_core::drivers::network::{AccessPoint, ApList, Ipv4, LinkPhase, Ssid};
use iot_core::drivers::playback::Sound;
use iot_core::ui::ThemeId;

fn live_envelope() -> AudioEnvelope {
    let mut envelope = AudioEnvelope::default();
    let mut samples = [0_i16; SAMPLES_PER_COLUMN as usize];
    samples[0] = 0x7F;
    envelope.push(&samples);
    envelope
}

/// The Audio page sets its own step, so the tests follow the table rather than the
/// default — a page that changed its cadence without changing this would fail here.
fn audio_step() -> u64 {
    descriptor(PageId::Audio).repaint_step_ms()
}

#[test]
fn a_language_switch_repaints_a_page_that_only_prints_words() {
    let base = FrameSnapshot::default();
    let mut moved = base;
    moved.lang = Lang::ZhHans;
    assert!(repaint_due(PageId::Env, &base, &moved, 0, true));
    assert!(repaint_due(PageId::Speaker, &base, &moved, 0, true));
}

#[test]
fn a_theme_switch_repaints_a_page_that_only_prints_words() {
    let base = FrameSnapshot::default();
    let mut moved = base;
    moved.theme = ThemeId::Light;
    assert!(repaint_due(PageId::Env, &base, &moved, 0, true));
    assert!(repaint_wanted(PageId::Env, &base, &moved, true));
}

#[test]
fn frame_repaint_waits_out_the_step() {
    let base = FrameSnapshot::default();
    let mut moved = base;
    moved.audio.phase = AudioPhase::Recording;
    assert!(!repaint_due(
        PageId::Audio,
        &base,
        &moved,
        audio_step() - 1,
        false
    ));
    assert!(repaint_due(
        PageId::Audio,
        &base,
        &moved,
        audio_step(),
        false
    ));
}

#[test]
fn frame_repaint_ignores_the_wall_time_counter() {
    let base = FrameSnapshot::default();
    let mut ticked = base;
    ticked.audio.elapsed_ms = 1_234;
    assert!(!repaint_due(
        PageId::Audio,
        &base,
        &ticked,
        audio_step(),
        false
    ));
}

#[test]
fn frame_repaint_audio_tracks_everything_else_it_draws() {
    let base = FrameSnapshot::default();
    let mut phase = base;
    phase.audio.phase = AudioPhase::Recording;
    let mut envelope = base;
    envelope.audio.envelope = live_envelope();
    let mut restarts = base;
    restarts.audio.restarts = 3;
    let mut level = base;
    level.audio.dba_lsb = 0x8000;
    for next in [phase, envelope, restarts, level] {
        assert!(
            repaint_due(PageId::Audio, &base, &next, audio_step(), false),
            "an Audio drift the page draws must repaint"
        );
    }
}

#[test]
fn frame_repaint_attitude_tracks_the_motion_it_draws() {
    let base = FrameSnapshot::default();
    let mut sample = base;
    sample.motion = Some(iot_core::drivers::motion::MotionSample::default());
    let mut counts = base;
    counts.motion_counts.taps = 1;
    let mut caps = base;
    caps.motion_caps = iot_core::drivers::motion::MotionCapabilities::TAP;
    for next in [sample, counts, caps] {
        assert!(
            repaint_due(PageId::Attitude, &base, &next, REPAINT_FLOOR_MS, false),
            "a motion drift the Attitude page draws must repaint"
        );
    }
    let mut ticked = base;
    ticked.audio.elapsed_ms = 10;
    assert!(
        !repaint_due(PageId::Attitude, &base, &ticked, REPAINT_FLOOR_MS, false),
        "the Attitude page draws no elapsed time"
    );
}

#[test]
fn frame_repaint_input_only_for_the_overlay() {
    let base = FrameSnapshot::default();
    let mut ticked = base;
    ticked.audio.envelope = live_envelope();
    assert!(!repaint_due(
        PageId::Input,
        &base,
        &ticked,
        REPAINT_FLOOR_MS,
        false
    ));
    assert!(repaint_due(
        PageId::Input,
        &base,
        &ticked,
        REPAINT_FLOOR_MS,
        true
    ));
}

#[test]
fn frame_repaint_speaker_tracks_the_row_it_draws() {
    let base = FrameSnapshot::default();
    let mut playing = base;
    playing.playback.phase = PlaybackPhase::Playing;
    let mut source = base;
    source.playback.sound = Sound::Rise;
    let mut muted = base;
    muted.playback.muted = true;
    let mut played = base;
    played.playback.plays = 7;
    let mut dropped = base;
    dropped.playback.dropped = 2;
    for next in [playing, source, muted, played, dropped] {
        assert!(
            repaint_due(PageId::Speaker, &base, &next, REPAINT_FLOOR_MS, false),
            "a playback drift the Speaker page draws must repaint even with the overlay off"
        );
    }
}

#[test]
fn frame_repaint_speaker_ignores_a_drift_it_does_not_draw() {
    let base = FrameSnapshot::default();
    let mut drifting = base;
    drifting.audio.envelope = live_envelope();
    for overlay in [false, true] {
        assert!(
            !repaint_due(PageId::Speaker, &base, &drifting, REPAINT_FLOOR_MS, overlay),
            "the Speaker page draws no envelope, so the overlay flag must not re-open it"
        );
    }
}

#[test]
fn frame_repaint_network_tracks_the_link_and_the_list() {
    let base = FrameSnapshot::default();
    let mut associated = base;
    associated.link.phase = LinkPhase::Connecting;
    associated.link.ap = Some(AccessPoint {
        ssid: Ssid::from_octets(b"neighbour"),
        bssid: [1, 2, 3, 4, 5, 6],
        channel: 11,
        rssi: -55,
        secured: true,
    });
    let mut addressed = base;
    addressed.link.address = Some(Ipv4::from_octets([192, 168, 1, 136]));
    let mut scanned = base;
    scanned.aps = Some(ApList::from_ranked(&[AccessPoint::default()]));
    for next in [associated, addressed, scanned] {
        assert!(
            repaint_due(PageId::Network, &base, &next, REPAINT_FLOOR_MS, false),
            "a link or list drift the Network page draws must repaint even with the \
             overlay off"
        );
    }
}

#[test]
fn frame_repaint_network_takes_the_board_address_the_first_time_it_arrives() {
    let base = FrameSnapshot::default();
    let mut addressed = base;
    addressed.mac = Some([0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef]);
    assert!(repaint_due(
        PageId::Network,
        &base,
        &addressed,
        REPAINT_FLOOR_MS,
        false
    ));
}

#[test]
fn frame_repaint_network_ignores_a_drift_it_does_not_draw() {
    let base = FrameSnapshot::default();
    let mut drifting = base;
    drifting.audio.envelope = live_envelope();
    drifting.touch.taps = 12;
    for overlay in [false, true] {
        assert!(
            !repaint_due(PageId::Network, &base, &drifting, REPAINT_FLOOR_MS, overlay),
            "the Network page draws no envelope and no counter"
        );
    }
}

#[test]
fn an_unlit_screen_never_repaints_and_a_dim_one_only_on_a_change() {
    let base = FrameSnapshot::default();
    assert_eq!(base.demand.claim(DemandKey::DISPLAY).mode, Mode::Continuous);

    let mut unlit = base;
    unlit.demand.set(
        DemandKey::DISPLAY,
        Claim::new(Mode::Off, 0, Priority::Primary),
    );
    let mut wobble = unlit;
    wobble.audio.phase = AudioPhase::Recording;

    assert!(
        !repaint_due(PageId::Audio, &unlit, &wobble, 10 * REPAINT_FLOOR_MS, true),
        "a screen nobody is looking at does not get frames no matter what drifts"
    );

    let mut dim = base;
    dim.demand.set(
        DemandKey::DISPLAY,
        Claim::new(Mode::OnChange, 0, Priority::Primary),
    );
    assert!(
        !repaint_due(PageId::Audio, &dim, &dim, 10 * REPAINT_FLOOR_MS, false),
        "nothing changed, so there is nothing to redraw"
    );

    let mut dim_moved = dim;
    dim_moved.audio.phase = AudioPhase::Recording;
    assert!(
        !repaint_due(PageId::Audio, &dim, &dim_moved, audio_step(), false),
        "a dim screen waits out the base cadence before it spends a frame"
    );
    assert!(repaint_due(
        PageId::Audio,
        &dim,
        &dim_moved,
        audio_step() * 4,
        false
    ));
}

#[test]
fn frame_repaint_rgb_tracks_the_lamp_it_edits() {
    let mut base = FrameSnapshot::default();
    base.page = PageId::Rgb;
    let mut lit = base;
    lit.lights[0].mode = 2;
    lit.lights[0].brightness = 180;
    assert!(
        repaint_due(PageId::Rgb, &base, &lit, REPAINT_FLOOR_MS * 4, false),
        "a lamp change the RGB page draws must repaint"
    );
    let mut relaid = base;
    relaid.surface_roles[1] = iot_core::drivers::surface::SurfaceRole::Lamp;
    assert!(
        repaint_due(PageId::Rgb, &base, &relaid, REPAINT_FLOOR_MS * 4, false),
        "a role change that adds a lamp block must repaint"
    );
}

#[test]
fn only_audio_raises_the_step_and_only_text_lowers_it() {
    for page in PageId::ALL {
        let step = descriptor(page).repaint_step_ms();
        match page {
            PageId::Audio => assert!(step > REPAINT_FLOOR_MS, "{page:?} step"),
            PageId::Text
            | PageId::Menu
            | PageId::Widgets
            | PageId::Advanced
            | PageId::Feedback
            | PageId::Extended
            | PageId::Chart
            | PageId::Data
            | PageId::Planner
            | PageId::Records
            | PageId::List
            | PageId::Scroll
            | PageId::Lighting
            | PageId::Rgb
            | PageId::Http
            | PageId::Server
            | PageId::System => assert!(
                step < REPAINT_FLOOR_MS,
                "{page:?} must keep up with a drag, not the idle floor"
            ),
            _ => assert_eq!(step, REPAINT_FLOOR_MS, "{page:?} step"),
        }
    }
}

#[test]
fn the_footer_band_earns_a_repaint_on_any_page_and_even_without_the_overlay() {
    let base = FrameSnapshot::default();
    let mut recording = base;
    recording.status.recording = true;
    recording.status.mic_live = true;
    let mut playing = base;
    playing.status.playing = true;
    playing.status.speaker_live = true;
    let mut both = base;
    both.status.recording = true;
    both.status.playing = true;
    both.status.mic_live = true;
    both.status.speaker_live = true;
    let mut muted = base;
    muted.status.muted = true;
    let mut camera = base;
    camera.status.camera = true;
    for next in [recording, playing, both, muted, camera] {
        assert!(
            repaint_wanted(PageId::Network, &base, &next, false),
            "a footer status move is a frame the panel wants"
        );
        assert!(
            repaint_due(PageId::Network, &base, &next, REPAINT_FLOOR_MS, false),
            "the footer is drawn on every page, so no page may hold it back"
        );
    }
    let mut wave = recording;
    wave.status.recording_wave = [128; 32];
    assert!(
        repaint_wanted(PageId::Network, &recording, &wave, false),
        "a new wave column is a footer change"
    );
    let mut themed = base;
    themed.theme = ThemeId::Light;
    assert!(
        repaint_wanted(PageId::Network, &base, &themed, false),
        "the footer palette follows the theme"
    );
}
