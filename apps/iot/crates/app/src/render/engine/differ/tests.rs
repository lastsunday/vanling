use super::super::projection::frame_snapshot;
use super::super::test_support::*;
use super::*;
use crate::render::LightAppearance;
use crate::state::Breath;
use iot_core::demand::Mode;
use iot_core::drivers::input::{MAX_TOUCH_POINTS, TouchEvent, TouchPoint, TouchStatus};
use iot_core::light::{Effect, Rgb, hsv_to_rgb};

#[test]
fn first_diff_reports_boot_then_silence() {
    let mut ctl = Differ::new();
    let boot = state(LightState::boot());
    let mut seen = Vec::new();
    assert!(
        ctl.diff(
            &boot,
            &PageSnapshot::default(),
            &EffectiveDemand::default(),
            |a, _| seen.push(Seen::of(a))
        ),
        "first sync is a change"
    );
    assert_eq!(
        seen,
        vec![
            Seen::Demand(Mode::Continuous),
            Seen::Display(Default::default()),
            Seen::Frame(frame_for(LightState::boot())),
            Seen::Surface {
                instance: 0,
                light: LightAppearance::Breathing(BOOT_BREATH)
            },
            Seen::Surface {
                instance: 1,
                light: LightAppearance::Breathing(BOOT_BREATH)
            },
        ]
    );
    assert!(
        !ctl.diff(
            &boot,
            &PageSnapshot::default(),
            &EffectiveDemand::default(),
            |_, _| {}
        ),
        "identical state is silent"
    );
    let off = state(LightState::Off);
    assert!(
        ctl.diff(
            &off,
            &PageSnapshot::default(),
            &EffectiveDemand::default(),
            |_, _| {}
        ),
        "changed state is a change"
    );
    assert!(
        !ctl.diff(
            &off,
            &PageSnapshot::default(),
            &EffectiveDemand::default(),
            |_, _| {}
        ),
        "settled state is silent"
    );
}

#[test]
fn off_emits_off_once() {
    let mut ctl = Differ::new();
    collect(&mut ctl, &state(LightState::boot()));
    let off = state(LightState::Off);
    assert_eq!(
        collect(&mut ctl, &off),
        vec![
            Seen::Frame(frame_for(LightState::Off)),
            Seen::Surface {
                instance: 0,
                light: LightAppearance::Off
            },
            Seen::Surface {
                instance: 1,
                light: LightAppearance::Off
            },
        ]
    );
    assert_eq!(collect(&mut ctl, &off), vec![]);
}

#[test]
fn a_state_change_no_renderer_can_see_stays_silent() {
    let mut ctl = Differ::new();
    let boot = state(LightState::boot());
    collect(&mut ctl, &boot);
    let mut moved = boot.clone();
    moved.touch.last = Some(TouchEvent {
        points: [TouchPoint {
            id: 0,
            x: 7,
            y: 8,
            status: TouchStatus::Down,
        }; MAX_TOUCH_POINTS],
        len: 1,
    });
    assert!(collect(&mut ctl, &moved).is_empty());
}

#[test]
fn light_changes_emit_new_appearances() {
    let mut ctl = Differ::new();
    collect(&mut ctl, &state(LightState::boot()));
    let target = state(LightState::Solid {
        hue: 0,
        saturation: 255,
        brightness: 255,
    });
    assert_eq!(
        collect(&mut ctl, &target),
        vec![
            Seen::Frame(frame_for(target.lights[0])),
            Seen::Surface {
                instance: 0,
                light: LightAppearance::Color(hsv_to_rgb(0, 255, 255))
            },
            Seen::Surface {
                instance: 1,
                light: LightAppearance::Color(hsv_to_rgb(0, 255, 255))
            },
        ]
    );
    let recolored = state(LightState::Solid {
        hue: 128,
        saturation: 255,
        brightness: 255,
    });
    assert_eq!(
        collect(&mut ctl, &recolored),
        vec![
            Seen::Frame(frame_for(recolored.lights[0])),
            Seen::Surface {
                instance: 0,
                light: LightAppearance::Color(Rgb(0, 255, 255))
            },
            Seen::Surface {
                instance: 1,
                light: LightAppearance::Color(Rgb(0, 255, 255))
            },
        ]
    );
    let second = state(LightState::Breath(Breath {
        effect: Effect::Breath,
        period_ms: 1_000,
        hue_period_ms: 3_000,
        hue_span: 80,
        min_brightness: 4,
        max_brightness: 40,
        saturation: 120,
        hue: 200,
        group: [200, 250, 30, 0, 0, 0, 0],
        group_len: 3,
    }));
    let seen = collect(&mut ctl, &second);
    assert_eq!(seen.len(), 3, "the frame rides along with the light diff");
    assert!(matches!(
        seen[0],
        Seen::Frame(ref t) if *t == frame_for(second.lights[0])
    ));
    assert!(matches!(
        seen[1],
        Seen::Surface {
            instance: 0,
            light: LightAppearance::Breathing(_),
        }
    ));
    assert!(matches!(
        seen[2],
        Seen::Surface {
            instance: 1,
            light: LightAppearance::Breathing(_),
        }
    ));
}

#[test]
fn current_reports_last_synced_appearance_per_topic() {
    let mut ctl = Differ::new();
    assert_eq!(ctl.latest(Topic::Surface(0)), None, "nothing synced yet");
    let plain = state(LightState::Solid {
        hue: 0,
        saturation: 255,
        brightness: 255,
    });
    collect(&mut ctl, &plain);
    assert_eq!(
        ctl.latest(Topic::Surface(0)),
        Some(Appearance::Surface {
            instance: 0,
            light: LightAppearance::Color(hsv_to_rgb(0, 255, 255))
        })
    );
    let two = DeviceState {
        lights: [
            LightState::Off,
            LightState::Solid {
                hue: 0,
                saturation: 255,
                brightness: 200,
            },
        ],
        ..DeviceState::default()
    };
    collect(&mut ctl, &two);
    assert_eq!(
        ctl.latest(Topic::Surface(0)),
        Some(Appearance::Surface {
            instance: 0,
            light: LightAppearance::Off
        })
    );
    assert_eq!(
        ctl.latest(Topic::Surface(1)),
        Some(Appearance::Surface {
            instance: 1,
            light: LightAppearance::Color(Rgb(200, 0, 0))
        })
    );
    assert!(matches!(
        ctl.latest(Topic::Frame),
        Some(Appearance::Frame(_))
    ));
    assert_eq!(
        ctl.latest(Topic::Demand),
        Some(Appearance::Demand(Mode::Continuous))
    );
    assert_eq!(
        ctl.latest(Topic::Surface(9)),
        Some(Appearance::Surface {
            instance: 9,
            light: LightAppearance::Color(Rgb(200, 0, 0))
        })
    );
}

#[test]
fn diff_carries_the_frame_before_surfaces_in_wiring_order() {
    let mut ctl = Differ::new();
    let two = DeviceState {
        lights: [
            LightState::Off,
            LightState::Solid {
                hue: 0,
                saturation: 255,
                brightness: 255,
            },
        ],
        ..DeviceState::default()
    };
    let seen = collect(&mut ctl, &two);
    assert_eq!(
        seen,
        vec![
            Seen::Demand(Mode::Continuous),
            Seen::Display(Default::default()),
            Seen::Frame(frame_snapshot(
                &two,
                &PageSnapshot::default(),
                &EffectiveDemand::default()
            )),
            Seen::Surface {
                instance: 0,
                light: LightAppearance::Off,
            },
            Seen::Surface {
                instance: 1,
                light: LightAppearance::Color(hsv_to_rgb(0, 255, 255)),
            },
        ]
    );
    let Seen::Frame(d) = &seen[2] else {
        panic!("first diff must carry the frame");
    };
    assert_eq!(d.lights.len(), MAX_LIGHTS);
    assert_eq!(d.lights[0].mode, 0);
    assert_eq!(d.lights[1].mode, 2);
    let mut ctl = Differ::new();
    collect(&mut ctl, &DeviceState::default());
    let changed = DeviceState {
        lights: [
            LightState::Solid {
                hue: 0,
                saturation: 255,
                brightness: 255,
            },
            LightState::boot(),
        ],
        ..DeviceState::default()
    };
    assert_eq!(
        collect(&mut ctl, &changed),
        vec![
            Seen::Frame(frame_snapshot(
                &changed,
                &PageSnapshot::default(),
                &EffectiveDemand::default()
            )),
            Seen::Surface {
                instance: 0,
                light: LightAppearance::Color(hsv_to_rgb(0, 255, 255)),
            },
        ],
        "only the moved surface and the frame it carries are emitted"
    );
}

#[test]
fn frame_change_emits_both_fields_before_light() {
    let mut ctl = Differ::new();
    collect(&mut ctl, &state(LightState::boot()));
    let mut changed = state(LightState::Off);
    changed.touch.view.tap_count = 7;
    changed.touch.view.press_count = 9;
    changed.touch.view.long_press_count = 1;
    changed.touch.view.held_ms = 590;
    let mut expected = frame_for(LightState::Off);
    expected.touch.taps = 7;
    expected.touch.presses = 9;
    expected.touch.long_presses = 1;
    expected.touch.held_ms = 590;
    let seen = collect(&mut ctl, &changed);
    assert_eq!(
        seen,
        vec![
            Seen::Frame(expected),
            Seen::Surface {
                instance: 0,
                light: LightAppearance::Off
            },
            Seen::Surface {
                instance: 1,
                light: LightAppearance::Off
            },
        ]
    );
}

#[test]
fn frame_diff_only_sets_the_shifted_field() {
    let mut ctl = Differ::new();
    collect(&mut ctl, &state(LightState::Off));
    let mut ghost = state(LightState::Off);
    ghost.touch.view.ghost_count = 3;
    let mut expected = frame_for(LightState::Off);
    expected.touch.ghost = 3;
    assert_eq!(collect(&mut ctl, &ghost), vec![Seen::Frame(expected)]);
    let mut ctl = Differ::new();
    collect(&mut ctl, &state(LightState::Off));
    let mut presses = state(LightState::Off);
    presses.touch.view.press_count = 1;
    let mut expected = frame_for(LightState::Off);
    expected.touch.presses = 1;
    assert_eq!(collect(&mut ctl, &presses), vec![Seen::Frame(expected)]);
}
