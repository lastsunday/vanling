use super::registers::*;
use super::{Gc2145, Gc2145Error, WindowGeometry};
use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

impl<D: I2c> Gc2145<D> {
    /// Emits `width` x `height` by decimating a `ratio`-times-larger read window centred in the
    /// array: `0x09`–`0x10` sets line timing, `0x91`–`0x98` is what leaves the part, `0x99` connects
    /// them. The `+8`/`+16` margins are `esp32-camera`'s.
    pub fn set_window(
        &mut self,
        width: u16,
        height: u16,
        ratio: u16,
        delay: &mut impl DelayNs,
    ) -> Result<(), Gc2145Error<D::Error>> {
        self.write_window(width, height, ratio, Some(delay))
    }

    /// The same window without the settle: the part needs the writes, not the pause, to leave
    /// a gated clock, and the settle is 100 ms of the master clock on the pin.
    pub fn restart_window(
        &mut self,
        width: u16,
        height: u16,
        ratio: u16,
    ) -> Result<(), Gc2145Error<D::Error>> {
        self.write_window(width, height, ratio, None)
    }

    fn write_window(
        &mut self,
        width: u16,
        height: u16,
        ratio: u16,
        delay: Option<&mut dyn DelayNs>,
    ) -> Result<(), Gc2145Error<D::Error>> {
        if width == 0 || height == 0 || ratio == 0 {
            return Err(Gc2145Error::WindowOutOfRange);
        }
        let read_width = width
            .checked_mul(ratio)
            .filter(|w| *w <= ARRAY_WIDTH)
            .ok_or(Gc2145Error::WindowOutOfRange)?;
        let read_height = height
            .checked_mul(ratio)
            .filter(|h| *h <= ARRAY_HEIGHT)
            .ok_or(Gc2145Error::WindowOutOfRange)?;
        let row_start = (ARRAY_HEIGHT - read_height) / 2;
        let col_start = (ARRAY_WIDTH - read_width) / 2;
        let win_h = read_height + WIN_HEIGHT_MARGIN;
        let win_w = read_width + WIN_WIDTH_MARGIN;

        self.select_page(PAGE_0)?;
        self.write_reg(REG_OUT_WIN_ROW_START_HIGH, 0)?;
        self.write_reg(REG_OUT_WIN_ROW_START_LOW, 0)?;
        self.write_reg(REG_OUT_WIN_COL_START_HIGH, 0)?;
        self.write_reg(REG_OUT_WIN_COL_START_LOW, 0)?;
        self.write_reg(REG_OUT_WIN_HEIGHT_HIGH, (height >> 8) as u8)?;
        self.write_reg(REG_OUT_WIN_HEIGHT_LOW, height as u8)?;
        self.write_reg(REG_OUT_WIN_WIDTH_HIGH, (width >> 8) as u8)?;
        self.write_reg(REG_OUT_WIN_WIDTH_LOW, width as u8)?;
        self.write_reg(REG_ROW_START_HIGH, (row_start >> 8) as u8)?;
        self.write_reg(REG_ROW_START_LOW, row_start as u8)?;
        self.write_reg(REG_COL_START_HIGH, (col_start >> 8) as u8)?;
        self.write_reg(REG_COL_START_LOW, col_start as u8)?;
        self.write_reg(REG_WIN_HEIGHT_HIGH, (win_h >> 8) as u8)?;
        self.write_reg(REG_WIN_HEIGHT_LOW, win_h as u8)?;
        self.write_reg(REG_WIN_WIDTH_HIGH, (win_w >> 8) as u8)?;
        self.write_reg(REG_WIN_WIDTH_LOW, win_w as u8)?;
        self.write_decimation(ratio as u8, delay)?;
        self.write_reg(REG_CROP_ENABLE, 0x01)?;
        Ok(())
    }

    /// Sets the decimation factor — `5` is `0x99 = 0x55` — and how it is produced.
    pub fn write_decimation(
        &mut self,
        ratio: u8,
        delay: Option<&mut dyn DelayNs>,
    ) -> Result<(), Gc2145Error<D::Error>> {
        self.select_page(PAGE_0)?;
        self.write_reg(REG_SUBSAMPLE, (ratio << 4) | ratio)?;
        self.write_reg(REG_SUBSAMPLE_MODE, SUBSAMPLE_MODE_PLAIN)?;
        for (index, value) in SUBSAMPLE_BINS.iter().enumerate() {
            self.write_reg(REG_SUB_ROW_N1 + index as u8, *value)?;
        }
        if let Some(delay) = delay {
            delay.delay_ms(WINDOW_SETTLE_MS);
        }
        Ok(())
    }

    /// Every register the picture depends on, so a write that did not land shows up here.
    pub fn read_window_geometry(&mut self) -> Result<WindowGeometry, Gc2145Error<D::Error>> {
        self.select_page(PAGE_0)?;
        let mut sub_bins = [0u8; SUBSAMPLE_BINS.len()];
        for (index, bin) in sub_bins.iter_mut().enumerate() {
            *bin = self.read_reg(REG_SUB_ROW_N1 + index as u8)?;
        }
        let mut read = |high: u8, low: u8| -> Result<u16, D::Error> {
            Ok(u16::from(self.read_reg(high)?) << 8 | u16::from(self.read_reg(low)?))
        };
        Ok(WindowGeometry {
            out_width: read(REG_OUT_WIN_WIDTH_HIGH, REG_OUT_WIN_WIDTH_LOW)?,
            out_height: read(REG_OUT_WIN_HEIGHT_HIGH, REG_OUT_WIN_HEIGHT_LOW)?,
            row_start: read(REG_ROW_START_HIGH, REG_ROW_START_LOW)?,
            col_start: read(REG_COL_START_HIGH, REG_COL_START_LOW)?,
            win_width: read(REG_WIN_WIDTH_HIGH, REG_WIN_WIDTH_LOW)?,
            win_height: read(REG_WIN_HEIGHT_HIGH, REG_WIN_HEIGHT_LOW)?,
            subsample: self.read_reg(REG_SUBSAMPLE)?,
            subsample_mode: self.read_reg(REG_SUBSAMPLE_MODE)?,
            scalar: self.read_reg(REG_SCALAR_MODE)?,
            sub_bins,
            crop_enabled: self.read_reg(REG_CROP_ENABLE)? & 0x01 == 0x01,
        })
    }

    /// The exposure the part is running, in lines.
    pub fn read_exposure(&mut self) -> Result<u16, Gc2145Error<D::Error>> {
        self.select_page(PAGE_0)?;
        let high = u16::from(self.read_reg(REG_EXPOSURE_HIGH)? & EXPOSURE_HIGH_FIELD);
        Ok(high << 8 | u16::from(self.read_reg(REG_EXPOSURE_LOW)?))
    }

    /// The blanking the part is actually running, horizontal and vertical.
    pub fn read_blanking(&mut self) -> Result<(u16, u16), Gc2145Error<D::Error>> {
        self.select_page(PAGE_0)?;
        let mut pair = |high: u8, low: u8| -> Result<u16, D::Error> {
            Ok(u16::from(self.read_reg(high)?) << 8 | u16::from(self.read_reg(low)?))
        };
        Ok((
            pair(REG_HBLANK_HIGH, REG_HBLANK_LOW)?,
            pair(REG_VBLANK_HIGH, REG_VBLANK_LOW)?,
        ))
    }
}
