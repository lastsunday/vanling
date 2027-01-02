use super::super::Differ;
use super::super::test_support::*;
use super::*;
use crate::shared::intent::{AudioIntent, BusinessIntent, NavigationIntent, recognize};
use crate::shared::model::SurfaceRole;
use crate::shared::snapshot::{BreathSnapshot, LightSnapshot};
use crate::state::{AudioPhase, Backed, Boot, Breath, DeviceManager, LightState, NetworkState};
use iot_core::drivers::audio::{AudioEnvelope, AudioSample, SAMPLES_PER_COLUMN};
use iot_core::drivers::input::{
    GestureEvent, InputEvent, MAX_TOUCH_POINTS, SwipeDirection, TouchEvent, TouchPoint, TouchStatus,
};
use iot_core::drivers::network::{LinkStatus, NetworkMode, SetupHost};
use iot_core::light::{Effect, Rgb, hsv_to_rgb, scale_brightness};

#[test]
fn the_board_address_reaches_the_screen_with_the_rest_of_the_header() {
    let mac = [0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef];
    let mut state = state(LightState::boot());
    state.network.mac = Some(mac);
    assert_eq!(
        frame_snapshot(
            &state,
            &PageSnapshot::default(),
            &EffectiveDemand::default()
        )
        .mac,
        Some(mac)
    );
}

#[test]
fn the_audio_page_draws_the_capture_the_phase_points_at() {
    let mut manager = DeviceManager::boot(Boot {
        backed: Backed {
            files: false,
            audio: true,
            ..Backed::NONE
        },
        ..Default::default()
    });
    let mut envelope = AudioEnvelope::default();
    let mut samples = [0_i16; SAMPLES_PER_COLUMN as usize];
    samples[0] = i16::MIN;
    envelope.push(&samples);
    let poll = AudioSample {
        envelope,
        elapsed_ms: 1_000,
        restarts: 2,
        dba_lsb: 0,
        fault: None,
    };
    manager.apply_capture(poll, 1_000);
    assert_eq!(
        frame_snapshot(&manager.state(), &PageSnapshot::default(), manager.demand())
            .audio
            .phase,
        AudioPhase::Idle,
        "polling alone never starts a capture"
    );
    manager.apply_business(BusinessIntent::Audio(AudioIntent::Start));
    manager.apply_business(BusinessIntent::Navigation(NavigationIntent::NextPage));
    let recording =
        frame_snapshot(&manager.state(), &PageSnapshot::default(), manager.demand()).audio;
    assert_eq!(recording.phase, AudioPhase::Recording);
    assert_eq!(
        recording.envelope, poll.envelope,
        "a live capture draws live"
    );
    assert_eq!(
        recording.restarts, 2,
        "the repair count has to reach the screen, or a stalled capture that was \
         recovered from still reads as a capture that simply went quiet"
    );

    manager.apply_business(BusinessIntent::Audio(AudioIntent::Stop));
    let stopped =
        frame_snapshot(&manager.state(), &PageSnapshot::default(), manager.demand()).audio;
    assert_eq!(stopped.phase, AudioPhase::Stopped);
    assert_eq!(
        stopped.envelope, poll.envelope,
        "the latch stands in once the driver moves on"
    );
}

#[test]
fn the_frame_projection_owns_every_state_domain() {
    // Compile-time guard rather than a behaviour test: `frame_snapshot` projects
    // `DeviceState` field by field, and a new domain must be looked at there instead of
    // silently reading as its `Default` on the screen.
    fn project_every_field(state: DeviceState) {
        let DeviceState {
            device: _,
            backed: _,
            nav: _,
            setup_requested: _,
            outage_announced: _,
            lights: _,
            backlight: _,
            glow: _,
            surface_roles: _,
            display: _,
            notice: _,
            lamp_override: _,
            motion: _,
            audio: _,
            playback: _,
            recording: _,
            local_media: _,
            camera_active: _,
            network: _,
            http: _,
            server: _,
            certificate: _,
            diagnostics: _,
            sensors: _,
            timezone: _,
            clock_write: _,
            sntp_server: _,
            sntp_sync: _,
            pcf_config: _,
            log_config: _,
            clock_mhz: _,
            touch: _,
            dropped_intents: _,
            actions: _,
            lang: _,
            theme: _,
            clipboard: _,
            status: _,
            uptime_secs: _,
        } = state;
    }
    project_every_field(DeviceState::default());
}

#[test]
fn press_and_frame_snapshots_carry_coordinates() {
    let mut ctl = Differ::new();
    let mut manager = landed();
    collect(&mut ctl, &manager.state());
    manager.apply_input(recognize(
        InputEvent::Gesture(GestureEvent::Press {
            id: 0,
            x: 42,
            y: 97,
        }),
        0,
    ));
    let state = manager.state();
    let mut expected = frame_for(state.lights[0]);
    expected.server.tls = cfg!(feature = "tls");
    expected.touch.presses = 1;
    expected.touch.points = [Some((42, 97)), None];
    assert_eq!(collect(&mut ctl, &state), vec![Seen::Frame(expected)]);
    let mut ctl = Differ::new();
    let mut manager = landed();
    collect(&mut ctl, &manager.state());
    manager.apply_input(recognize(
        InputEvent::Touch(TouchEvent {
            points: [TouchPoint {
                id: 0,
                x: 7,
                y: 8,
                status: TouchStatus::Down,
            }; MAX_TOUCH_POINTS],
            len: 1,
        }),
        0,
    ));
    manager.apply_input(recognize(
        InputEvent::Touch(TouchEvent {
            points: [TouchPoint {
                id: 0,
                x: 9,
                y: 10,
                status: TouchStatus::Contact,
            }; MAX_TOUCH_POINTS],
            len: 1,
        }),
        0,
    ));
    let state = manager.state();
    let seen = collect(&mut ctl, &state);
    let Seen::Frame(frame) = seen[0].clone() else {
        panic!("first diff must carry the frame");
    };
    assert_eq!(
        (frame.touch.frames, frame.touch.points[0]),
        (2, Some((9, 10)))
    );
}

#[test]
fn swipe_chip_and_tap_reach_the_frame() {
    let mut ctl = Differ::new();
    let mut manager = DeviceManager::new();
    collect(&mut ctl, &manager.state());
    manager.apply_input(recognize(
        InputEvent::Gesture(GestureEvent::Swipe {
            id: 0,
            x: 20,
            y: 90,
            end_x: 20,
            end_y: 15,
            direction: SwipeDirection::Up,
            held_ms: 80,
            distance_px: 99,
            at_ms: 80,
        }),
        0,
    ));
    manager.apply_input(recognize(InputEvent::ChipGesture(0x10), 0));
    let state = manager.state();
    let seen = collect(&mut ctl, &state);
    let Seen::Frame(frame) = seen[0].clone() else {
        panic!("first diff must carry the frame");
    };
    assert_eq!(frame.touch.swipes, 1);
    assert_eq!(frame.touch.last_swipe_dir, SwipeDirection::Up.code());
    assert_eq!(frame.touch.last_swipe_dist, 99);
    assert_eq!(frame.touch.last_gesture_origin, Some((20, 90)));
    assert_eq!(frame.touch.last_gesture_end, Some((20, 15)));
    assert_eq!(frame.touch.chip_gesture_id, 0x10);
    let mut ctl = Differ::new();
    let mut manager = DeviceManager::new();
    collect(&mut ctl, &manager.state());
    manager.apply_input(recognize(
        InputEvent::Gesture(GestureEvent::Tap {
            id: 0,
            x: 5,
            y: 7,
            held_ms: 590,
            at_ms: 590,
        }),
        0,
    ));
    let state = manager.state();
    let seen = collect(&mut ctl, &state);
    let Seen::Frame(frame) = seen[0].clone() else {
        panic!("first diff must carry the frame");
    };
    assert_eq!(frame.touch.taps, 1);
    assert_eq!(frame.touch.held_ms, 590);
    assert_eq!(
        frame.touch.last_gesture_origin,
        Some((5, 7)),
        "a tap reports its touch point"
    );
}

#[test]
fn light_snapshot_maps_every_mode() {
    assert_eq!(
        light_snapshot(LightState::Off),
        LightSnapshot {
            mode: MODE_OFF,
            brightness: 0,
            hue: 0,
            saturation: 0,
            effect: 0,
            breath: BreathSnapshot::default(),
        }
    );
    assert_eq!(
        light_snapshot(LightState::Solid {
            hue: 0,
            saturation: 255,
            brightness: 140,
        }),
        LightSnapshot {
            mode: MODE_SOLID,
            brightness: 140,
            hue: 0,
            saturation: 255,
            effect: 0,
            breath: BreathSnapshot::default(),
        },
        "solid reports its brightness, hue and saturation, no breathing dimensions"
    );
    assert_eq!(
        light_snapshot(LightState::Breath(Breath {
            effect: Effect::Breath,
            hue: 17,
            group: [0, 0, 0, 0, 0, 0, 0],
            group_len: 0,
            ..BOOT_BREATH
        }))
        .hue,
        17,
        "an empty group falls back to the standalone hue"
    );
    let breath = light_snapshot(LightState::Breath(BOOT_BREATH));
    assert_eq!(
        (breath.mode, breath.brightness, breath.hue),
        (MODE_BREATH, 77, 0),
        "a breathing light reports its ceiling and group head"
    );
    assert_eq!(
        breath.breath,
        BreathSnapshot {
            period_ms: LightState::DEFAULT_PERIOD_MS as u16,
            hue_period_ms: LightState::DEFAULT_HUE_PERIOD_MS as u16,
            hue_span: LightState::DEFAULT_HUE_SPAN,
            group_len: LightState::DEFAULT_GROUP_LEN,
            min_brightness: LightState::DEFAULT_MIN_BRIGHTNESS,
            max_brightness: LightState::DEFAULT_MAX_BRIGHTNESS,
        },
        "breathing carries every envelope dimension the overlay prints"
    );
    assert_eq!(
        breath.saturation,
        LightState::DEFAULT_SATURATION,
        "breathing carries its saturation at the top level"
    );
}

#[test]
fn light_appearance_maps_every_state() {
    assert_eq!(light_appearance(LightState::Off), LightAppearance::Off);
    assert_eq!(
        light_appearance(LightState::Solid {
            hue: 0,
            saturation: 255,
            brightness: 255,
        }),
        LightAppearance::Color(hsv_to_rgb(0, 255, 255))
    );
    assert_eq!(
        light_appearance(LightState::Solid {
            hue: 0,
            saturation: 255,
            brightness: 128,
        }),
        LightAppearance::Color(scale_brightness(hsv_to_rgb(0, 255, 255), 128)),
        "solid brightness scales the color down toward black"
    );
    assert_eq!(
        light_appearance(LightState::Solid {
            hue: 85,
            saturation: 0,
            brightness: 255,
        }),
        LightAppearance::Color(Rgb(255, 255, 255)),
        "zero saturation keeps the hue and shows white"
    );
    assert_eq!(
        light_appearance(LightState::Solid {
            hue: 85,
            saturation: 255,
            brightness: 0,
        }),
        LightAppearance::Color(Rgb(0, 0, 0)),
        "zero brightness is black"
    );
    assert!(matches!(
        light_appearance(LightState::Breath(Breath {
            effect: Effect::Breath,
            period_ms: 1,
            hue_period_ms: 2,
            hue_span: 3,
            min_brightness: 1,
            max_brightness: 3,
            saturation: 4,
            hue: 5,
            group: [6, 7, 8, 0, 0, 0, 0],
            group_len: 3,
        })),
        LightAppearance::Breathing(_)
    ));
}

#[test]
fn the_link_notice_lands_on_every_lamp_and_no_screen() {
    for (kinds, expected) in [
        (
            [SurfaceRole::Screen, SurfaceRole::Lamp],
            alloc::vec![
                (0, LightAppearance::Off),
                (1, light_appearance(LightState::SETUP))
            ],
        ),
        (
            [SurfaceRole::Lamp, SurfaceRole::Lamp],
            alloc::vec![
                (0, light_appearance(LightState::SETUP)),
                (1, light_appearance(LightState::SETUP)),
            ],
        ),
        (
            [SurfaceRole::Screen, SurfaceRole::Absent],
            alloc::vec![(0, LightAppearance::Off)],
        ),
        ([SurfaceRole::Absent, SurfaceRole::Absent], alloc::vec![]),
    ] {
        let mut ctl = Differ::new();
        let status = DeviceState {
            lights: [LightState::Off, LightState::Off],
            surface_roles: kinds,
            backed: Backed {
                files: false,
                network: true,
                ..Backed::NONE
            },
            network: NetworkState {
                link: LinkStatus {
                    mode: NetworkMode::Setup {
                        host: SetupHost::AccessPoint,
                        cancellable: false,
                    },
                    ..LinkStatus::default()
                },
                ..Default::default()
            },
            ..DeviceState::default()
        };
        assert_eq!(
            light_appearances(collect(&mut ctl, &status)),
            expected,
            "{kinds:?}"
        );
    }
}

#[cfg(feature = "page-model")]
mod page_tests {
    use super::*;
    use crate::state::PageId;
    use iot_core::demand::{DemandKey, Mode, parse_override};
    use iot_core::drivers::motion::MotionCapabilities;

    #[test]
    fn the_snapshot_carries_the_demand_in_force_not_the_pages_own() {
        let setup = Boot {
            backed: Backed {
                files: false,
                motion: Some(MotionCapabilities::EMPTY),
                audio: true,
                camera: true,
                ..Backed::NONE
            },
            demand_keys: alloc::vec![
                DemandKey::MOTION,
                DemandKey::AUDIO,
                DemandKey::CAMERA,
                DemandKey::DISPLAY
            ],
            boot_page: PageId::Camera,
            ..Default::default()
        };
        let mut quiet_manager = DeviceManager::boot(setup.clone());
        quiet_manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver));
        assert_eq!(quiet_manager.state().page(), PageId::Camera);
        let quiet = *quiet_manager.demand();
        assert_eq!(quiet.claim(DemandKey::CAMERA).mode, Mode::Continuous);

        let mut manager = DeviceManager::boot(Boot {
            overrides: parse_override("camera=off"),
            ..setup
        });
        manager.apply_business(BusinessIntent::Navigation(NavigationIntent::SplashOver));
        assert_eq!(manager.demand().claim(DemandKey::CAMERA).mode, Mode::Off);

        let snapshot = frame_snapshot(&manager.state(), &PageSnapshot::default(), manager.demand());
        assert_eq!(snapshot.demand.claim(DemandKey::CAMERA).mode, Mode::Off);
        assert_eq!(
            frame_snapshot(&manager.state(), &PageSnapshot::default(), &quiet)
                .demand
                .claim(DemandKey::CAMERA)
                .mode,
            Mode::Continuous,
            "the page's own demand is still there to be passed when it is the one in force"
        );
    }
}
