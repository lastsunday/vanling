//! Crash counting across resets, and the safe mode it leads to: the count lives in an RTC-domain
//! scratch register (`store0`), which a core reset does not clear and a power-on does — that is how
//! a person leaves safe mode. What a record means is `iot_core::boot`'s rule.

use core::sync::atomic::{AtomicU8, AtomicU16, Ordering};

use esp_hal::delay::Delay;
use esp_hal::rtc_cntl::{SocResetReason, reset_reason};
use esp_hal::system::Cpu;
use iot_core::boot::{BootMode, ResetRecord, record_boot};
use iot_core::diagnostics::ResetReason;

/// Set once this boot has decided to run safe mode. From then on a panic or an explicit
/// `crashed_reset` parks instead of resetting: the safe-mode page is the evidence, and a
/// reboot loop would destroy it.
static SAFE_MODE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

static LAST_RESET_REASON: AtomicU8 = AtomicU8::new(ResetReason::Unknown.code());
static LAST_CRASHED_BOOTS: AtomicU16 = AtomicU16::new(0);

// The RTC-domain block that owns `store0`: the S3 calls it `LPWR`, the C6 `LP_AON`, and
// both spell the register the same way.
#[cfg(feature = "esp32c6")]
use esp_hal::peripherals::LP_AON as Aon;
#[cfg(feature = "esp32s3")]
use esp_hal::peripherals::LPWR as Aon;

/// What this boot is, for the caller that has to choose between the product and the park.
#[derive(Clone, Copy, Debug)]
pub struct BootInfo {
    pub mode: BootMode,
    pub record: ResetRecord,
    pub reason: Option<SocResetReason>,
}

impl BootInfo {
    pub const fn is_safe(&self) -> bool {
        matches!(self.mode, BootMode::Safe)
    }
}

/// Folds this boot into the record the reset left and writes it back.
///
/// Call after the chip is up and logging works, before anything that can hang or panic.
pub fn note_boot() -> BootInfo {
    let reason = reset_reason(Cpu::ProCpu);
    let previous = read();
    let (record, mode) = record_boot(previous, crashed(reason, previous));
    write(record);
    LAST_RESET_REASON.store(classify_reset_reason(reason).code(), Ordering::Relaxed);
    LAST_CRASHED_BOOTS.store(record.crashed_boots(), Ordering::Relaxed);
    log::info!(
        "[BOOT] reset reason {reason:?} ({}); {} crashed boot(s) in a row; {:?} start",
        classify_reset_reason(reason).code(),
        record.crashed_boots(),
        mode,
    );
    BootInfo {
        mode,
        record,
        reason,
    }
}

/// Leaves the panic flag for the next boot. Called by the halt that resets from a panic.
pub fn mark_crashed() {
    write(read().panicked_after_crash());
}

/// Clears the record once this boot has proved itself: a frame was shown and the network
/// path settled (or is deliberately absent).
pub fn mark_healthy() {
    write(ResetRecord::EMPTY);
}

/// Latches safe mode for the rest of this boot. Call before anything that could panic.
pub fn enter_safe_mode() {
    SAFE_MODE.store(true, core::sync::atomic::Ordering::Release);
}

/// Whether this boot is safe mode. A panic after this point must not reset the part.
pub fn is_safe_mode() -> bool {
    SAFE_MODE.load(core::sync::atomic::Ordering::Acquire)
}

/// Stops the reset loop instead of feeding it: the part stays powered with the console up so
/// the cause can be read and the image replaced. Nothing here arms the watchdog.
pub fn park_forever(reason: &str) -> ! {
    log::error!("[BOOT] {reason}; no watchdog is armed and resets are suppressed");
    let delay = Delay::new();
    loop {
        delay.delay_millis(10_000);
        log::error!("[BOOT] still parked; unplug the board to leave safe mode");
    }
}

/// Stops the product path in safe mode and keeps the serial console observable.
pub fn park_safe_mode(info: &BootInfo) -> ! {
    enter_safe_mode();
    log::error!(
        "[BOOT] safe mode after {} crashed boot(s) in a row (last reset: {:?}); the product \
         is not started",
        info.record.crashed_boots(),
        info.reason,
    );
    log::error!(
        "[BOOT] unplug the board: a reset or a reflash leaves the count in the RTC register, so \
         only a power cycle leaves safe mode. Resets stay suppressed"
    );
    park_forever("safe mode parked")
}

fn crashed(reason: Option<SocResetReason>, previous: ResetRecord) -> bool {
    previous.panicked() || classify_reset_reason(reason) == ResetReason::Watchdog
}

/// The reset reason this boot inherited, for the diagnostics snapshot.
pub fn last_reset_reason() -> ResetReason {
    ResetReason::from_code(LAST_RESET_REASON.load(Ordering::Relaxed)).unwrap_or_default()
}

/// Crashed boots in a row as of [`note_boot`].
pub fn last_crashed_boots() -> u16 {
    LAST_CRASHED_BOOTS.load(Ordering::Relaxed)
}

#[cfg(feature = "esp32s3")]
fn classify_reset_reason(reason: Option<SocResetReason>) -> ResetReason {
    use SocResetReason::*;
    match reason {
        Some(ChipPowerOn) => ResetReason::PowerOn,
        Some(CoreSw | CpuSw) => ResetReason::Software,
        Some(
            CoreMwdt0 | CoreMwdt1 | CpuMwdt0 | CpuMwdt1 | CoreRtcWdt | CpuRtcWdt | SysRtcWdt
            | SysSuperWdt,
        ) => ResetReason::Watchdog,
        Some(SysBrownOut) => ResetReason::BrownOut,
        Some(CoreDeepSleep) => ResetReason::DeepSleep,
        Some(_) => ResetReason::Other,
        None => ResetReason::Unknown,
    }
}

#[cfg(feature = "esp32c6")]
fn classify_reset_reason(reason: Option<SocResetReason>) -> ResetReason {
    use SocResetReason::*;
    match reason {
        Some(ChipPowerOn) => ResetReason::PowerOn,
        Some(CoreSw | Cpu0Sw) => ResetReason::Software,
        Some(
            CoreMwdt0 | CoreMwdt1 | Cpu0Mwdt0 | Cpu0Mwdt1 | CoreRtcWdt | Cpu0RtcWdt | SysRtcWdt
            | SysSuperWdt,
        ) => ResetReason::Watchdog,
        Some(SysBrownOut) => ResetReason::BrownOut,
        Some(CoreDeepSleep) => ResetReason::DeepSleep,
        Some(_) => ResetReason::Other,
        None => ResetReason::Unknown,
    }
}

fn read() -> ResetRecord {
    ResetRecord::decode(Aon::regs().store0().read().bits())
}

fn write(record: ResetRecord) {
    Aon::regs()
        .store0()
        .write(|w| unsafe { w.bits(record.encode()) });
}
