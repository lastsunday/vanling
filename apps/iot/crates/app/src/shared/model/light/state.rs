use iot_core::light::{Effect, Rgb, rgb_hue, rgb_saturation};

use super::breath::Breath;
use super::tables::trough;

/// Light behavior, read by the render loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightState {
    Off,
    Solid {
        hue: u8,
        saturation: u8,
        brightness: u8,
    },
    Breath(Breath),
}

pub struct LampLine(pub Option<LightState>);

impl core::fmt::Display for LampLine {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            None => f.write_str("[LAMP] the page's own light"),
            Some(LightState::Off) => f.write_str("[LAMP] dark"),
            Some(LightState::Solid {
                hue,
                saturation,
                brightness,
            }) => write!(
                f,
                "[LAMP] solid hue {hue}, saturation {saturation}, brightness {brightness} of 255"
            ),
            Some(LightState::Breath(breath)) => write!(
                f,
                "[LAMP] breathing over {} ms, brightness {}..{}",
                breath.period_ms, breath.min_brightness, breath.max_brightness
            ),
        }
    }
}

impl LightState {
    pub const fn solid_rgb(color: Rgb, brightness: u8) -> Self {
        Self::Solid {
            hue: rgb_hue(color),
            saturation: rgb_saturation(color),
            brightness,
        }
    }
    pub const DEFAULT_PERIOD_MS: u32 = 3_000;
    pub const DEFAULT_HUE_PERIOD_MS: u32 = 60_000;
    pub const DEFAULT_HUE_SPAN: u8 = 255;
    pub const DEFAULT_MIN_BRIGHTNESS: u8 = trough(Self::DEFAULT_MAX_BRIGHTNESS);
    pub const DEFAULT_MAX_BRIGHTNESS: u8 = 77;
    pub const DEFAULT_SATURATION: u8 = 200;
    pub const DEFAULT_HUE: u8 = 0;
    /// The walking group: the lamp's default aurora and breath colours.
    pub const DEFAULT_GROUP: [u8; Breath::MAX_GROUP] = [0, 21, 43, 85, 128, 170, 213];
    pub const DEFAULT_GROUP_LEN: u8 = 7;

    /// Full-brightness entry point for solid mode; dimming is a long-press advance from here.
    pub const SOLID_DEFAULT_BRIGHTNESS: u8 = 255;

    /// The panel's dim cap while the display demand is on-change.
    pub const ON_DEMAND_BACKLIGHT_PCT: u8 = 12;

    pub const fn boot() -> Self {
        LightState::Breath(Breath {
            effect: Effect::Aurora,
            period_ms: LightState::DEFAULT_PERIOD_MS,
            hue_period_ms: LightState::DEFAULT_HUE_PERIOD_MS,
            hue_span: LightState::DEFAULT_HUE_SPAN,
            min_brightness: LightState::DEFAULT_MIN_BRIGHTNESS,
            max_brightness: LightState::DEFAULT_MAX_BRIGHTNESS,
            saturation: LightState::DEFAULT_SATURATION,
            hue: LightState::DEFAULT_HUE,
            group: LightState::DEFAULT_GROUP,
            group_len: LightState::DEFAULT_GROUP_LEN,
        })
    }

    /// The setup access point is up, waiting for a phone: a slow blue breath.
    pub const SETUP: Self = Self::Breath(Breath {
        effect: Effect::Breath,
        period_ms: 2_000,
        hue_period_ms: 0,
        hue_span: 0,
        min_brightness: 8,
        max_brightness: 48,
        saturation: 255,
        hue: 170,
        group: [0; Breath::MAX_GROUP],
        group_len: 0,
    });

    /// A credential is in hand and the radio is acting on it: the setup blue, a step quicker.
    pub const JOINING: Self = Self::Breath(Breath {
        effect: Effect::Breath,
        period_ms: 800,
        hue_period_ms: 0,
        hue_span: 0,
        min_brightness: 16,
        max_brightness: 64,
        saturation: 255,
        hue: 170,
        group: [0; Breath::MAX_GROUP],
        group_len: 0,
    });
}

impl Default for LightState {
    fn default() -> Self {
        LightState::boot()
    }
}
