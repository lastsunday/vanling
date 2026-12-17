//! Four nested quantities produce the image size: the 1600×1200 array, the read window
//! (`0x09`–`0x10`), the decimation ratio (`0x99`), and the output window (`0x95`–`0x98`).
//! The table is transcribed from `gc2145_settings.h`/`gc2145.c` and replayed in order.
use embedded_hal::i2c::I2c;

use registers::PAGE_SELECT;

mod format;
mod registers;
mod window;

#[cfg(test)]
mod tests;

pub use registers::{EXTRACT_RATIO, FORMAT_RGB565, GC2145_I2C_ADDR};

/// What the sensor can fail at, over whatever the bus reports.
#[derive(Debug)]
pub enum Gc2145Error<E> {
    Bus(E),
    WrongChip { found: u16 },
    Absent,
    WindowOutOfRange,
}

/// What the part reports it is streaming, read back in one pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowGeometry {
    pub out_width: u16,
    pub out_height: u16,
    /// Top-left of the read window in the array.
    pub row_start: u16,
    pub col_start: u16,
    /// What the part charges its line timing for, so larger than `out_*` by the margins.
    pub win_width: u16,
    pub win_height: u16,
    /// Decimation factor, high nibble rows and low nibble columns.
    pub subsample: u8,
    /// `0x9a` — whether the part uses or cuts the rows and columns the decimation removes.
    pub subsample_mode: u8,
    /// `0x9b`–`0xa2`, per-bin row and column numbers. Read rather than assumed: the datasheet's
    /// reset is `0x02`/`0x04`, the power-on table omits them, and `write_decimation` writes zero.
    pub sub_bins: [u8; 8],
    /// `0xfd`, read rather than written: it is left at the power-on table's `0x00` on purpose,
    /// and this is how a caller checks that it took.
    pub scalar: u8,
    pub crop_enabled: bool,
}

/// What the part's colour processing has settled on. A neutral picture cannot be told from a
/// desaturated one in the pixels alone; these registers say which it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColourGain {
    /// `0xb0`, the AEC-independent global gain; `0x40` is unity.
    pub global: u8,
    /// `0xb3`–`0xb5`, the AWB's per-channel gains; `0x40` is unity.
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    /// `P2:0xd0`, the saturation the auto stage chose; `0x40` is unity.
    pub auto_saturation: u8,
    /// `P2:0xd1`/`P2:0xd2`, per-plane saturation; `0x20` is unity.
    pub cb: u8,
    pub cr: u8,
}

impl<E> From<E> for Gc2145Error<E> {
    fn from(error: E) -> Self {
        Self::Bus(error)
    }
}

/// The part, reached over a shared bus.
pub struct Gc2145<D: I2c> {
    i2c: D,
    addr: u8,
    running: bool,
}

impl<D: I2c> Gc2145<D> {
    pub fn new(i2c: D, addr: u8) -> Self {
        Self {
            i2c,
            addr,
            running: false,
        }
    }

    fn select_page(&mut self, page: u8) -> Result<(), Gc2145Error<D::Error>> {
        self.write_reg(PAGE_SELECT, page)?;
        Ok(())
    }

    fn read_reg(&mut self, reg: u8) -> Result<u8, D::Error> {
        let mut byte = [0u8; 1];
        self.i2c.write_read(self.addr, &[reg], &mut byte)?;
        Ok(byte[0])
    }

    fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), D::Error> {
        self.i2c.write(self.addr, &[reg, value])
    }
}

impl<D: I2c> crate::hardware::Named for Gc2145<D> {
    const NAME: &'static str = "camera";
}

impl<D: I2c> crate::hardware::SelfCheck for Gc2145<D> {
    fn name(&self) -> &'static str {
        "camera"
    }

    fn id(&self) -> Option<crate::hardware::Address> {
        Some(crate::hardware::Address::new(self.addr))
    }

    fn check(&mut self) -> crate::hardware::Status {
        use crate::hardware::Status;
        match self.probe() {
            Ok(()) => Status::answered(),
            Err(Gc2145Error::WrongChip { .. }) => Status::refused("not a GC2145"),
            Err(_) => Status::silent(),
        }
    }
}
