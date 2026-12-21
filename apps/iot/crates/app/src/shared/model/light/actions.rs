use iot_core::light::{Effect, hsv_to_rgb};

use crate::shared::intent::{LightAction, LightConfig, LightMode};

use super::breath::Breath;
use super::state::LightState;
use super::tables::{
    BREATH_PERIODS_MS, BRIGHTNESS_STEPS, EFFECTS, PALETTE, brightness_step, color_group_step,
    table_step, trough,
};

impl LightState {
    /// Whether this state has anything for the action to move.
    pub(crate) fn can(self, action: LightAction) -> bool {
        self.apply(action).is_some()
    }

    /// The state the action lands on, or `None` when it has nothing to move.
    pub(crate) fn apply(self, action: LightAction) -> Option<Self> {
        match action {
            LightAction::Cycle => Some(cycle_mode(self)),
            LightAction::NextColor { forward } => advance_color(self, forward),
            LightAction::Step => advance_step(self),
            LightAction::Brightness { up } => swipe_brightness(self, up),
            LightAction::NextEffect => advance_effect(self),
            LightAction::TogglePower => Some(toggle_power(self)),
            LightAction::Configure(config) => Some(self.configure(config)),
        }
    }

    /// An absolute setting, used by the page's sliders. `Steady` lands on a solid colour rather
    /// than a flat breath, and a breathing effect keeps its own saturation while the page owns
    /// the hue, pace and peak.
    pub fn configure(self, config: LightConfig) -> Self {
        match config.mode {
            LightMode::Off => Self::Off,
            LightMode::Solid => Self::Solid {
                hue: config.hue,
                saturation: config.saturation.unwrap_or(255),
                brightness: config.brightness,
            },
            LightMode::Breath => {
                let LightState::Breath(base) = Self::boot() else {
                    unreachable!("boot is a breath");
                };
                let saturation = config
                    .saturation
                    .unwrap_or_else(|| tone(config.effect, base).saturation);
                Self::Breath(Breath {
                    effect: config.effect,
                    period_ms: config.period_ms.max(1),
                    hue_period_ms: 0,
                    hue_span: 0,
                    min_brightness: trough(config.brightness),
                    max_brightness: config.brightness,
                    saturation,
                    hue: config.hue,
                    group: [0; Breath::MAX_GROUP],
                    group_len: 0,
                })
            }
        }
    }
}

fn toggle_power(current: LightState) -> LightState {
    match current {
        LightState::Off => LightState::boot(),
        _ => LightState::Off,
    }
}

fn advance_effect(current: LightState) -> Option<LightState> {
    match current {
        // The list's end is the lamp's off stop, so one press can also put it out.
        LightState::Off => Some(lit()),
        LightState::Solid { .. } => Some(LightState::boot()),
        LightState::Breath(breath) if breath.effect == EFFECTS[EFFECTS.len() - 1] => {
            Some(LightState::Off)
        }
        LightState::Breath(breath) => {
            let effect = next_effect(breath.effect);
            Some(LightState::Breath(tone(effect, breath)))
        }
    }
}

/// The lamp's signature tone per effect: each effect reads as itself instead of one ambient
/// hue. Steady, Breath, Aurora and Cycle keep the walking group; the rest name their colour.
pub(super) fn tone(effect: Effect, base: Breath) -> Breath {
    let (hue, saturation, group, group_len) = match effect {
        Effect::Steady | Effect::Breath | Effect::Aurora | Effect::Cycle => (
            LightState::DEFAULT_HUE,
            LightState::DEFAULT_SATURATION,
            LightState::DEFAULT_GROUP,
            LightState::DEFAULT_GROUP_LEN,
        ),
        Effect::Candle => (28, 200, [0; Breath::MAX_GROUP], 0),
        Effect::Pulse => (128, 255, [0; Breath::MAX_GROUP], 0),
        Effect::Heartbeat => (0, 255, [0; Breath::MAX_GROUP], 0),
        Effect::Lightning | Effect::Sparkle | Effect::Strobe => {
            (190, 40, [0; Breath::MAX_GROUP], 0)
        }
        Effect::Sos => (190, 0, [0; Breath::MAX_GROUP], 0),
        Effect::Police => (0, 255, [0, 170, 0, 0, 0, 0, 0], 2),
    };
    Breath {
        effect,
        hue,
        saturation,
        group,
        group_len,
        ..base
    }
}

/// The effect after `effect`, wrapping at the list's end.
pub fn next_effect(effect: Effect) -> Effect {
    let index = EFFECTS.iter().position(|&e| e == effect).unwrap_or(0);
    EFFECTS[(index + 1) % EFFECTS.len()]
}

/// The first effect of the list, over the boot envelope.
pub(super) fn lit() -> LightState {
    let LightState::Breath(breath) = LightState::boot() else {
        unreachable!()
    };
    LightState::Breath(tone(EFFECTS[0], breath))
}

fn cycle_mode(current: LightState) -> LightState {
    match current {
        LightState::Off => LightState::default(),
        LightState::Breath { .. } => {
            LightState::solid_rgb(PALETTE[0], LightState::SOLID_DEFAULT_BRIGHTNESS)
        }
        LightState::Solid { .. } => LightState::Off,
    }
}

fn advance_color(current: LightState, forward: bool) -> Option<LightState> {
    match current {
        LightState::Off => None,
        LightState::Breath(breath) => {
            let next_group = color_group_step(&breath, forward);
            Some(LightState::Breath(next_group.into_breath(breath)))
        }
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => {
            let current = hsv_to_rgb(hue, saturation, 255);
            let next = table_step(&PALETTE, current, if forward { 1 } else { -1 });
            Some(LightState::solid_rgb(next, brightness))
        }
    }
}

fn advance_step(current: LightState) -> Option<LightState> {
    match current {
        LightState::Off => None,
        LightState::Breath(breath) => {
            let next_period = table_step(&BREATH_PERIODS_MS, breath.period_ms, 1);
            Some(LightState::Breath(Breath {
                period_ms: next_period,
                ..breath
            }))
        }
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => {
            let next = brightness_step(brightness, true);
            Some(LightState::Solid {
                hue,
                saturation,
                brightness: next,
            })
        }
    }
}

/// The brightness dial: one step up or down, with the dark stop past full. A dark lamp answers
/// an upward step by lighting at the ladder's foot.
fn swipe_brightness(current: LightState, up: bool) -> Option<LightState> {
    match current {
        LightState::Off => up.then(lit),
        LightState::Breath(breath) => {
            if up && breath.max_brightness >= BRIGHTNESS_STEPS[BRIGHTNESS_STEPS.len() - 1] {
                return Some(LightState::Off);
            }
            let peak = brightness_step(breath.max_brightness, up);
            Some(LightState::Breath(Breath {
                min_brightness: trough(peak),
                max_brightness: peak,
                ..breath
            }))
        }
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => {
            if up && brightness >= BRIGHTNESS_STEPS[BRIGHTNESS_STEPS.len() - 1] {
                return Some(LightState::Off);
            }
            Some(LightState::Solid {
                hue,
                saturation,
                brightness: brightness_step(brightness, up),
            })
        }
    }
}
