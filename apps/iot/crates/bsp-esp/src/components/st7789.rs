use alloc::boxed::Box;
use embedded_hal::delay::DelayNs;
use embedded_hal::digital::{ErrorType, OutputPin};
use embedded_hal::spi::SpiBus;
use esp_hal::Blocking;
use esp_hal::delay::Delay;
use esp_hal::gpio::Output;
use esp_hal::spi::Error as SpiError;
use esp_hal::spi::Mode;
use esp_hal::spi::master as spi_master;
use esp_hal::time::{Duration, Instant};
use mipidsi::interface::{Interface, InterfaceKind};
use mipidsi::models::ST7789;
use mipidsi::options::ColorInversion;
use mipidsi::{Builder, InitError};

use iot_core::drivers::surface::{DamageRect, FrameDamage};

use crate::hardware::{SelfCheck, Status};

pub const SPI_FREQ_HZ: u32 = 80_000_000;
pub const SPI_MODE: Mode = Mode::_2;

const SPI_SCRATCH_BYTES: usize = 8192;

/// Panel bring-up failure.
#[derive(Debug)]
pub enum St7789Error {
    Spi(SpiError),
    Config,
}

#[derive(Clone, Copy)]
struct DummyReset;

impl ErrorType for DummyReset {
    type Error = core::convert::Infallible;
}

impl OutputPin for DummyReset {
    fn set_low(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn set_high(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct NoDelay;

impl DelayNs for NoDelay {
    fn delay_ns(&mut self, _ns: u32) {}
}

/// What one frame cost the bus.
#[derive(Clone, Copy, Debug)]
pub struct Wire {
    /// Time the pixels spent in transfers, with the yields between them excluded.
    pub total: Duration,
    /// The longest single transfer: the longest stretch the executor was held for.
    pub longest: Duration,
}

impl Wire {
    pub(crate) const ZERO: Self = Self {
        total: Duration::ZERO,
        longest: Duration::ZERO,
    };

    fn add(&mut self, chunk: Duration) {
        self.total += chunk;
        if chunk > self.longest {
            self.longest = chunk;
        }
    }

    pub(crate) fn merge(&mut self, other: Self) {
        self.total += other.total;
        self.longest = self.longest.max(other.longest);
    }
}

struct Spi4 {
    spi: spi_master::SpiDma<'static, Blocking>,
    dc: Output<'static>,
    buffer: &'static mut [u8],
}

impl Spi4 {
    fn push_word<const N: usize>(
        &mut self,
        word: &[u8; N],
        used: &mut usize,
    ) -> Result<(), SpiError> {
        if *used + N > self.buffer.len() {
            SpiBus::write(&mut self.spi, &self.buffer[..*used])?;
            *used = 0;
        }
        self.buffer[*used..*used + N].copy_from_slice(word);
        *used += N;
        Ok(())
    }

    fn write_data(&mut self, data: &[u8]) -> Result<(), SpiError> {
        self.dc.set_high();
        SpiBus::write(&mut self.spi, data)
    }

    /// Sets the write window and opens the pixel stream.
    fn window(&mut self, x0: u16, y0: u16, x1: u16, y1: u16) -> Result<(), SpiError> {
        self.emit_command(0x2A, &[])?;
        self.write_data(&[(x0 >> 8) as u8, x0 as u8, (x1 >> 8) as u8, x1 as u8])?;
        self.emit_command(0x2B, &[])?;
        self.write_data(&[(y0 >> 8) as u8, y0 as u8, (y1 >> 8) as u8, y1 as u8])?;
        self.emit_command(0x2C, &[])
    }

    fn emit_command(&mut self, command: u8, args: &[u8]) -> Result<(), SpiError> {
        self.dc.set_low();
        SpiBus::write(&mut self.spi, &[command])?;
        if !args.is_empty() {
            self.dc.set_high();
            SpiBus::write(&mut self.spi, args)?;
        }
        Ok(())
    }

    /// Sends the frame a chunk at a time, yielding between chunks. One transfer for the whole
    /// frame holds the cooperative executor for the ~15 ms the pixels take on the wire; a
    /// chunk is ~1.5 ms, so the feed and the capture poll keep their turns.
    async fn write_pixels(&mut self, data: &[u8]) -> Result<Wire, SpiError> {
        let mut wire = Wire::ZERO;
        let mut chunks = data.chunks(FRAME_CHUNK_BYTES);
        if let Some(first) = chunks.next() {
            wire.add(self.write_chunk(first)?);
        }
        for chunk in chunks {
            embassy_futures::yield_now().await;
            wire.add(self.write_chunk(chunk)?);
        }
        Ok(wire)
    }

    /// A chunk is always pixel data, so this owns the DC level: leaving it low sends the
    /// bytes as commands, and a stray `0x01`/`0x28` in the pixels resets the panel or blanks
    /// it until the next full bring-up.
    fn write_chunk(&mut self, chunk: &[u8]) -> Result<Duration, SpiError> {
        self.dc.set_high();
        let started = Instant::now();
        SpiBus::write(&mut self.spi, chunk)?;
        Ok(started.elapsed())
    }
}

impl Interface for Spi4 {
    type Word = u8;
    type Error = SpiError;

    const KIND: InterfaceKind = InterfaceKind::Serial4Line;

    fn send_command(&mut self, command: u8, args: &[u8]) -> Result<(), Self::Error> {
        // mipidsi's init stream carries a delay before every command, all of them
        // suppressed above. Sleep-out is the one that matters — the panel needs 150 ms to
        // settle before anything else — and the rest must not reach it.
        match command {
            0x11 => {
                self.emit_command(command, args)?;
                Delay::new().delay_ms(150);
            }
            0x36 => {
                self.emit_command(0x36, &[MADCTL_LANDSCAPE])?;
                self.emit_command(0x3A, &[0x55])?;
                self.emit_command(0xB0, &[0x00, 0xF0])?;
            }
            0x3A | 0x13 => {}
            _ => self.emit_command(command, args)?,
        }
        Ok(())
    }

    fn send_pixels<const N: usize>(
        &mut self,
        pixels: impl IntoIterator<Item = [Self::Word; N]>,
    ) -> Result<(), Self::Error> {
        self.dc.set_high();
        let mut used = 0usize;
        for word in pixels {
            self.push_word(&word, &mut used)?;
        }
        if used > 0 {
            SpiBus::write(&mut self.spi, &self.buffer[..used])?;
        }
        Ok(())
    }

    fn send_repeated_pixel<const N: usize>(
        &mut self,
        pixel: [Self::Word; N],
        count: u32,
    ) -> Result<(), Self::Error> {
        self.dc.set_high();
        let mut used = 0usize;
        for _ in 0..count {
            self.push_word(&pixel, &mut used)?;
        }
        if used > 0 {
            SpiBus::write(&mut self.spi, &self.buffer[..used])?;
        }
        Ok(())
    }
}

const MADCTL_LANDSCAPE: u8 = 0x60;

const CONTROLLER_WIDTH: u16 = 240;
const CONTROLLER_HEIGHT: u16 = 320;

/// Bytes per transfer: 32 of the controller's rows. The frame goes out in these so the
/// executor runs between them — 15,360 B is ~1.5 ms at 80 MHz, against ~15 ms for the whole
/// frame in one transfer.
const FRAME_CHUNK_BYTES: usize = CONTROLLER_WIDTH as usize * 2 * 32;

// esp-hal's SPI master refuses a single DMA transfer over 32,736 B (`MAX_DMA_SIZE` in
// `esp-hal/src/spi/master/dma.rs`, private to the crate). A chunk past it fails at run time
// with `MaxDmaTransferSizeExceeded`, which on this path means a frame never reaches the glass.
const _: () = assert!(FRAME_CHUNK_BYTES <= 32_736);

/// Rows one window sends between yields: a 320 px row is 64 µs on the wire, so sixteen of
/// them keep the executor's turn about a millisecond long.
const ROWS_PER_YIELD: usize = 16;

/// ST7789 panel on a 4-wire SPI transport.
pub struct St7789 {
    spi: Spi4,
    width: u16,
    height: u16,
}

impl St7789 {
    /// Brings the panel up to take a `width` x `height` buffer: the shape a frame is
    /// written into, 320x240 for this module.
    pub fn new(
        block_spi: spi_master::SpiDma<'static, Blocking>,
        dc: Output<'static>,
        width: u16,
        height: u16,
    ) -> Result<Self, St7789Error> {
        let scratch: &'static mut [u8] =
            Box::leak(alloc::vec![0u8; SPI_SCRATCH_BYTES].into_boxed_slice());
        let iface = Spi4 {
            spi: block_spi,
            dc,
            buffer: scratch,
        };

        let display = Builder::new(ST7789, iface)
            .display_size(CONTROLLER_WIDTH, CONTROLLER_HEIGHT)
            .invert_colors(ColorInversion::Inverted)
            .reset_pin(DummyReset)
            .init(&mut NoDelay)
            .map_err(|e| match e {
                InitError::Interface(e) => St7789Error::Spi(e),
                InitError::ResetPin(never) => match never {},
                InitError::InvalidConfiguration(_) => St7789Error::Config,
            })?;
        let (iface, _, _) = display.release();

        Ok(Self {
            spi: iface,
            width,
            height,
        })
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    /// Push the frame's damaged pixels to panel VRAM, reporting what they cost the bus.
    pub async fn write_frame(
        &mut self,
        frame: &[u8],
        damage: FrameDamage,
    ) -> Result<Wire, SpiError> {
        self.write_band(frame, 0, damage).await
    }

    /// Push one full-width band whose top screen row is `band_top`.
    pub async fn write_band(
        &mut self,
        frame: &[u8],
        band_top: u16,
        damage: FrameDamage,
    ) -> Result<Wire, SpiError> {
        let width = usize::from(self.width);
        let stride = width * 2;
        let band_rows = frame.len() / stride;
        let top = usize::from(band_top);
        if band_rows == 0 || top + band_rows > usize::from(self.height) {
            return Ok(Wire::ZERO);
        }
        if damage.is_full() {
            self.spi
                .window(0, band_top, self.width - 1, (top + band_rows - 1) as u16)?;
            return self.spi.write_pixels(&frame[..band_rows * stride]).await;
        }
        let mut wire = Wire::ZERO;
        for rect in damage.rects() {
            wire.merge(self.write_rect(frame, top, band_rows, *rect).await?);
        }
        Ok(wire)
    }

    /// One window: the rows of `rect`, each taken from its own place in the band.
    async fn write_rect(
        &mut self,
        frame: &[u8],
        band_top: usize,
        band_rows: usize,
        rect: DamageRect,
    ) -> Result<Wire, SpiError> {
        let x0 = usize::from(rect.x);
        let x1 = usize::from(rect.right()).min(usize::from(self.width));
        let y0 = usize::from(rect.y).max(band_top);
        let y1 = usize::from(rect.bottom())
            .min(band_top + band_rows)
            .min(usize::from(self.height));
        if x0 >= x1 || y0 >= y1 {
            return Ok(Wire::ZERO);
        }
        self.spi
            .window(x0 as u16, y0 as u16, (x1 - 1) as u16, (y1 - 1) as u16)?;
        let stride = usize::from(self.width) * 2;
        let row_bytes = (x1 - x0) * 2;
        let mut wire = Wire::ZERO;
        for row in y0..y1 {
            let start = (row - band_top) * stride + x0 * 2;
            wire.add(self.spi.write_chunk(&frame[start..start + row_bytes])?);
            if (row - y0) % ROWS_PER_YIELD == ROWS_PER_YIELD - 1 {
                embassy_futures::yield_now().await;
            }
        }
        Ok(wire)
    }
}

impl SelfCheck for St7789 {
    fn name(&self) -> &'static str {
        "panel"
    }

    fn check(&mut self) -> Status {
        Status::declared()
    }
}
