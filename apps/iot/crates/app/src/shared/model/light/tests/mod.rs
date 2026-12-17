use super::notice::{FLASHES, JOINED_FLASH_MS, OFFLINE_FLASH_MS, REFUSED_FLASH_MS};
use super::*;
use iot_core::drivers::network::NetworkError;
use iot_core::light::{Effect, Rgb};

#[test]
fn a_glass_breath_rides_its_own_envelope_and_holds_one_hue() {
    for breath in [GlassBreath::CALM, GlassBreath::ALERT] {
        let period = u32::from(breath.period_ms);
        assert_eq!(breath.at(0).phase, 0, "the period starts at the trough");
        assert_eq!(breath.at(period / 2).phase, 255, "and peaks halfway");
        assert_eq!(breath.at(period / 2).color, breath.at(period * 3 / 2).color);
        assert_eq!(
            iot_core::light::brightness_of(breath.at(period / 2).color),
            breath.max_value
        );
    }
}

#[test]
fn a_steady_glow_holds_one_colour_at_the_peak() {
    let mut breath = GlassBreath::CALM;
    breath.pattern = GlowPattern::Steady;
    let first = breath.at(0);
    let later = breath.at(u32::from(breath.period_ms) * 3 / 2);
    assert_eq!(first.color, later.color);
    assert_eq!(
        iot_core::light::brightness_of(first.color),
        breath.max_value
    );
}

#[test]
fn a_cycle_holds_brightness_and_turns_the_hue() {
    let mut breath = GlassBreath::CALM;
    breath.pattern = GlowPattern::Cycle;
    breath.hue = 0;
    let first = breath.at(0);
    let quarter = breath.at(u32::from(breath.period_ms) / 4);
    assert_eq!(
        iot_core::light::brightness_of(first.color),
        breath.max_value
    );
    assert_eq!(
        iot_core::light::brightness_of(quarter.color),
        breath.max_value
    );
    assert_ne!(first.color, quarter.color);
}

#[test]
fn aurora_breathes_while_it_drifts_through_its_waypoints() {
    let mut breath = GlassBreath::CALM;
    breath.pattern = GlowPattern::Aurora;
    let period = u32::from(breath.period_ms);
    assert_eq!(
        breath.at(0).phase,
        0,
        "the breath still starts at the trough"
    );
    assert_eq!(breath.at(period / 2).phase, 255, "and peaks halfway");
    assert_ne!(
        breath.at(0).color,
        breath.at(period).color,
        "one period advances the hue to the next waypoint"
    );
}

#[test]
fn every_pattern_is_deterministic_and_stays_in_its_envelope() {
    for pattern in EFFECTS {
        let mut breath = GlassBreath::CALM;
        breath.pattern = pattern;
        let period = u32::from(breath.period_ms);
        let floor = match pattern {
            GlowPattern::Lightning
            | GlowPattern::Sparkle
            | GlowPattern::Strobe
            | GlowPattern::Sos => 0,
            GlowPattern::Steady | GlowPattern::Cycle | GlowPattern::Police => breath.max_value,
            _ => breath.min_value,
        };
        for t in [0, 13, period / 3, period / 2, period] {
            let first = breath.at(t);
            assert_eq!(first, breath.at(t), "{pattern:?} at {t} is deterministic");
            let value = iot_core::light::brightness_of(first.color);
            assert!(
                value >= floor && value <= breath.max_value,
                "{pattern:?} at {t}: {value} outside {floor}..={}",
                breath.max_value
            );
        }
    }
}

#[test]
fn the_lamp_boots_on_aurora() {
    let LightState::Breath(breath) = LightState::boot() else {
        panic!("boot is breathing");
    };
    assert_eq!(breath.effect, GlowPattern::Aurora);
}

#[test]
fn a_backlight_setting_reaches_dark() {
    let mut backlight = Backlight::default();
    assert_eq!(backlight.level(), 100);
    backlight.set_pct(0);
    assert_eq!(backlight.pct(), 0);
    assert_eq!(backlight.level(), 0);
}

#[test]
fn the_status_modes_differ_in_pace_but_share_the_setup_blue() {
    let states = [LightState::SETUP, LightState::JOINING, LightState::boot()];
    for (index, first) in states.iter().enumerate() {
        for second in &states[index + 1..] {
            assert_ne!(first, second);
        }
    }
    for state in [LightState::SETUP, LightState::JOINING] {
        let LightState::Breath(breath) = state else {
            panic!("{state:?} is not a breath");
        };
        assert_eq!(breath.hue, 170, "{state:?}");
        assert_eq!(breath.hue_span, 0, "{state:?} must hold one hue");
        assert_eq!(breath.group_len, 0, "{state:?} must hold one hue");
        assert!(breath.min_brightness < breath.max_brightness, "{state:?}");
    }
    let LightState::Breath(setup) = LightState::SETUP else {
        unreachable!();
    };
    let LightState::Breath(joining) = LightState::JOINING else {
        unreachable!();
    };
    assert!(joining.period_ms < setup.period_ms);
}

fn flashes(kind: NoticeKind, flash_ms: u32, lit: LightState) {
    let step = flash_ms * 2;
    let dark = Some(LightState::Off);
    assert_eq!(kind.light_at(0), Some(lit));
    assert_eq!(kind.light_at(flash_ms - 1), Some(lit));
    assert_eq!(kind.light_at(flash_ms), dark);
    assert_eq!(kind.light_at(step - 1), dark);
    assert_eq!(kind.light_at(step), Some(lit));
    assert_eq!(kind.light_at((FLASHES - 1) * step), Some(lit));
    assert_eq!(
        kind.light_at((FLASHES - 1) * step + flash_ms - 1),
        Some(lit)
    );
    assert_eq!(kind.light_at((FLASHES - 1) * step + flash_ms), None);
    assert_eq!(kind.light_at(FLASHES * step), None);
}

#[test]
fn a_join_that_worked_is_three_green_flashes_and_then_over() {
    flashes(
        NoticeKind::Joined,
        JOINED_FLASH_MS,
        LightState::Solid {
            color: Rgb(0, 255, 0),
            brightness: 64,
        },
    );
}

#[test]
fn an_offline_link_is_three_amber_flashes_and_then_over() {
    flashes(
        NoticeKind::Offline,
        OFFLINE_FLASH_MS,
        LightState::Solid {
            color: Rgb(255, 155, 0),
            brightness: 96,
        },
    );
}

#[test]
fn a_refusal_is_three_red_flashes_and_then_over() {
    flashes(
        NoticeKind::Refused,
        REFUSED_FLASH_MS,
        LightState::Solid {
            color: Rgb(255, 0, 0),
            brightness: 96,
        },
    );
}

#[test]
fn a_network_that_is_not_there_is_amber_and_a_refusal_is_red() {
    assert_eq!(
        NoticeKind::for_failure(NetworkError::NotFound),
        NoticeKind::Offline
    );
    for kind in [
        NetworkError::Busy,
        NetworkError::InvalidArguments,
        NetworkError::NoMemory,
        NetworkError::Credentials,
        NetworkError::Driver,
    ] {
        assert_eq!(
            NoticeKind::for_failure(kind),
            NoticeKind::Refused,
            "{kind:?}"
        );
    }
}

#[test]
fn the_lamp_line_says_what_the_board_was_handed() {
    let mut line = alloc::string::String::new();
    use core::fmt::Write;
    for (lamp, expected) in [
        (None, "[LAMP] the page's own light"),
        (Some(LightState::Off), "[LAMP] dark"),
        (
            Some(LightState::Solid {
                color: Rgb(1, 2, 3),
                brightness: 42,
            }),
            "[LAMP] solid rgb(1, 2, 3), brightness 42 of 255",
        ),
        (
            Some(LightState::Breath(Breath {
                effect: Effect::Breath,
                period_ms: 1_000,
                hue_period_ms: 0,
                hue_span: 0,
                min_brightness: 10,
                max_brightness: 200,
                saturation: 255,
                hue: 0,
                group: [0; Breath::MAX_GROUP],
                group_len: 1,
            })),
            "[LAMP] breathing over 1000 ms, brightness 10..200",
        ),
    ] {
        line.clear();
        write!(&mut line, "{}", LampLine(lamp)).expect("a string takes every line");
        assert_eq!(line, expected);
    }
}

#[test]
fn a_notice_starts_lit_with_no_start_time() {
    for kind in [NoticeKind::Joined, NoticeKind::Offline, NoticeKind::Refused] {
        let notice = Notice::new(kind);
        assert_eq!(notice.started_ms, None);
        assert_eq!(Some(notice.light), kind.light_at(0));
    }
}
