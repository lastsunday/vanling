use iot_core::light::{Effect, GROUP_CAPACITY, Rgb};

use super::breath::Breath;

/// The solid-mode palette, in the order a step walks it.
pub const PALETTE: [Rgb; 7] = [
    Rgb(255, 64, 48),
    Rgb(255, 160, 48),
    Rgb(255, 224, 64),
    Rgb(80, 200, 96),
    Rgb(32, 200, 220),
    Rgb(72, 128, 255),
    Rgb(190, 96, 255),
];

/// The time-based effects a single click walks, in the order the page lists them.
pub const EFFECTS: [Effect; 12] = [
    Effect::Steady,
    Effect::Breath,
    Effect::Cycle,
    Effect::Aurora,
    Effect::Candle,
    Effect::Pulse,
    Effect::Heartbeat,
    Effect::Lightning,
    Effect::Sparkle,
    Effect::Strobe,
    Effect::Police,
    Effect::Sos,
];

/// The breathing periods a step walks, in milliseconds.
pub(super) const BREATH_PERIODS_MS: [u32; 10] =
    [125, 250, 375, 500, 750, 1_000, 2_000, 3_000, 5_000, 8_000];

/// The brightness ladder a step walks: 30% up to full, so the first press is never blinding.
pub(super) const BRIGHTNESS_STEPS: [u8; 5] = [77, 128, 179, 230, 255];

/// The dimmest a breathing envelope goes, as a share of its peak.
pub const PEAK_FLOOR: u8 = 32;

pub const fn trough(peak: u8) -> u8 {
    (peak as u16 * PEAK_FLOOR as u16 / 255) as u8
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorGroup {
    pub hue_span: u8,
    pub group: [u8; GROUP_CAPACITY],
    pub group_len: u8,
}

impl ColorGroup {
    pub fn into_breath(self, base: Breath) -> Breath {
        Breath {
            hue_span: self.hue_span,
            group: self.group,
            group_len: self.group_len,
            ..base
        }
    }
}

/// The hue groups a colour step walks, head first: sunset, rainbow, one hue sweep, and static.
pub const COLOR_GROUPS: [ColorGroup; 4] = [
    ColorGroup {
        hue_span: 255,
        group: [16, 32, 3, 0, 0, 0, 0],
        group_len: 3,
    },
    ColorGroup {
        hue_span: 255,
        group: [0, 21, 43, 85, 128, 170, 213],
        group_len: 7,
    },
    ColorGroup {
        hue_span: 255,
        group: [28, 0, 0, 0, 0, 0, 0],
        group_len: 1,
    },
    ColorGroup {
        hue_span: 255,
        group: [0, 0, 0, 0, 0, 0, 0],
        group_len: 0,
    },
];

/// The next ladder stop above or below `current`, wrapping at both ends.
pub(super) fn brightness_step(current: u8, up: bool) -> u8 {
    if up {
        BRIGHTNESS_STEPS
            .iter()
            .copied()
            .find(|&step| step > current)
            .unwrap_or(BRIGHTNESS_STEPS[0])
    } else {
        BRIGHTNESS_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&step| step < current)
            .unwrap_or(BRIGHTNESS_STEPS[BRIGHTNESS_STEPS.len() - 1])
    }
}

pub(super) fn table_step<T: Copy + PartialEq>(table: &[T], current: T, dir: isize) -> T {
    let idx = table.iter().position(|&v| v == current).unwrap_or(0);
    let len = table.len() as isize;
    table[((idx as isize + dir).rem_euclid(len)) as usize]
}

pub(super) fn color_group_idx(breath: &Breath) -> usize {
    COLOR_GROUPS
        .iter()
        .position(|c| c.group == breath.group && c.group_len == breath.group_len)
        .unwrap_or(0)
}

pub(super) fn color_group_step(breath: &Breath, forward: bool) -> ColorGroup {
    let idx = color_group_idx(breath);
    let len = COLOR_GROUPS.len();
    COLOR_GROUPS[if forward {
        (idx + 1) % len
    } else {
        (idx + len - 1) % len
    }]
}
