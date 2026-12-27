// The Lighting service and its shared page declaration.
#[cfg(feature = "projection")]
pub use iot_ui_core::shared::pages::lighting::page::LightingPage;
#[cfg(all(test, feature = "localpage"))]
mod tests;
// The lighting service: glow scope, pattern, envelope and the panel backlight.

use crate::shared::intent::{BusinessIntent, LightingControl, LightingIntent};
use crate::shared::model::{
    Command, DeviceState, Effects, GlassBreath, GlowPattern, GlowScope, trough,
};

const PERIOD_STEP_MS: u16 = 45;

use super::Service;

/// One absolute or stepped lighting write; gesture state lives on the page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LightingService;

impl Service for LightingService {
    fn apply(
        &mut self,
        intent: &BusinessIntent,
        state: &mut DeviceState,
    ) -> (Option<Command>, Effects) {
        let BusinessIntent::Lighting(intent) = intent else {
            return (None, Effects::NONE);
        };
        match *intent {
            LightingIntent::Slide { control, pct } | LightingIntent::Tap { control, pct } => {
                set(control, pct, state);
            }
            LightingIntent::Configure(config) => {
                state.glow.scope = config.scope;
                state.glow.breath.pattern = config.pattern;
                state.glow.breath.period_ms = config.period_ms;
                state.glow.breath.hue = config.hue;
                state.glow.breath.saturation =
                    config.saturation.unwrap_or(state.glow.breath.saturation);
                state.glow.breath.max_value = config.peak;
                state.glow.breath.min_value = trough(config.peak);
            }
            // A gesture's press and release only move the page's grip.
            LightingIntent::Press { .. } | LightingIntent::LetGo => {}
        }
        (None, Effects::NONE)
    }
}

pub(crate) fn set(control: LightingControl, pct: u8, state: &mut DeviceState) {
    match control {
        LightingControl::Off => state.glow.scope = GlowScope::Off,
        LightingControl::Page => state.glow.scope = GlowScope::Page,
        LightingControl::All => state.glow.scope = GlowScope::Everywhere,
        LightingControl::PatternBreath => state.glow.breath.pattern = GlowPattern::Breath,
        LightingControl::PatternSteady => state.glow.breath.pattern = GlowPattern::Steady,
        LightingControl::PatternCycle => state.glow.breath.pattern = GlowPattern::Cycle,
        LightingControl::PatternAurora => state.glow.breath.pattern = GlowPattern::Aurora,
        LightingControl::PatternCandle => state.glow.breath.pattern = GlowPattern::Candle,
        LightingControl::PatternPulse => state.glow.breath.pattern = GlowPattern::Pulse,
        LightingControl::PatternHeartbeat => {
            state.glow.breath.pattern = GlowPattern::Heartbeat;
        }
        LightingControl::PatternLightning => {
            state.glow.breath.pattern = GlowPattern::Lightning;
        }
        LightingControl::PatternSparkle => state.glow.breath.pattern = GlowPattern::Sparkle,
        LightingControl::PatternStrobe => state.glow.breath.pattern = GlowPattern::Strobe,
        LightingControl::PatternPolice => state.glow.breath.pattern = GlowPattern::Police,
        LightingControl::PatternSos => state.glow.breath.pattern = GlowPattern::Sos,
        LightingControl::Period
        | LightingControl::Hue
        | LightingControl::Saturation
        | LightingControl::Peak
        | LightingControl::Backlight => {
            // A steady glow has no envelope, so the period keeps its value for the next mode.
            if control == LightingControl::Period
                && state.glow.breath.pattern == GlowPattern::Steady
            {
                return;
            }
            match control {
                LightingControl::Period => state.glow.breath.period_ms = period_at(pct),
                LightingControl::Hue => state.glow.breath.hue = hue_at(pct),
                LightingControl::Saturation => state.glow.breath.saturation = saturation_at(pct),
                LightingControl::Peak => {
                    state.glow.breath.max_value = peak_at(pct);
                    state.glow.breath.min_value = trough(state.glow.breath.max_value);
                }
                LightingControl::Backlight => state.backlight.set_pct(pct),
                _ => {}
            }
        }
    }
}

pub(super) fn period_at(pct: u8) -> u16 {
    GlassBreath::FASTEST_MS + u16::from(pct) * PERIOD_STEP_MS
}

fn hue_at(pct: u8) -> u8 {
    (u16::from(pct) * 255 / 100) as u8
}

fn saturation_at(pct: u8) -> u8 {
    (u16::from(pct) * 255 / 100) as u8
}

fn peak_at(pct: u8) -> u8 {
    (u16::from(pct) * 255 / 100) as u8
}
