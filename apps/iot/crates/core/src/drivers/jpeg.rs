//! Baseline colour JPEG for the camera lane: three components, the standard Huffman tables and an
//! integer DCT, so the encoder needs no dependency and no floating point. Chroma is sampled 2:1
//! horizontally (4:2:2): colour without a third full-size plane's bytes.

/// The order a block's coefficients travel in: natural index per zigzag position.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// JPEG Annex K's luminance quantisation table.
const LUMA: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

/// Annex K's chrominance table: coarser, because the eye resolves colour detail worse.
const CHROMA: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

const DC_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_VALUES: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const AC_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
const AC_VALUES: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

const CHROMA_DC_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
const CHROMA_DC_VALUES: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const CHROMA_AC_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77];
const CHROMA_AC_VALUES: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0,
    0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
    0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
    0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
    0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda,
    0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

/// The DCT basis, each row scaled by `C(k) / 2`, so two passes scaled by 2^12 and 2^12 give the
/// JPEG coefficients' `1/4 C(u)C(v)` exactly.
const COS: [[i32; 8]; 8] = [
    [1448, 1448, 1448, 1448, 1448, 1448, 1448, 1448],
    [2009, 1703, 1138, 400, -400, -1138, -1703, -2009],
    [1892, 784, -784, -1892, -1892, -784, 784, 1892],
    [1703, -400, -2009, -1138, 1138, 2009, 400, -1703],
    [1448, -1448, -1448, 1448, 1448, -1448, -1448, 1448],
    [1138, -2009, 400, 1703, -1703, -400, 2009, -1138],
    [784, -1892, 1892, -784, -784, 1892, -1892, 784],
    [400, -1138, 1703, -2009, 2009, -1703, 1138, -400],
];

const fn codes(bits: &[u8; 16], values: &[u8]) -> [(u16, u8); 256] {
    let mut table = [(0, 0); 256];
    let mut code = 0u16;
    let mut value = 0usize;
    let mut length = 1usize;
    while length <= 16 {
        let mut left = bits[length - 1] as usize;
        while left > 0 {
            table[values[value] as usize] = (code, length as u8);
            code += 1;
            value += 1;
            left -= 1;
        }
        code <<= 1;
        length += 1;
    }
    table
}

const DC_CODES: [(u16, u8); 256] = codes(&DC_BITS, &DC_VALUES);
const AC_CODES: [(u16, u8); 256] = codes(&AC_BITS, &AC_VALUES);
const CHROMA_DC_CODES: [(u16, u8); 256] = codes(&CHROMA_DC_BITS, &CHROMA_DC_VALUES);
const CHROMA_AC_CODES: [(u16, u8); 256] = codes(&CHROMA_AC_BITS, &CHROMA_AC_VALUES);

/// `base * scale / 100` for every entry, clamped to one byte.
fn quant_table(base: &[u8; 64], quality: u8) -> [u8; 64] {
    let quality = quality.clamp(1, 100) as u32;
    let scale = if quality < 50 {
        5_000 / quality
    } else {
        200 - 2 * quality
    };
    let mut table = [1u8; 64];
    for (slot, base) in table.iter_mut().zip(base) {
        let value = (u32::from(*base) * scale + 50) / 100;
        *slot = value.clamp(1, 255) as u8;
    }
    table
}

fn category(value: i32) -> u8 {
    if value == 0 {
        0
    } else {
        (32 - value.unsigned_abs().leading_zeros()) as u8
    }
}

struct Bits<'a> {
    out: &'a mut [u8],
    at: usize,
}

impl Bits<'_> {
    fn byte(&mut self, value: u8) -> Option<()> {
        if self.at >= self.out.len() {
            return None;
        }
        self.out[self.at] = value;
        self.at += 1;
        Some(())
    }

    fn bytes(&mut self, values: &[u8]) -> Option<()> {
        for &value in values {
            self.byte(value)?;
        }
        Some(())
    }

    fn short(&mut self, value: usize) -> Option<()> {
        self.bytes(&[(value >> 8) as u8, value as u8])
    }
}

/// Writes one block and advances the component's DC predictor.
fn block(
    bits: &mut BitWriter,
    coefficients: &[i32; 64],
    previous: &mut i32,
    dc_codes: &[(u16, u8); 256],
    ac_codes: &[(u16, u8); 256],
) -> Option<()> {
    let difference = coefficients[0] - *previous;
    *previous = coefficients[0];
    let size = category(difference);
    let (code, length) = dc_codes[size as usize];
    bits.put(u32::from(code), length)?;
    bits.value(difference, size)?;
    let mut run = 0usize;
    for &natural in &ZIGZAG[1..] {
        let coefficient = coefficients[natural];
        if coefficient == 0 {
            run += 1;
            continue;
        }
        while run > 15 {
            let (code, length) = ac_codes[0xf0];
            bits.put(u32::from(code), length)?;
            run -= 16;
        }
        let size = category(coefficient);
        let symbol = (run << 4) | usize::from(size);
        let (code, length) = ac_codes[symbol];
        bits.put(u32::from(code), length)?;
        bits.value(coefficient, size)?;
        run = 0;
    }
    if run > 0 {
        let (code, length) = ac_codes[0];
        bits.put(u32::from(code), length)?;
    }
    Some(())
}

struct BitWriter<'a> {
    out: &'a mut [u8],
    at: usize,
    accumulator: u32,
    bits: u8,
}

impl<'a> BitWriter<'a> {
    fn new(out: &'a mut [u8], at: usize) -> Self {
        Self {
            out,
            at,
            accumulator: 0,
            bits: 0,
        }
    }

    fn put(&mut self, value: u32, length: u8) -> Option<()> {
        if length == 0 {
            return Some(());
        }
        self.accumulator = (self.accumulator << length) | (value & ((1u32 << length) - 1));
        self.bits += length;
        while self.bits >= 8 {
            let shift = self.bits - 8;
            let byte = (self.accumulator >> shift) as u8;
            self.bits = shift;
            self.accumulator &= (1u32 << shift) - 1;
            self.emit(byte)?;
        }
        Some(())
    }

    fn emit(&mut self, byte: u8) -> Option<()> {
        if self.at >= self.out.len() {
            return None;
        }
        self.out[self.at] = byte;
        self.at += 1;
        if byte == 0xff {
            if self.at >= self.out.len() {
                return None;
            }
            self.out[self.at] = 0;
            self.at += 1;
        }
        Some(())
    }

    fn value(&mut self, value: i32, size: u8) -> Option<()> {
        if size == 0 {
            return Some(());
        }
        let magnitude = 1u32 << size;
        let encoded = if value < 0 {
            (value + magnitude as i32 - 1) as u32
        } else {
            value as u32
        };
        self.put(encoded, size)
    }

    fn finish(&mut self) -> Option<usize> {
        if self.bits > 0 {
            let pad = 8 - self.bits;
            self.put((1u32 << pad) - 1, pad)?;
        }
        Some(self.at)
    }
}

fn luma(r: u8, g: u8, b: u8) -> i32 {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    ((77 * r + 150 * g + 29 * b) >> 8) - 128
}

fn cb(r: u8, g: u8, b: u8) -> i32 {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    (-43 * r - 85 * g + 128 * b) >> 8
}

fn cr(r: u8, g: u8, b: u8) -> i32 {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    (128 * r - 107 * g - 21 * b) >> 8
}

/// Turns a `width x height` picture into a baseline JPEG: 4:2:2 colour, or one luminance
/// component when `gray`. `pixel` is called once per pixel; partial MCUs repeat the edge pixel
/// so any non-zero geometry keeps the original SOF dimensions.
pub fn encode_with(
    width: usize,
    height: usize,
    quality: u8,
    gray: bool,
    out: &mut [u8],
    mut pixel: impl FnMut(usize, usize) -> (u8, u8, u8),
) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let luma_quantisation = quant_table(&LUMA, quality);
    let luma_scale = quant_scales(&luma_quantisation);
    let chroma_quantisation = quant_table(&CHROMA, quality);
    let chroma_scale = quant_scales(&chroma_quantisation);
    let mut bytes = Bits { out, at: 0 };
    bytes.bytes(&[0xff, 0xd8])?;
    bytes.bytes(&[0xff, 0xdb])?;
    if gray {
        bytes.short(2 + 65)?;
        bytes.byte(0x00)?;
        for &natural in &ZIGZAG {
            bytes.byte(luma_quantisation[natural])?;
        }
    } else {
        bytes.short(2 + 2 * 65)?;
        bytes.byte(0x00)?;
        for &natural in &ZIGZAG {
            bytes.byte(luma_quantisation[natural])?;
        }
        bytes.byte(0x01)?;
        for &natural in &ZIGZAG {
            bytes.byte(chroma_quantisation[natural])?;
        }
    }
    bytes.bytes(&[0xff, 0xc0])?;
    if gray {
        bytes.short(8 + 3)?;
        bytes.bytes(&[
            8,
            (height >> 8) as u8,
            height as u8,
            (width >> 8) as u8,
            width as u8,
            1,
            1,
            0x11,
            0x00,
        ])?;
    } else {
        bytes.short(8 + 3 * 3)?;
        bytes.bytes(&[
            8,
            (height >> 8) as u8,
            height as u8,
            (width >> 8) as u8,
            width as u8,
            3,
            1,
            0x21,
            0x00,
            2,
            0x11,
            0x01,
            3,
            0x11,
            0x01,
        ])?;
    }
    let tables: &[(u8, &[u8], &[u8])] = if gray {
        &[(0x00, &DC_BITS, &DC_VALUES), (0x10, &AC_BITS, &AC_VALUES)]
    } else {
        &[
            (0x00, &DC_BITS, &DC_VALUES),
            (0x10, &AC_BITS, &AC_VALUES),
            (0x01, &CHROMA_DC_BITS, &CHROMA_DC_VALUES),
            (0x11, &CHROMA_AC_BITS, &CHROMA_AC_VALUES),
        ]
    };
    for &(id, bits, values) in tables {
        bytes.bytes(&[0xff, 0xc4])?;
        bytes.short(2 + 1 + 16 + values.len())?;
        bytes.byte(id)?;
        bytes.bytes(bits)?;
        bytes.bytes(values)?;
    }
    bytes.bytes(&[0xff, 0xda])?;
    if gray {
        bytes.short(6 + 2)?;
        bytes.bytes(&[1, 1, 0x00, 0, 63, 0])?;
    } else {
        bytes.short(6 + 2 * 3)?;
        bytes.bytes(&[3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0])?;
    }

    let Bits { out, at } = bytes;
    let mut bits = BitWriter::new(out, at);
    let mut predictors = [0i32; 3];
    let mut coefficients = [0i32; 64];
    if gray {
        for block_y in 0..height.div_ceil(8) {
            for block_x in 0..width.div_ceil(8) {
                let row_base = block_y * 8;
                let col_base = block_x * 8;
                for y in 0..8 {
                    let sy = (row_base + y).min(height - 1);
                    for x in 0..8 {
                        let sx = (col_base + x).min(width - 1);
                        let (r, g, b) = pixel(sx, sy);
                        coefficients[y * 8 + x] = luma(r, g, b);
                    }
                }
                transform(&mut coefficients, &luma_scale);
                block(
                    &mut bits,
                    &coefficients,
                    &mut predictors[0],
                    &DC_CODES,
                    &AC_CODES,
                )?;
            }
        }
    } else {
        let mut cb_block = [0i32; 64];
        let mut cr_block = [0i32; 64];
        for block_y in 0..height.div_ceil(8) {
            for mcu_x in 0..width.div_ceil(16) {
                let row_base = block_y * 8;
                let mcu_base = mcu_x * 16;
                for half in 0..2 {
                    let half_base = mcu_base + half * 8;
                    for y in 0..8 {
                        let sy = (row_base + y).min(height - 1);
                        for pair in 0..4 {
                            let x = half_base + pair * 2;
                            let (r0, g0, b0) = pixel(x.min(width - 1), sy);
                            let (r1, g1, b1) = pixel((x + 1).min(width - 1), sy);
                            coefficients[y * 8 + pair * 2] = luma(r0, g0, b0);
                            coefficients[y * 8 + pair * 2 + 1] = luma(r1, g1, b1);
                            let r = ((u16::from(r0) + u16::from(r1)) / 2) as u8;
                            let g = ((u16::from(g0) + u16::from(g1)) / 2) as u8;
                            let b = ((u16::from(b0) + u16::from(b1)) / 2) as u8;
                            let chroma = y * 8 + half * 4 + pair;
                            cb_block[chroma] = cb(r, g, b);
                            cr_block[chroma] = cr(r, g, b);
                        }
                    }
                    transform(&mut coefficients, &luma_scale);
                    block(
                        &mut bits,
                        &coefficients,
                        &mut predictors[0],
                        &DC_CODES,
                        &AC_CODES,
                    )?;
                }
                transform(&mut cb_block, &chroma_scale);
                block(
                    &mut bits,
                    &cb_block,
                    &mut predictors[1],
                    &CHROMA_DC_CODES,
                    &CHROMA_AC_CODES,
                )?;
                transform(&mut cr_block, &chroma_scale);
                block(
                    &mut bits,
                    &cr_block,
                    &mut predictors[2],
                    &CHROMA_DC_CODES,
                    &CHROMA_AC_CODES,
                )?;
            }
        }
    }
    let end = bits.finish()?;
    if end + 2 > out.len() {
        return None;
    }
    out[end] = 0xff;
    out[end + 1] = 0xd9;
    Some(end + 2)
}

/// Colour wrapper for callers that only send the three-component lane.
pub fn encode(
    width: usize,
    height: usize,
    quality: u8,
    out: &mut [u8],
    pixel: impl FnMut(usize, usize) -> (u8, u8, u8),
) -> Option<usize> {
    encode_with(width, height, quality, false, out, pixel)
}

/// Reciprocal multipliers for the quantisation tables: one division per table instead of one
/// per coefficient, and a single multiply-shift per coefficient.
fn quant_scales(quantisation: &[u8; 64]) -> [i32; 64] {
    let mut scales = [0i32; 64];
    for (slot, &quantum) in scales.iter_mut().zip(quantisation) {
        let quantum = i32::from(quantum);
        *slot = ((1 << 20) + quantum / 2) / quantum;
    }
    scales
}

/// Quantises in place; baseline's DC symbol reaches category 11 and AC only 10, so both stay
/// inside the tables above.
fn transform(coefficients: &mut [i32; 64], scales: &[i32; 64]) {
    dct(coefficients);
    for (coefficient, &scale) in coefficients.iter_mut().zip(scales) {
        let scaled = (*coefficient * scale + (1 << 19)) >> 20;
        *coefficient = scaled.clamp(-1023, 1023);
    }
}

/// One 8-point pass; even rows of `COS` are symmetric and odd rows antisymmetric, so each
/// output needs four products from the pairwise sums and differences.
#[inline(always)]
fn dct_1d(x: &[i32; 8]) -> [i32; 8] {
    let s0 = x[0] + x[7];
    let s1 = x[1] + x[6];
    let s2 = x[2] + x[5];
    let s3 = x[3] + x[4];
    let d0 = x[0] - x[7];
    let d1 = x[1] - x[6];
    let d2 = x[2] - x[5];
    let d3 = x[3] - x[4];
    const ROUND: i32 = 2_048;
    [
        (COS[0][0] * s0 + COS[0][1] * s1 + COS[0][2] * s2 + COS[0][3] * s3 + ROUND) >> 12,
        (COS[1][0] * d0 + COS[1][1] * d1 + COS[1][2] * d2 + COS[1][3] * d3 + ROUND) >> 12,
        (COS[2][0] * s0 + COS[2][1] * s1 + COS[2][2] * s2 + COS[2][3] * s3 + ROUND) >> 12,
        (COS[3][0] * d0 + COS[3][1] * d1 + COS[3][2] * d2 + COS[3][3] * d3 + ROUND) >> 12,
        (COS[4][0] * s0 + COS[4][1] * s1 + COS[4][2] * s2 + COS[4][3] * s3 + ROUND) >> 12,
        (COS[5][0] * d0 + COS[5][1] * d1 + COS[5][2] * d2 + COS[5][3] * d3 + ROUND) >> 12,
        (COS[6][0] * s0 + COS[6][1] * s1 + COS[6][2] * s2 + COS[6][3] * s3 + ROUND) >> 12,
        (COS[7][0] * d0 + COS[7][1] * d1 + COS[7][2] * d2 + COS[7][3] * d3 + ROUND) >> 12,
    ]
}

fn dct(block_coefficients: &mut [i32; 64]) {
    let mut temporary = [[0i32; 8]; 8];
    for (row, slot) in temporary.iter_mut().enumerate() {
        let base = row * 8;
        let x = [
            block_coefficients[base],
            block_coefficients[base + 1],
            block_coefficients[base + 2],
            block_coefficients[base + 3],
            block_coefficients[base + 4],
            block_coefficients[base + 5],
            block_coefficients[base + 6],
            block_coefficients[base + 7],
        ];
        *slot = dct_1d(&x);
    }
    for column in 0..8 {
        let x = [
            temporary[0][column],
            temporary[1][column],
            temporary[2][column],
            temporary[3][column],
            temporary[4][column],
            temporary[5][column],
            temporary[6][column],
            temporary[7][column],
        ];
        let y = dct_1d(&x);
        for row in 0..8 {
            block_coefficients[row * 8 + column] = y[row];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(colour: (u8, u8, u8), width: usize, height: usize) -> Option<usize> {
        let mut out = [0u8; 8_192];
        encode(width, height, 60, &mut out, |_, _| colour)
    }

    #[test]
    fn a_flat_picture_is_a_three_component_baseline_jpeg() {
        let mut out = [0u8; 8_192];
        let colour = (200, 100, 50);
        let len = encode(16, 8, 60, &mut out, |_, _| colour).expect("fits");
        assert_eq!(&out[..2], &[0xff, 0xd8]);
        assert_eq!(&out[len - 2..len], &[0xff, 0xd9]);
        let sof = out[..len]
            .windows(2)
            .position(|pair| pair == [0xff, 0xc0])
            .expect("a baseline header");
        assert_eq!(&out[sof + 4..sof + 10], &[8, 0, 8, 0, 16, 3]);
        assert_eq!(
            &out[sof + 10..sof + 19],
            &[1, 0x21, 0x00, 2, 0x11, 0x01, 3, 0x11, 0x01],
            "luminance keeps full height and half-width chroma rides beside it"
        );
        let sos = out[..len]
            .windows(2)
            .position(|pair| pair == [0xff, 0xda])
            .expect("a scan header");
        assert_eq!(&out[sos + 2..sos + 7], &[0, 12, 3, 1, 0x00]);
        assert!(
            len < 2_000,
            "a flat picture should not spend AC bits: {len}"
        );
    }

    #[test]
    fn a_higher_quality_keeps_finer_quantisation() {
        assert_eq!(quant_table(&LUMA, 50)[0], 16);
        assert!(quant_table(&LUMA, 90)[0] < quant_table(&LUMA, 50)[0]);
        assert!(quant_table(&LUMA, 10)[0] > quant_table(&LUMA, 50)[0]);
        assert!(
            quant_table(&CHROMA, 50)[0] > quant_table(&LUMA, 50)[0],
            "chroma stayed as fine as luminance"
        );
    }

    #[test]
    fn zero_geometry_is_refused() {
        let mut out = [0u8; 8_192];
        assert!(encode(10, 10, 60, &mut out, |_, _| (0, 0, 0)).is_some());
        assert!(encode(8, 8, 60, &mut out, |_, _| (0, 0, 0)).is_some());
        assert_eq!(encode(0, 8, 60, &mut out, |_, _| (0, 0, 0)), None);
        assert_eq!(encode(8, 0, 60, &mut out, |_, _| (0, 0, 0)), None);
    }

    #[test]
    fn an_output_too_small_reports_instead_of_truncating() {
        let mut out = [0u8; 64];
        assert_eq!(encode(320, 240, 60, &mut out, |_, _| (128, 128, 128)), None);
    }

    #[test]
    fn a_noisy_frame_stays_inside_the_lane_budget() {
        let mut seed = 1u32;
        let mut out = alloc::vec![0u8; 48 * 1_024];
        let len = encode(160, 120, 40, &mut out, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let r = (seed >> 24) as u8;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let g = (seed >> 24) as u8;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let b = (seed >> 24) as u8;
            (r, g, b)
        })
        .expect("fits");
        assert!(
            len < 16 * 1_024,
            "a noisy colour frame overflowed the lane: {len}"
        );
    }

    #[test]
    fn a_flat_picture_carries_colour_rather_than_a_grey_plane() {
        assert!(flat((255, 0, 0), 16, 8).is_some());
        assert_ne!(
            luma(0, 0, 255),
            luma(255, 0, 0),
            "the luminance of blue equal to red would hide a broken conversion"
        );
        assert_eq!(cb(0, 0, 255), 127);
        assert_eq!(cr(255, 0, 0), 127);
    }

    #[test]
    fn a_grey_picture_is_one_component_and_decodes() {
        const WIDTH: usize = 16;
        const HEIGHT: usize = 8;
        let mut out = [0u8; 8_192];
        let len = encode_with(WIDTH, HEIGHT, 60, true, &mut out, |x, _| {
            if x < WIDTH / 2 {
                (20, 20, 20)
            } else {
                (230, 230, 230)
            }
        })
        .expect("fits");
        let sof = out[..len]
            .windows(2)
            .position(|pair| pair == [0xff, 0xc0])
            .expect("a baseline header");
        assert_eq!(&out[sof + 5..sof + 10], &[0, 8, 0, 16, 1]);
        let mut decoder = zune_jpeg::JpegDecoder::new(
            zune_jpeg::zune_core::bytestream::ZCursor::new(&out[..len]),
        );
        let pixels = decoder.decode().expect("decodes");
        let info = decoder.info().expect("headers");
        assert_eq!(info.components, 1);
        assert_eq!(pixels.len(), WIDTH * HEIGHT * 3);
        let left = usize::from(pixels[(HEIGHT / 2 * WIDTH + WIDTH / 4) * 3]);
        let right = usize::from(pixels[(HEIGHT / 2 * WIDTH + WIDTH * 3 / 4) * 3]);
        assert!(
            left < 60 && right > 190,
            "grey levels decoded {left}/{right}"
        );
    }

    #[test]
    fn a_decoder_reads_back_the_colour_and_geometry() {
        const WIDTH: usize = 32;
        const HEIGHT: usize = 16;
        let mut out = alloc::vec![0u8; 16 * 1_024];
        let len = encode(WIDTH, HEIGHT, 85, &mut out, |x, _| {
            if x < WIDTH / 2 {
                (220, 40, 40)
            } else {
                (40, 40, 220)
            }
        })
        .expect("fits");
        let mut decoder = zune_jpeg::JpegDecoder::new(
            zune_jpeg::zune_core::bytestream::ZCursor::new(&out[..len]),
        );
        let pixels = decoder.decode().expect("decodes");
        let info = decoder.info().expect("headers");
        assert_eq!(
            (usize::from(info.width), usize::from(info.height)),
            (WIDTH, HEIGHT)
        );
        let at = |x: usize, y: usize| {
            let offset = (y * WIDTH + x) * 3;
            (pixels[offset], pixels[offset + 1], pixels[offset + 2])
        };
        let (r, _, b) = at(WIDTH / 4, HEIGHT / 2);
        assert!(r > 120 && r > b + 60, "the left half decoded {r}..{b}");
        let (r, _, b) = at(WIDTH * 3 / 4, HEIGHT / 2);
        assert!(b > 120 && b > r + 60, "the right half decoded {r}..{b}");
    }

    #[test]
    fn a_decoder_reads_a_non_mcu_geometry() {
        const WIDTH: usize = 50;
        const HEIGHT: usize = 37;
        let mut out = alloc::vec![0u8; 32 * 1_024];
        let len = encode(WIDTH, HEIGHT, 60, &mut out, |x, y| {
            (
                u8::try_from(x * 5).unwrap_or(u8::MAX),
                u8::try_from(y * 6).unwrap_or(u8::MAX),
                90,
            )
        })
        .expect("non-aligned geometry fits");
        let mut decoder = zune_jpeg::JpegDecoder::new(
            zune_jpeg::zune_core::bytestream::ZCursor::new(&out[..len]),
        );
        let pixels = decoder.decode().expect("decodes");
        let info = decoder.info().expect("headers");
        assert_eq!(
            (usize::from(info.width), usize::from(info.height)),
            (WIDTH, HEIGHT)
        );
        assert_eq!(pixels.len(), WIDTH * HEIGHT * 3);
        let last = (HEIGHT - 1) * WIDTH + (WIDTH - 1);
        assert!(
            pixels[last * 3] > 150 && pixels[last * 3 + 1] > 150,
            "the bottom-right pixel carries the image edge, not padding"
        );
    }
}
