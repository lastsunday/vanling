//! What one gesture means on the RGB page: the lamp slot and control a finger has, and the
//! absolute light setting its slider or button asks for.

use crate::drivers::input::{GestureEvent, InputEvent};
use crate::ui::Layout;

use crate::light::{Effect, MODE_BREATH, MODE_OFF, MODE_SOLID};
use crate::shared::intent::{BusinessIntent, InputIntent, LightAction, LightConfig, LightMode};
use crate::shared::model::{DeviceState, LightState, MAX_LIGHTS};
use crate::shared::ui::interaction::grip::Grip;
use crate::shared::ui::widgets::slider::pct_at;

use super::page::{LampControl, pattern_of, split_tag, value_at};

/// The press, slide, tap or let-go a gesture asks for; a finger that holds no control asks for
/// nothing and drops the last hold.
pub fn bind(
    op: &InputIntent,
    grip: &mut Grip,
    slid: &mut bool,
    layout: &Layout,
    state: &DeviceState,
) -> Option<BusinessIntent> {
    match op.event {
        InputEvent::Gesture(GestureEvent::Press { id, x, y }) => {
            let raw = layout.at(i32::from(x), i32::from(y))?;
            split_tag(raw)?;
            grip.press(id, raw);
            *slid = false;
            None
        }
        InputEvent::Gesture(GestureEvent::Drag { id, x, .. }) => {
            let raw = grip.held(id)?;
            let (instance, control) = split_tag(raw)?;
            if !control.slider() || !slider_enabled(control, state, instance) {
                return None;
            }
            *slid = true;
            let pct = travel(layout, raw, control, x)?;
            build(instance, control, pct, state)
        }
        InputEvent::Gesture(GestureEvent::Tap { id, x, y, .. }) => {
            let held = grip.held(id);
            grip.clear();
            let was_slid = core::mem::replace(slid, false);
            if was_slid {
                return None;
            }
            let raw = match held {
                Some(raw) => raw,
                None => layout.at(i32::from(x), i32::from(y))?,
            };
            let (instance, control) = split_tag(raw)?;
            if !slider_enabled(control, state, instance) {
                return None;
            }
            let pct = travel(layout, raw, control, x)?;
            build(instance, control, pct, state)
        }
        InputEvent::Gesture(
            GestureEvent::Swipe { .. } | GestureEvent::Ghost | GestureEvent::LongPress { .. },
        ) => {
            if !grip.any() {
                return None;
            }
            grip.clear();
            *slid = false;
            None
        }
        _ => None,
    }
}

fn slider_enabled(control: LampControl, state: &DeviceState, instance: u8) -> bool {
    let index = usize::from(instance);
    if index >= MAX_LIGHTS || !control.slider() {
        return true;
    }
    let light = state.lights[index];
    match control {
        LampControl::Brightness => true,
        LampControl::Hue | LampControl::Saturation => !matches!(light, LightState::Off),
        LampControl::Period => matches!(light, LightState::Breath(_)),
        _ => true,
    }
}

fn travel(layout: &Layout, raw: u16, control: LampControl, x: u16) -> Option<u8> {
    if !control.slider() {
        return Some(0);
    }
    Some(pct_at(layout.rect(raw)?, i32::from(x)))
}

fn build(
    instance: u8,
    control: LampControl,
    pct: u8,
    state: &DeviceState,
) -> Option<BusinessIntent> {
    let index = usize::from(instance);
    if index >= MAX_LIGHTS {
        return None;
    }
    let light = state.lights[index];
    let mut config = config_of(light);
    match control {
        LampControl::Off => config.mode = LightMode::Off,
        LampControl::Solid => {
            config.mode = LightMode::Solid;
            if matches!(light, LightState::Off) {
                config.brightness = LightState::SOLID_DEFAULT_BRIGHTNESS;
                config.hue = 0;
                config.saturation = Some(255);
            }
        }
        LampControl::Breath => {
            config.mode = LightMode::Breath;
            if matches!(light, LightState::Off) {
                config.brightness = LightState::DEFAULT_MAX_BRIGHTNESS;
                config.hue = LightState::DEFAULT_HUE;
                config.saturation = Some(LightState::DEFAULT_SATURATION);
                config.period_ms = LightState::DEFAULT_PERIOD_MS;
                config.effect = Effect::Aurora;
            }
        }
        LampControl::Brightness => {
            config.brightness = value_at(pct);
            if matches!(light, LightState::Off) {
                config.mode = LightMode::Solid;
                config.hue = 0;
                config.saturation = Some(255);
            }
        }
        LampControl::Hue => {
            if matches!(light, LightState::Off) {
                return None;
            }
            config.hue = value_at(pct);
        }
        LampControl::Saturation => {
            if matches!(light, LightState::Off) {
                return None;
            }
            config.saturation = Some(value_at(pct));
        }
        LampControl::Period => {
            if !matches!(light, LightState::Breath(_)) {
                return None;
            }
            config.period_ms = u32::from(crate::shared::model::GlassBreath::FASTEST_MS)
                + u32::from(pct.min(100)) * 45;
        }
        _ => {
            let pattern = pattern_of(control)?;
            if pattern == Effect::Steady {
                config.mode = LightMode::Solid;
            } else {
                config.mode = LightMode::Breath;
                config.effect = pattern;
                if matches!(light, LightState::Off) {
                    config.brightness = LightState::DEFAULT_MAX_BRIGHTNESS;
                    config.hue = LightState::DEFAULT_HUE;
                    config.saturation = Some(LightState::DEFAULT_SATURATION);
                    config.period_ms = LightState::DEFAULT_PERIOD_MS;
                }
            }
        }
    }
    Some(BusinessIntent::Light {
        instance,
        action: LightAction::Configure(config),
    })
}

fn config_of(light: LightState) -> LightConfig {
    match light {
        LightState::Off => LightConfig {
            mode: LightMode::Off,
            brightness: LightState::DEFAULT_MAX_BRIGHTNESS,
            hue: LightState::DEFAULT_HUE,
            saturation: Some(LightState::DEFAULT_SATURATION),
            period_ms: LightState::DEFAULT_PERIOD_MS,
            effect: Effect::Aurora,
        },
        LightState::Solid {
            hue,
            saturation,
            brightness,
        } => LightConfig {
            mode: LightMode::Solid,
            brightness,
            hue,
            saturation: Some(saturation),
            period_ms: LightState::DEFAULT_PERIOD_MS,
            effect: Effect::Breath,
        },
        LightState::Breath(breath) => LightConfig {
            mode: LightMode::Breath,
            brightness: breath.max_brightness,
            hue: if breath.group_len > 0 {
                breath.group[0]
            } else {
                breath.hue
            },
            saturation: Some(breath.saturation),
            period_ms: breath.period_ms,
            effect: breath.effect,
        },
    }
}

const _: () = {
    let _ = MODE_OFF;
    let _ = MODE_SOLID;
    let _ = MODE_BREATH;
};
