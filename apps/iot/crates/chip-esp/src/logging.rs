//! Uptime-timestamped `log` logger. esp-println's built-in prints bare `<level> - <msg>`; the stall
//! diagnostics need wall-clock correlation with a human watching the panel, so every line gets an
//! `hh:mm:ss.mmm` prefix from the system timer since boot (no RTC — "now" is uptime).

use core::cell::RefCell;
use core::fmt;

use critical_section::Mutex;
use esp_hal::time::Instant;
use iot_core::drivers::log_ring::{LineRing, LogDrain, LogSource};
use log::{Level, LevelFilter, Log, Metadata, Record};

pub static LOGGER: UptimeLogger = UptimeLogger;

struct ChipLogSource;

impl LogSource for ChipLogSource {
    fn drain(&self, out: &mut [u8]) -> usize {
        drain_log(out)
    }
}

static CHIP_LOG_SOURCE: ChipLogSource = ChipLogSource;

/// Handle the composition root hands to the system log writer.
pub fn log_drain() -> LogDrain {
    LogDrain::new(&CHIP_LOG_SOURCE)
}

/// Bytes kept for the storage drainer, including early boot before the card is mounted.
pub const LOG_RING_BYTES: usize = 8 * 1024;
/// One formatted line; longer lines are truncated so the logger never allocates.
const LOG_LINE_MAX: usize = 256;

static LOG_RING: Mutex<RefCell<LineRing<LOG_RING_BYTES>>> =
    Mutex::new(RefCell::new(LineRing::new()));

pub struct UptimeLogger;

/// Drains the oldest buffered log bytes for the storage writer.
pub fn drain_log(out: &mut [u8]) -> usize {
    critical_section::with(|cs| LOG_RING.borrow_ref_mut(cs).drain(out))
}

struct LineBuf {
    bytes: [u8; LOG_LINE_MAX],
    len: usize,
}

impl LineBuf {
    const fn new() -> Self {
        Self {
            bytes: [0; LOG_LINE_MAX],
            len: 0,
        }
    }

    fn as_bytes(&mut self) -> &[u8] {
        if self.len == 0 {
            return &[];
        }
        if self.bytes[self.len - 1] != b'\n' {
            self.bytes[self.len - 1] = b'\n';
        }
        &self.bytes[..self.len]
    }
}

impl fmt::Write for LineBuf {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let remaining = LOG_LINE_MAX - self.len;
        let take = remaining.min(text.len());
        self.bytes[self.len..self.len + take].copy_from_slice(&text.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

/// The highest level `IOT_LOG_LEVEL` names, or [`LevelFilter::Info`].
pub fn configured_level() -> LevelFilter {
    option_env!("IOT_LOG_LEVEL")
        .and_then(|name| name.parse().ok())
        .unwrap_or(LevelFilter::Info)
}

impl Log for UptimeLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let total_ms = Instant::now().duration_since_epoch().as_millis();
        let (hours, rem) = (total_ms / 3_600_000, total_ms % 3_600_000);
        let (minutes, rem) = (rem / 60_000, rem % 60_000);
        let (seconds, millis) = (rem / 1_000, rem % 1_000);
        let level = level_tag(record.level());
        esp_println::print!(
            "[{hours:02}:{minutes:02}:{seconds:02}.{millis:03}] {level} - {}\n",
            record.args()
        );
        let mut line = LineBuf::new();
        let _ = fmt::write(
            &mut line,
            format_args!(
                "[{hours:02}:{minutes:02}:{seconds:02}.{millis:03}] {level} - {}\n",
                record.args()
            ),
        );
        let bytes = line.as_bytes();
        if !bytes.is_empty() {
            critical_section::with(|cs| LOG_RING.borrow_ref_mut(cs).push(bytes));
        }
    }

    fn flush(&self) {}
}

fn level_tag(level: Level) -> &'static str {
    match level {
        Level::Error => "ERROR",
        Level::Warn => "WARN",
        Level::Info => "INFO",
        Level::Debug => "DEBUG",
        Level::Trace => "TRACE",
    }
}
