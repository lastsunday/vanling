//! Colour values shared by the light driver and the UI rasteriser.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// Convert HSV to RGB (256-step hue, 8-bit saturation/value).
pub fn hsv_to_rgb(hue: u8, saturation: u8, value: u8) -> Rgb {
    let sat = u32::from(saturation);
    let val = u32::from(value);
    let x = u32::from(hue) * 6;
    let region = x / 256;
    let remainder = x % 256;

    let floor = val * (255 - sat) / 255;
    let ascending = val * (255 - sat * (255 - remainder) / 256) / 255;
    let descending = val * (255 - sat * remainder / 256) / 255;

    match region {
        0 => Rgb(val as u8, ascending as u8, floor as u8),
        1 => Rgb(descending as u8, val as u8, floor as u8),
        2 => Rgb(floor as u8, val as u8, ascending as u8),
        3 => Rgb(floor as u8, descending as u8, val as u8),
        4 => Rgb(ascending as u8, floor as u8, val as u8),
        _ => Rgb(val as u8, floor as u8, descending as u8),
    }
}

/// Packs a colour into the panel's big-endian RGB565 word.
pub fn rgb565(color: Rgb) -> u16 {
    let r = color.0 as u16;
    let g = color.1 as u16;
    let b = color.2 as u16;
    ((r & 0xF8) << 8) | ((g & 0xFC) << 3) | (b >> 3)
}

/// Per-channel bitwise inversion of an RGB565 word.
pub fn invert_rgb565(packed: u16) -> u16 {
    let r = (packed >> 11) & 0x1F;
    let g = (packed >> 5) & 0x3F;
    let b = packed & 0x1F;
    ((0x1F - r) << 11) | ((0x3F - g) << 5) | (0x1F - b)
}

/// Hue of an RGB colour on the same 256-step wheel `hsv_to_rgb` consumes.
pub const fn rgb_hue(Rgb(r, g, b): Rgb) -> u8 {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    let max = if r > g {
        if r > b { r } else { b }
    } else if g > b {
        g
    } else {
        b
    };
    let min = if r < g {
        if r < b { r } else { b }
    } else if g < b {
        g
    } else {
        b
    };
    let span = max - min;
    if span == 0 {
        return 0;
    }
    let raw = if max == r {
        if g >= b { g - b } else { g - b + 6 * span }
    } else if max == g {
        b - r + 2 * span
    } else {
        r - g + 4 * span
    };
    let hue = (raw * 256 * 2 + 6 * span) / (12 * span);
    if hue > 255 { 255 } else { hue as u8 }
}
