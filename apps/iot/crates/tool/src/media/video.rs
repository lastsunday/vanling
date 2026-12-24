use super::LANE_VIDEO_IN;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

/// What the browser camera sends: a 320x240 JPEG at quality 60. Geometry comes from the
/// firmware so the tool cannot drift from it.
pub(super) const UPLINK_WIDTH: usize = iot_core::drivers::media::REMOTE_WIDTH;
pub(super) const UPLINK_HEIGHT: usize = iot_core::drivers::media::REMOTE_HEIGHT;
const UPLINK_QUALITY: u8 = 60;

pub(super) struct Stats {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) colour: f64,
    pub(super) seam: f64,
    /// Mean brightness of the frame, `0..=255`.
    pub(super) luma: f64,
    /// Share of neighbouring pixels whose colour steps where their brightness does not.
    pub(super) chroma_over: f64,
}

/// A chroma step the encoder did not produce, over a brightness step it did not either.
const FLOOR: f64 = 8.0;

pub(super) fn decode(width: usize, height: usize, jpeg: &[u8]) -> Result<Stats, String> {
    let mut decoder = JpegDecoder::new(ZCursor::new(jpeg));
    let pixels = decoder
        .decode()
        .map_err(|error| format!("a camera frame did not decode: {error:?}"))?;
    let info = decoder.info().ok_or("the frame carried no header")?;
    if usize::from(info.width) != width || usize::from(info.height) != height {
        return Err(format!(
            "the header says {width}x{height} but the picture is {}x{}",
            info.width, info.height
        ));
    }
    let luma = |x: usize, y: usize| -> i32 {
        let at = (y * width + x) * 3;
        (i32::from(pixels[at]) * 77
            + i32::from(pixels[at + 1]) * 150
            + i32::from(pixels[at + 2]) * 29)
            >> 8
    };
    let mut colour = 0f64;
    let mut brightness = 0f64;
    for pixel in pixels.as_chunks::<3>().0 {
        let high = pixel[0].max(pixel[1]).max(pixel[2]);
        let low = pixel[0].min(pixel[1]).min(pixel[2]);
        colour += f64::from(high - low);
        brightness += f64::from(
            (u32::from(pixel[0]) * 77 + u32::from(pixel[1]) * 150 + u32::from(pixel[2]) * 29) >> 8,
        );
    }
    colour /= (width * height) as f64;
    brightness /= (width * height) as f64;
    // A block seam is a step at the 8-pixel grid the DCT works on that is larger than the steps
    // inside a block. A whole picture of such steps is what "colour blocks" looks like.
    let mut boundary = 0f64;
    let mut boundary_count = 0f64;
    let mut inside = 0f64;
    let mut inside_count = 0f64;
    for y in 0..height {
        for x in 1..width {
            let delta = f64::from((luma(x, y) - luma(x - 1, y)).abs());
            if x % 8 == 0 {
                boundary += delta;
                boundary_count += 1.0;
            } else {
                inside += delta;
                inside_count += 1.0;
            }
        }
    }
    let seam = (boundary / boundary_count.max(1.0)) / (inside / inside_count.max(1.0)).max(0.5);
    Ok(Stats {
        width,
        height,
        colour,
        seam,
        luma: brightness,
        chroma_over: chroma_over_brightness(&pixels, width, height),
    })
}

/// Share of neighbouring pixels whose colour steps where their brightness does not. A byte swap mixes
/// the halves of two samples, so the hue moves between pixels the picture holds flat; a real image moves
/// its chroma where its brightness does. `[实测]` swapped: 9.5–13.7% of pairs, correct: 0.0%.
pub(super) fn chroma_over_brightness(pixels: &[u8], width: usize, height: usize) -> f64 {
    let (mut over, mut pairs) = (0usize, 0usize);
    let luma = |p: usize| {
        0.299 * f64::from(pixels[p])
            + 0.587 * f64::from(pixels[p + 1])
            + 0.114 * f64::from(pixels[p + 2])
    };
    for y in 0..height {
        for x in 1..width {
            let at = (y * width + x) * 3;
            let back = at - 3;
            let colour_step =
                ((f64::from(pixels[at]) - luma(at)) - (f64::from(pixels[back]) - luma(back))).abs()
                    + ((f64::from(pixels[at + 2]) - luma(at))
                        - (f64::from(pixels[back + 2]) - luma(back)))
                    .abs();
            if colour_step > FLOOR && (luma(at) - luma(back)).abs() < FLOOR {
                over += 1;
            }
            pairs += 1;
        }
    }
    over as f64 / pairs.max(1) as f64
}

/// A moving bar over a colour ramp: a still scene cannot prove that a stale frame is not what
/// the device is showing.
pub(super) fn remote_frame(index: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; UPLINK_WIDTH * UPLINK_HEIGHT * 2];
    let bar = index % UPLINK_WIDTH;
    for y in 0..UPLINK_HEIGHT {
        for x in 0..UPLINK_WIDTH {
            let near = x.abs_diff(bar) < 8;
            let red = if near {
                0x1f
            } else {
                ((x * 31) / UPLINK_WIDTH) as u16
            };
            let green = ((y * 63) / UPLINK_HEIGHT) as u16;
            let blue = if near { 0x1f } else { 0x08 };
            let pixel = (red << 11) | (green << 5) | blue;
            let at = (y * UPLINK_WIDTH + x) * 2;
            pixels[at..at + 2].copy_from_slice(&pixel.to_be_bytes());
        }
    }
    let mut jpeg = vec![0u8; 64 * 1_024];
    let len = iot_core::drivers::media::encode_jpeg565(
        &pixels,
        UPLINK_WIDTH,
        UPLINK_HEIGHT,
        1,
        UPLINK_QUALITY,
        &mut jpeg,
    )
    .expect("the synthetic frame fits the encode buffer");
    let mut packet = Vec::with_capacity(5 + len);
    packet.push(LANE_VIDEO_IN);
    packet.extend_from_slice(&(UPLINK_WIDTH as u16).to_be_bytes());
    packet.extend_from_slice(&(UPLINK_HEIGHT as u16).to_be_bytes());
    packet.extend_from_slice(&jpeg[..len]);
    packet
}
