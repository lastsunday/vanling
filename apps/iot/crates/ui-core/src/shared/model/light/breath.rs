use crate::light::{Effect, EffectParams, GROUP_CAPACITY, Sample};

use super::GlowPattern;

/// A breathing schedule: brightness envelope plus the hue path it travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breath {
    pub effect: Effect,
    pub period_ms: u32,
    pub hue_period_ms: u32,
    /// Hue sweep width; `0` means a static standalone color.
    pub hue_span: u8,
    /// Trough value of the brightness envelope.
    pub min_brightness: u8,
    pub max_brightness: u8,
    pub saturation: u8,
    /// Base hue the sweep starts from (or holds when `hue_span == 0`).
    pub hue: u8,
    /// Color waypoints on the 256-step hue wheel.
    pub group: [u8; Self::MAX_GROUP],
    pub group_len: u8,
}

impl Breath {
    pub const MAX_GROUP: usize = GROUP_CAPACITY;

    /// The color this breath paints at `elapsed_ms`, and how far into its envelope that is.
    pub fn sample(self, elapsed_ms: u32) -> Sample {
        EffectParams {
            period_ms: self.period_ms,
            hue_period_ms: self.hue_period_ms,
            hue_span: self.hue_span,
            min_brightness: self.min_brightness,
            max_brightness: self.max_brightness,
            saturation: self.saturation,
            hue: self.hue,
            group: self.group,
            group_len: self.group_len,
        }
        .sample(self.effect, elapsed_ms)
    }
}

/// Where a breathing glass may appear: nowhere, only on the lighting page, or on every page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlowScope {
    Off,
    #[default]
    Page,
    Everywhere,
}

/// The glass glow as the device holds it: where it may appear and the breath it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glow {
    pub scope: GlowScope,
    pub breath: GlassBreath,
}

impl Default for Glow {
    fn default() -> Self {
        Self {
            scope: GlowScope::Page,
            breath: GlassBreath::CALM,
        }
    }
}

/// A breath drawn on the glass: the lamp's envelope with its own colour and pace. A page or an
/// alarm raises one; every other page holds the glass still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlassBreath {
    pub period_ms: u16,
    pub hue: u8,
    pub saturation: u8,
    pub min_value: u8,
    pub max_value: u8,
    pub pattern: GlowPattern,
}

impl GlassBreath {
    /// A slow warm glow: the demo's default and a calm ambient cue.
    pub const CALM: Self = Self {
        period_ms: 3_000,
        hue: 28,
        saturation: 160,
        min_value: 32,
        max_value: 255,
        pattern: GlowPattern::Breath,
    };

    /// A fast red pulse for an alarm.
    pub const ALERT: Self = Self {
        period_ms: 800,
        hue: 0,
        saturation: 255,
        min_value: 10,
        max_value: 255,
        pattern: GlowPattern::Breath,
    };

    pub const FASTEST_MS: u16 = 500;
    pub const SLOWEST_MS: u16 = 5_000;

    /// The colour at `now_ms`. `Steady` and `Cycle` hold the peak; `Cycle` walks the hue once
    /// per period; `Aurora` drifts through four waypoints while it breathes. Flashing effects
    /// drop their floor to black so the gaps read as dark.
    pub fn at(self, now_ms: u32) -> Sample {
        let peak = self.max_value;
        let (min, hue_period_ms, group, group_len) = match self.pattern {
            GlowPattern::Steady | GlowPattern::Cycle => (peak, 0, [0; GROUP_CAPACITY], 0),
            GlowPattern::Aurora => (
                self.min_value,
                u32::from(self.period_ms) * 4,
                [0; GROUP_CAPACITY],
                0,
            ),
            GlowPattern::Lightning
            | GlowPattern::Sparkle
            | GlowPattern::Strobe
            | GlowPattern::Sos => (0, 0, [0; GROUP_CAPACITY], 0),
            GlowPattern::Police => (peak, 0, [0, 170, 0, 0, 0, 0, 0], 2),
            GlowPattern::Breath
            | GlowPattern::Candle
            | GlowPattern::Pulse
            | GlowPattern::Heartbeat => (self.min_value, 0, [0; GROUP_CAPACITY], 0),
        };
        EffectParams {
            period_ms: u32::from(self.period_ms),
            hue_period_ms,
            hue_span: 0,
            min_brightness: min,
            max_brightness: peak,
            saturation: self.saturation,
            hue: self.hue,
            group,
            group_len,
        }
        .sample(self.pattern, now_ms)
    }
}

/// The panel backlight as a setting: `pct` is both the slider position and the level the surface
/// is asked for. Zero is dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backlight {
    pub(crate) pct: u8,
}

impl Backlight {
    pub const FULL: Self = Self { pct: 100 };

    pub const fn pct(self) -> u8 {
        self.pct
    }

    pub const fn level(self) -> u8 {
        self.pct
    }

    pub fn set_pct(&mut self, pct: u8) {
        self.pct = pct.min(100);
    }
}

impl Default for Backlight {
    fn default() -> Self {
        Self::FULL
    }
}
