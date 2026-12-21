use super::actions::{lit, tone};
use super::tables::{
    BREATH_PERIODS_MS, BRIGHTNESS_STEPS, brightness_step, color_group_idx, color_group_step,
    table_step,
};
use super::*;
use crate::shared::intent::LightAction;
use iot_core::light::{Effect, GROUP_CAPACITY, Rgb, hsv_to_rgb};

const BREATH: LightState = LightState::boot();

const EVERY_ACTION: [LightAction; 8] = [
    LightAction::Cycle,
    LightAction::NextColor { forward: true },
    LightAction::NextColor { forward: false },
    LightAction::Step,
    LightAction::Brightness { up: true },
    LightAction::Brightness { up: false },
    LightAction::NextEffect,
    LightAction::TogglePower,
];

fn breathe() -> Breath {
    let LightState::Breath(breath) = BREATH else {
        unreachable!();
    };
    breath
}

fn solid(brightness: u8) -> LightState {
    LightState::solid_rgb(PALETTE[0], brightness)
}

#[test]
fn cycle_walks_off_breath_solid_and_back() {
    let breathing = LightState::Off
        .apply(LightAction::Cycle)
        .expect("off cycles on");
    assert!(matches!(breathing, LightState::Breath(_)));
    let lit = breathing
        .apply(LightAction::Cycle)
        .expect("breath cycles to solid");
    assert_eq!(lit, solid(LightState::SOLID_DEFAULT_BRIGHTNESS));
    assert_eq!(lit.apply(LightAction::Cycle), Some(LightState::Off));
}

#[test]
fn next_color_walks_the_group_in_breath_and_the_palette_in_solid() {
    let breath = breathe();
    assert_eq!(
        color_group_idx(&breath),
        1,
        "the boot group is the seven-colour walk"
    );
    assert_eq!(
        BREATH.apply(LightAction::NextColor { forward: true }),
        Some(LightState::Breath(COLOR_GROUPS[2].into_breath(breath)))
    );
    assert_eq!(
        BREATH.apply(LightAction::NextColor { forward: false }),
        Some(LightState::Breath(COLOR_GROUPS[0].into_breath(breath)))
    );
    assert_eq!(
        solid(140).apply(LightAction::NextColor { forward: true }),
        Some(LightState::solid_rgb(PALETTE[1], 140))
    );
    assert_eq!(
        solid(60).apply(LightAction::NextColor { forward: false }),
        Some(LightState::solid_rgb(*PALETTE.last().unwrap(), 60))
    );
}

#[test]
fn step_walks_the_period_in_breath_and_the_ladder_in_solid() {
    let mut state = LightState::Breath(Breath {
        period_ms: BREATH_PERIODS_MS[0],
        ..breathe()
    });
    for i in 0..BREATH_PERIODS_MS.len() {
        let next = state
            .apply(LightAction::Step)
            .expect("a breath has a period");
        let LightState::Breath(next) = next else {
            panic!("step must stay in breathing");
        };
        assert_eq!(
            next.period_ms,
            BREATH_PERIODS_MS[(i + 1) % BREATH_PERIODS_MS.len()],
            "step {i}: wrong period reached"
        );
        state = LightState::Breath(next);
    }
    assert_eq!(solid(140).apply(LightAction::Step), Some(solid(179)));
    assert_eq!(solid(255).apply(LightAction::Step), Some(solid(77)));
}

#[test]
fn brightness_walks_the_ladder_and_keeps_the_envelope_ratio() {
    let up = BREATH
        .apply(LightAction::Brightness { up: true })
        .expect("a breath has a peak");
    assert_eq!(
        up,
        LightState::Breath(Breath {
            min_brightness: trough(128),
            max_brightness: 128,
            ..breathe()
        })
    );
    let down = BREATH
        .apply(LightAction::Brightness { up: false })
        .expect("a breath has a peak");
    assert_eq!(
        down,
        LightState::Breath(Breath {
            min_brightness: trough(255),
            max_brightness: 255,
            ..breathe()
        }),
        "the lowest stop wraps to the brightest"
    );
    assert_eq!(
        solid(140).apply(LightAction::Brightness { up: true }),
        Some(solid(179))
    );
    assert_eq!(
        solid(140).apply(LightAction::Brightness { up: false }),
        Some(solid(128))
    );
    assert_eq!(
        solid(77).apply(LightAction::Brightness { up: false }),
        Some(solid(255))
    );
    assert_eq!(
        solid(255).apply(LightAction::Brightness { up: true }),
        Some(LightState::Off),
        "the dial's dark stop is past full"
    );
    assert_eq!(
        LightState::Off.apply(LightAction::Brightness { up: true }),
        Some(lit()),
        "a dark lamp answers the dial by lighting at its foot"
    );
    assert_eq!(
        LightState::Off.apply(LightAction::Brightness { up: false }),
        None
    );
}

#[test]
fn the_ladder_wraps_at_both_ends_and_clicks_off_past_full() {
    assert_eq!(brightness_step(BRIGHTNESS_STEPS[0], false), 255);
    let mut state = BREATH;
    for _ in 0..BRIGHTNESS_STEPS.len() - 1 {
        state = state
            .apply(LightAction::Brightness { up: true })
            .expect("the dial climbs");
    }
    assert_eq!(
        state,
        LightState::Breath(Breath {
            min_brightness: trough(255),
            max_brightness: 255,
            ..breathe()
        })
    );
    assert_eq!(
        state.apply(LightAction::Brightness { up: true }),
        Some(LightState::Off)
    );
    for step in BRIGHTNESS_STEPS {
        assert!(trough(step) < step, "the trough stays below the peak");
    }
}

#[test]
fn off_answers_only_the_actions_that_can_light_it() {
    for action in EVERY_ACTION {
        let lights_it = matches!(
            action,
            LightAction::Cycle
                | LightAction::NextEffect
                | LightAction::TogglePower
                | LightAction::Brightness { up: true }
        );
        assert_eq!(LightState::Off.can(action), lights_it, "{action:?}");
    }
}

#[test]
fn every_effect_carries_its_own_tone() {
    let base = breathe();
    let peak = base.max_brightness;
    let tone_of = |effect| {
        let breath = tone(effect, base);
        (breath.hue, breath.saturation, breath.group_len)
    };
    assert_eq!(tone_of(Effect::Candle), (28, 200, 0));
    assert_eq!(tone_of(Effect::Pulse), (128, 255, 0));
    assert_eq!(tone_of(Effect::Heartbeat), (0, 255, 0));
    for effect in [Effect::Lightning, Effect::Sparkle, Effect::Strobe] {
        assert_eq!(tone_of(effect), (190, 40, 0), "{effect:?}");
    }
    assert_eq!(tone_of(Effect::Sos), (190, 0, 0), "SOS is white");
    let police = tone(Effect::Police, base);
    assert_eq!(police.group_len, 2);
    assert_eq!(
        police.sample(0).color,
        hsv_to_rgb(0, 255, peak),
        "the police starts red"
    );
    assert_eq!(
        police.sample(base.period_ms / 2).color,
        hsv_to_rgb(170, 255, peak),
        "and flips to blue"
    );
    for effect in [Effect::Steady, Effect::Breath, Effect::Aurora] {
        let breath = tone(effect, base);
        assert_eq!(breath.group, LightState::DEFAULT_GROUP, "{effect:?}");
        assert_eq!(breath.group_len, LightState::DEFAULT_GROUP_LEN);
    }
}

#[test]
fn next_effect_walks_the_list_and_stops_at_off() {
    let mut state = lit();
    for (i, effect) in EFFECTS.iter().enumerate().skip(1) {
        state = state
            .apply(LightAction::NextEffect)
            .expect("a breath turns");
        let LightState::Breath(breath) = state else {
            panic!("next effect stays in breathing");
        };
        assert_eq!(breath.effect, *effect, "step {i}");
    }
    assert_eq!(
        state.apply(LightAction::NextEffect),
        Some(LightState::Off),
        "the list's end is the off stop"
    );
    assert_eq!(
        LightState::Off.apply(LightAction::NextEffect),
        Some(lit()),
        "a press turns it back on at the head"
    );
    assert_eq!(
        solid(140).apply(LightAction::NextEffect),
        Some(LightState::boot()),
        "a solid lamp enters the default breath"
    );
    assert_eq!(lit().apply(LightAction::TogglePower), Some(LightState::Off));
    assert_eq!(
        LightState::Off.apply(LightAction::TogglePower),
        Some(LightState::boot())
    );
}

#[test]
fn an_absolute_setting_lands_on_the_named_mode() {
    use crate::shared::intent::{LightConfig, LightMode};
    let config = |mode, brightness, hue, saturation, period_ms, effect| LightConfig {
        mode,
        brightness,
        hue,
        saturation,
        period_ms,
        effect,
    };
    assert_eq!(
        LightState::Off.configure(config(
            LightMode::Solid,
            120,
            85,
            None,
            1_000,
            Effect::Steady
        )),
        LightState::Solid {
            hue: 85,
            saturation: 255,
            brightness: 120,
        },
        "a solid setting takes the hue at full saturation"
    );
    assert_eq!(
        LightState::Off.configure(config(
            LightMode::Solid,
            200,
            85,
            Some(0),
            1_000,
            Effect::Steady
        )),
        LightState::Solid {
            hue: 85,
            saturation: 0,
            brightness: 200,
        },
        "zero saturation keeps the hue and paints white"
    );
    assert_eq!(
        LightState::Off.configure(config(
            LightMode::Solid,
            0,
            85,
            Some(255),
            1_000,
            Effect::Steady
        )),
        LightState::Solid {
            hue: 85,
            saturation: 255,
            brightness: 0,
        },
        "zero brightness is black without losing the hue"
    );
    let LightState::Breath(breath) = LightState::Off.configure(config(
        LightMode::Breath,
        200,
        28,
        None,
        2_400,
        Effect::Candle,
    )) else {
        panic!("a breath setting is a breath");
    };
    assert_eq!(breath.effect, Effect::Candle);
    assert_eq!(breath.period_ms, 2_400);
    assert_eq!(breath.hue, 28);
    assert_eq!(breath.max_brightness, 200);
    assert_eq!(breath.min_brightness, trough(200));
    assert_eq!(breath.saturation, 200, "candle keeps its own saturation");
    assert_eq!(breath.group_len, 0, "the page owns one hue");
    assert_eq!(
        LightState::boot().configure(config(LightMode::Off, 200, 0, None, 1_000, Effect::Sos)),
        LightState::Off
    );
    let LightState::Breath(colored) = LightState::Off.configure(config(
        LightMode::Breath,
        200,
        28,
        Some(0),
        2_400,
        Effect::Steady,
    )) else {
        panic!("a breath setting is a breath");
    };
    assert_eq!(colored.saturation, 0, "an explicit saturation wins");
    assert_eq!(
        colored.sample(0).color,
        hsv_to_rgb(28, 0, 200),
        "zero saturation paints white at the peak"
    );
}

#[test]
fn a_step_falls_back_to_head_when_current_is_not_in_the_table() {
    assert_eq!(
        table_step(&BREATH_PERIODS_MS, 9999, 1),
        BREATH_PERIODS_MS[1]
    );
    assert_eq!(table_step(&PALETTE, Rgb(0, 0, 0), 1), PALETTE[1]);
    assert_eq!(
        brightness_step(7, true),
        BRIGHTNESS_STEPS[0],
        "a peak below the ladder starts at its head"
    );
    let unknown = Breath {
        group: [200, 250, 30, 0, 0, 0, 0],
        group_len: 3,
        ..breathe()
    };
    assert_eq!(color_group_step(&unknown, true), COLOR_GROUPS[1]);
}

#[test]
fn retreat_and_step_wrap_backwards() {
    let last = *PALETTE.last().unwrap();
    assert_eq!(table_step(&PALETTE, PALETTE[0], -1), last);
    assert_eq!(table_step(&PALETTE, last, 1), PALETTE[0]);
}

#[test]
fn the_seven_color_preset_uses_every_hue_slot() {
    let expected: [u8; GROUP_CAPACITY] = [0, 21, 43, 85, 128, 170, 213];
    let rainbow = COLOR_GROUPS[1];
    assert_eq!(rainbow.group_len, expected.len() as u8);
    assert_eq!(rainbow.group, expected);
}
