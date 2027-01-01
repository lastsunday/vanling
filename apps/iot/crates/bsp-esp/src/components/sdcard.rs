//! The S3's TF slot: SDMMC 1-bit card with exFAT and FAT32, exposed through the storage traits.
//!
//! There is no card-detect or write-protect pin, so mounting is attempted at construction and
//! re-probed on the next operation after a failure. Mount paths never format a volume; only the
//! explicit [`SdCard::format_exfat`] bench operation destroys a card.
//! `exfat-embedded` handles exFAT and FAT32 with long names; same-directory renames are native,
//! while cross-directory moves copy and delete because its rename stays within the parent.

mod fs;

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::future::Future;
use core::pin::pin;
use core::task::{Context, Poll, Waker};

use aligned::{A4, Aligned};
use block_device_driver::BlockDevice as RawBlockDevice;
use esp_hal::Async;
use esp_hal::peripherals::SDHOST;
use esp_hal::sdmmc::{Config, SdHostController, Slot, SlotClk, SlotCmd, SlotConfig, SlotData};
use exfat_embedded::blocking::BlockDevice as FsBlockDevice;
use iot_core::drivers::storage::{
    BlockDevice, Storage, StorageEntry, StorageError, StorageSpace, validate_path,
};
use sdio::Addressable;

use self::fs::TfFileSystem;

const BUS_HZ: u32 = 20_000_000;
const BLOCK_SIZE: usize = 512;
const RAW_BATCH_BLOCKS: usize = 8;

type CardBus = Slot<'static, 0, Async>;
type CardDevice = sdio::BlockDevice<sdio::sd::Card, CardBus, BlockingDelay, BLOCK_SIZE>;
type RawCard = Rc<RefCell<CardDevice>>;

struct BlockingDelay;

impl embedded_hal_async::delay::DelayNs for BlockingDelay {
    async fn delay_ns(&mut self, ns: u32) {
        esp_hal::delay::Delay::new().delay_nanos(ns);
    }
}

/// Polls a future that only needs interrupts to make progress, not another task.
fn wait<F: Future>(future: F) -> F::Output {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => core::hint::spin_loop(),
        }
    }
}

fn check_block_slice(start: u64, len: usize) -> Result<usize, StorageError> {
    if !len.is_multiple_of(BLOCK_SIZE) {
        return Err(StorageError::InvalidOffset);
    }
    let blocks = len / BLOCK_SIZE;
    start
        .checked_add(blocks as u64)
        .ok_or(StorageError::InvalidOffset)?;
    Ok(blocks)
}

fn map_mmc(error: sdio::MmcError) -> StorageError {
    log::debug!("[SDCARD] mmc error: {error}");
    StorageError::Unavailable
}

fn read_sector(
    raw: &RawCard,
    block: u32,
    out: &mut Aligned<A4, [u8; BLOCK_SIZE]>,
) -> Result<(), StorageError> {
    let mut device = raw.borrow_mut();
    wait(RawBlockDevice::read(
        &mut *device,
        block,
        core::slice::from_mut(out),
    ))
    .map_err(map_mmc)
}

fn write_sector(
    raw: &RawCard,
    block: u32,
    data: &Aligned<A4, [u8; BLOCK_SIZE]>,
) -> Result<(), StorageError> {
    let mut device = raw.borrow_mut();
    wait(RawBlockDevice::write(
        &mut *device,
        block,
        core::slice::from_ref(data),
    ))
    .map_err(map_mmc)
}

fn read_raw(raw: &RawCard, start: u64, out: &mut [u8]) -> Result<(), StorageError> {
    let blocks = check_block_slice(start, out.len())?;
    let mut done = 0usize;
    while done < blocks {
        let batch = (blocks - done).min(RAW_BATCH_BLOCKS);
        let mut buffers = alloc::vec![Aligned::<A4, [u8; BLOCK_SIZE]>([0; BLOCK_SIZE]); batch];
        let block = u32::try_from(start + done as u64).map_err(|_| StorageError::InvalidOffset)?;
        {
            let mut device = raw.borrow_mut();
            wait(RawBlockDevice::read(&mut *device, block, &mut buffers)).map_err(map_mmc)?;
        }
        for (index, buffer) in buffers.iter().enumerate() {
            let at = (done + index) * BLOCK_SIZE;
            out[at..at + BLOCK_SIZE].copy_from_slice(&buffer[..]);
        }
        done += batch;
    }
    Ok(())
}

fn write_raw(raw: &RawCard, start: u64, data: &[u8]) -> Result<(), StorageError> {
    let blocks = check_block_slice(start, data.len())?;
    let mut done = 0usize;
    while done < blocks {
        let batch = (blocks - done).min(RAW_BATCH_BLOCKS);
        let mut buffers = alloc::vec![Aligned::<A4, [u8; BLOCK_SIZE]>([0; BLOCK_SIZE]); batch];
        for (index, buffer) in buffers.iter_mut().enumerate() {
            let at = (done + index) * BLOCK_SIZE;
            buffer.copy_from_slice(&data[at..at + BLOCK_SIZE]);
        }
        let block = u32::try_from(start + done as u64).map_err(|_| StorageError::InvalidOffset)?;
        {
            let mut device = raw.borrow_mut();
            wait(RawBlockDevice::write(&mut *device, block, &buffers)).map_err(map_mmc)?;
        }
        done += batch;
    }
    Ok(())
}

/// Bridges the shared `sdio` card to `exfat-embedded`'s blocking single-sector contract.
struct SdBlock {
    raw: RawCard,
    blocks: u64,
}

impl SdBlock {
    fn new(raw: RawCard, blocks: u64) -> Self {
        Self { raw, blocks }
    }
}

impl FsBlockDevice for SdBlock {
    type Error = StorageError;

    fn sector_size(&self) -> usize {
        BLOCK_SIZE
    }

    fn sector_count(&self) -> u64 {
        self.blocks
    }

    fn read_sector(&mut self, lba: u64, out: &mut [u8]) -> Result<(), StorageError> {
        if out.len() != BLOCK_SIZE {
            return Err(StorageError::Io);
        }
        if lba >= self.blocks {
            return Err(StorageError::InvalidOffset);
        }
        let block = u32::try_from(lba).map_err(|_| StorageError::InvalidOffset)?;
        let mut buffer = Aligned::<A4, [u8; BLOCK_SIZE]>([0; BLOCK_SIZE]);
        read_sector(&self.raw, block, &mut buffer)?;
        out.copy_from_slice(&buffer[..]);
        Ok(())
    }

    fn write_sector(&mut self, lba: u64, data: &[u8]) -> Result<(), StorageError> {
        if data.len() != BLOCK_SIZE {
            return Err(StorageError::Io);
        }
        if lba >= self.blocks {
            return Err(StorageError::InvalidOffset);
        }
        let block = u32::try_from(lba).map_err(|_| StorageError::InvalidOffset)?;
        let mut buffer = Aligned::<A4, [u8; BLOCK_SIZE]>([0; BLOCK_SIZE]);
        buffer.copy_from_slice(data);
        write_sector(&self.raw, block, &buffer)
    }

    fn flush(&mut self) -> Result<(), StorageError> {
        Ok(())
    }

    fn atomic_sector_writes(&self) -> bool {
        false
    }
}

struct CardInfo {
    blocks: u32,
}

struct OnlineState {
    fs: TfFileSystem<SdBlock>,
    raw: RawCard,
    info: CardInfo,
}

enum State {
    Dead,
    Offline(RawCard),
    Online(Box<OnlineState>),
}

/// The board's TF card, mounted on demand and retried after a failure.
pub struct SdCard {
    state: State,
}

// SAFETY: the board is built on core 0 before the second core starts, and every call reaches
// this value through the shared storage lock on core 0, so the Rc handles and esp-hal's async
// slot never cross cores. Send is only needed to keep the boxed Storage in a static lock.
unsafe impl Send for SdCard {}

impl SdCard {
    pub fn new<Clk, Cmd, D0>(sdhost: SDHOST<'static>, clk: Clk, cmd: Cmd, data0: D0) -> Self
    where
        Clk: SlotClk<'static, 0>,
        Cmd: SlotCmd<'static, 0>,
        D0: SlotData<'static, 0, 0>,
    {
        let mut card = Self { state: State::Dead };
        let host: &'static SdHostController<'static> =
            match SdHostController::new(sdhost, Config::default()) {
                Ok(host) => Box::leak(Box::new(host)),
                Err(error) => {
                    log::error!("[SDCARD] host init failed: {error:?}");
                    return card;
                }
            };
        let slot = match host.slot::<0>(SlotConfig::default()) {
            Ok(slot) => slot.with_clk(clk).with_cmd(cmd).with_data0(data0),
            Err(error) => {
                log::error!("[SDCARD] slot init failed: {error:?}");
                return card;
            }
        };
        let device = CardDevice::new_uninit_sd_card(slot.into_async(), BlockingDelay);
        card.state = State::Offline(Rc::new(RefCell::new(device)));
        if let Err(error) = card.ensure_online() {
            log::warn!("[SDCARD] card unavailable ({error:?}); will retry on demand");
        }
        card
    }

    fn mount(&mut self) -> Result<(), StorageError> {
        if let State::Online(_) = &self.state {
            return Ok(());
        }
        let previous = core::mem::replace(&mut self.state, State::Dead);
        let raw = match previous {
            State::Offline(raw) => raw,
            State::Dead => return Err(StorageError::Unavailable),
            State::Online(online) => {
                self.state = State::Online(online);
                return Ok(());
            }
        };
        let init = {
            let mut device = raw.borrow_mut();
            match wait(device.reacquire(BUS_HZ)) {
                Ok(()) => {
                    let info = device.card();
                    Ok((
                        info.capacity_bytes(),
                        info.block_count(),
                        info.get_capacity(),
                    ))
                }
                Err(error) => Err(error),
            }
        };
        let (capacity, blocks, class) = match init {
            Ok(info) => info,
            Err(error) => {
                log::warn!("[SDCARD] card init failed: {error}; will retry on demand");
                self.state = State::Offline(raw);
                return Err(StorageError::Unavailable);
            }
        };
        log::info!(
            "[SDCARD] card capacity={capacity} blocks={blocks} class={class:?} bus=1-bit block=512 freq={BUS_HZ}"
        );
        let info = CardInfo { blocks };
        let device = SdBlock::new(raw.clone(), u64::from(blocks));
        match TfFileSystem::mount(device) {
            Ok(fs) => {
                log::info!("[SDCARD] volume mounted kind={}", fs.kind().as_str());
                self.state = State::Online(Box::new(OnlineState { fs, raw, info }));
                Ok(())
            }
            Err(error) => {
                log::warn!("[SDCARD] mount failed (no format attempted): {error:?}");
                self.state = State::Offline(raw);
                Err(StorageError::Unavailable)
            }
        }
    }

    fn ensure_online(&mut self) -> Result<(), StorageError> {
        if let State::Online(_) = &self.state {
            Ok(())
        } else {
            self.mount()
        }
    }

    /// Erase the card and install one exFAT partition spanning it, then leave the card offline
    /// so the next storage call mounts the fresh volume. Destructive; only the format probe
    /// calls this.
    pub fn format_exfat(&mut self) -> Result<(), StorageError> {
        let previous = core::mem::replace(&mut self.state, State::Dead);
        let raw = match previous {
            State::Offline(raw) => raw,
            State::Online(online) => online.raw,
            State::Dead => return Err(StorageError::Unavailable),
        };
        let result = (|| {
            let blocks = {
                let mut device = raw.borrow_mut();
                wait(device.reacquire(BUS_HZ)).map_err(map_mmc)?;
                u64::from(device.card().block_count())
            };
            let mut block = SdBlock::new(raw.clone(), blocks);
            let mut scratch = [0u8; BLOCK_SIZE];
            exfat_embedded::blocking::quick_format(
                &mut block,
                &mut exfat_embedded::Scratch::new(&mut scratch),
                exfat_embedded::FileSystemType::ExFat,
                |done, total| {
                    log::info!("[SDCARD] format exfat metadata {done}/{total} sectors");
                },
            )
            .map_err(|error| {
                log::error!("[SDCARD] format exfat failed: {error:?}");
                StorageError::Io
            })
        })();
        self.state = State::Offline(raw);
        result
    }

    fn mark_offline(&mut self) {
        let previous = core::mem::replace(&mut self.state, State::Dead);
        match previous {
            State::Online(online) => {
                log::warn!("[SDCARD] operation failed; marking card unavailable for retry");
                self.state = State::Offline(online.raw.clone());
            }
            State::Offline(raw) => self.state = State::Offline(raw),
            State::Dead => {}
        }
    }

    fn finish<T>(&mut self, result: Result<T, StorageError>) -> Result<T, StorageError> {
        if matches!(result, Err(StorageError::Unavailable)) {
            self.mark_offline();
        }
        result
    }

    fn with_fs<T>(
        &mut self,
        operation: impl FnOnce(&mut TfFileSystem<SdBlock>) -> Result<T, StorageError>,
    ) -> Result<T, StorageError> {
        self.ensure_online()?;
        let result = match &mut self.state {
            State::Online(online) => operation(&mut online.fs),
            _ => Err(StorageError::Unavailable),
        };
        self.finish(result)
    }
}

impl Storage for SdCard {
    fn list(&mut self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
        validate_path(path)?;
        self.with_fs(|fs| fs.list(path))
    }

    fn stat(&mut self, path: &str) -> Result<StorageEntry, StorageError> {
        validate_path(path)?;
        self.with_fs(|fs| fs.stat(path))
    }

    fn read(&mut self, path: &str, offset: u64, out: &mut [u8]) -> Result<usize, StorageError> {
        validate_path(path)?;
        self.with_fs(|fs| fs.read(path, offset, out))
    }

    fn write(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<usize, StorageError> {
        validate_path(path)?;
        self.with_fs(|fs| fs.write(path, offset, data))
    }

    fn append(&mut self, path: &str, data: &[u8]) -> Result<u64, StorageError> {
        validate_path(path)?;
        self.with_fs(|fs| fs.append(path, data))
    }

    fn remove(&mut self, path: &str) -> Result<(), StorageError> {
        validate_path(path)?;
        self.with_fs(|fs| fs.remove(path))
    }

    fn mkdir(&mut self, path: &str) -> Result<(), StorageError> {
        validate_path(path)?;
        self.with_fs(|fs| fs.mkdir(path))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), StorageError> {
        validate_path(from)?;
        validate_path(to)?;
        self.with_fs(|fs| fs.rename(from, to))
    }

    fn space(&mut self) -> Result<StorageSpace, StorageError> {
        self.with_fs(|fs| fs.space())
    }
}

impl BlockDevice for SdCard {
    fn block_size(&self) -> usize {
        BLOCK_SIZE
    }

    fn block_count(&mut self) -> Result<u64, StorageError> {
        self.ensure_online()?;
        match &self.state {
            State::Online(online) => Ok(u64::from(online.info.blocks)),
            _ => Err(StorageError::Unavailable),
        }
    }

    fn read_blocks(&mut self, start: u64, out: &mut [u8]) -> Result<(), StorageError> {
        let blocks = check_block_slice(start, out.len())?;
        if blocks == 0 {
            return Ok(());
        }
        self.ensure_online()?;
        let result = match &self.state {
            State::Online(online) => {
                if start
                    .checked_add(blocks as u64)
                    .is_none_or(|end| end > u64::from(online.info.blocks))
                {
                    Err(StorageError::InvalidOffset)
                } else {
                    read_raw(&online.raw, start, out)
                }
            }
            _ => Err(StorageError::Unavailable),
        };
        self.finish(result)
    }

    fn write_blocks(&mut self, start: u64, data: &[u8]) -> Result<(), StorageError> {
        let blocks = check_block_slice(start, data.len())?;
        if blocks == 0 {
            return Ok(());
        }
        self.ensure_online()?;
        let result = match &self.state {
            State::Online(online) => {
                if start
                    .checked_add(blocks as u64)
                    .is_none_or(|end| end > u64::from(online.info.blocks))
                {
                    Err(StorageError::InvalidOffset)
                } else {
                    write_raw(&online.raw, start, data)
                }
            }
            _ => Err(StorageError::Unavailable),
        };
        self.finish(result)
    }
}
