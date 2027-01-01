//! System log sink: drains the chip's line ring into rotating files under `logs/`.
//!
//! The ring owns early-boot lines, so this writer only runs on the coordinator tick, keeps one
//! append buffer open, and never logs its own I/O failures back into the ring.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use iot_core::drivers::file_log::AppendFile;
use iot_core::drivers::log_ring::LogDrain;
use iot_core::drivers::storage::{Storage, StorageEntry};

use crate::runtime::feature::files::{FILE_LIST_MAX, FilesHub};
use crate::runtime::feature::storage::SharedStorage;
use crate::shared::model::{CivilTime, LogConfig};

pub const LOG_DIR: &str = "logs";
/// Flush the append buffer after this much pending output...
pub const LOG_FLUSH_BYTES: usize = 4 * 1024;
/// A failed storage operation waits this long before trying again.
pub const LOG_RETRY_MS: u32 = 60_000;
/// At most this much is drained from the ring per tick.
const LOG_DRAIN_PER_TICK: usize = 1024;
/// Longest line the chip logger can emit (including its newline); keeps partial lines in RAM
/// across ticks and rotations so a file never ends mid-line.
const LOG_LINE_MAX: usize = 256;
const SEGMENT_DIGITS: usize = 2;

/// Drains the static log ring into rotating system log files.
pub struct SystemLogWriter {
    source: LogDrain,
    storage: SharedStorage,
    files: &'static FilesHub,
    config: LogConfig,
    active: Option<ActiveFile>,
    retry_at: Option<u32>,
    carry: [u8; LOG_LINE_MAX],
    carry_len: usize,
}

struct ActiveFile {
    path: String,
    base: String,
    index: u32,
    file: AppendFile<SharedStorage>,
    segment_bytes: u64,
    dirty_since_ms: Option<u32>,
}

impl SystemLogWriter {
    pub fn new(source: LogDrain, storage: SharedStorage, files: &'static FilesHub) -> Self {
        Self {
            source,
            storage,
            files,
            config: LogConfig::DEFAULT,
            active: None,
            retry_at: None,
            carry: [0; LOG_LINE_MAX],
            carry_len: 0,
        }
    }

    /// Drains one bounded batch and keeps flush/rotation state current.
    pub fn tick(&mut self, now_ms: u32, clock: Option<CivilTime>, config: LogConfig) {
        if self.retry_at.is_some_and(|at| !reached(now_ms, at)) {
            return;
        }
        let config = config.clamped();
        if config != self.config {
            // Reopen so the append buffer's capacity matches the new segment cap, and enforce
            // the new retention policy before any more bytes go out.
            if !self.close_active() {
                self.retry_at = Some(now_ms.wrapping_add(LOG_RETRY_MS));
                return;
            }
            if !config.enabled {
                self.carry_len = 0;
            }
            self.config = config;
        }
        if !self.config.enabled {
            self.retry_at = None;
            self.discard_input();
            return;
        }
        let today = clock.filter(|time| time.valid());
        let ok = self.step(now_ms, today);
        self.retry_at = (!ok).then(|| now_ms.wrapping_add(LOG_RETRY_MS));
    }

    /// Drops queued lines while file logging is off so none leak into a later enable.
    fn discard_input(&mut self) {
        let mut buffer = [0u8; LOG_DRAIN_PER_TICK];
        for _ in 0..16 {
            if self.source.drain(&mut buffer) == 0 {
                break;
            }
        }
        self.carry_len = 0;
    }

    /// The path currently being appended to.
    #[cfg(test)]
    pub fn active_path(&self) -> Option<&str> {
        self.active.as_ref().map(|active| active.path.as_str())
    }

    fn step(&mut self, now_ms: u32, today: Option<CivilTime>) -> bool {
        let base = base_name(today);
        if self
            .active
            .as_ref()
            .is_none_or(|active| active.base != base)
            && !self.rotate_to_base(&base, today)
        {
            return false;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.segment_bytes >= self.segment_bytes())
            && !self.rotate_segment(today)
        {
            return false;
        }
        if !self.flush_if_due(now_ms) {
            return false;
        }
        let remaining = self
            .active
            .as_ref()
            .map(|active| self.segment_bytes().saturating_sub(active.segment_bytes))
            .unwrap_or(0);
        let budget = remaining.min(LOG_DRAIN_PER_TICK as u64) as usize;
        if budget > 0 {
            let mut buffer = [0u8; LOG_DRAIN_PER_TICK];
            let count = self.source.drain(&mut buffer[..budget]);
            if count > 0 && !self.write_lines(&buffer[..count], now_ms) {
                return false;
            }
        }
        if !self.flush_if_due(now_ms) {
            return false;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.segment_bytes >= self.segment_bytes())
        {
            return self.rotate_segment(today);
        }
        true
    }

    /// Buffers drained bytes and writes them to the active file only at line boundaries.
    fn write_lines(&mut self, mut bytes: &[u8], now_ms: u32) -> bool {
        while !bytes.is_empty() {
            let room = LOG_LINE_MAX - self.carry_len;
            let copy = room.min(bytes.len());
            let newline = bytes[..copy].iter().position(|&byte| byte == b'\n');
            let take = newline.map_or(copy, |index| index + 1);
            self.carry[self.carry_len..self.carry_len + take].copy_from_slice(&bytes[..take]);
            self.carry_len += take;
            bytes = &bytes[take..];
            if newline.is_some() || self.carry_len == LOG_LINE_MAX {
                let len = self.carry_len;
                let urgent = needs_immediate_flush(&self.carry[..len]);
                let Some(active) = self.active.as_mut() else {
                    return false;
                };
                // The writer's flush threshold is the segment cap, so a chunk this small is
                // always buffered and a later flush failure keeps it intact.
                if active.file.write(&self.carry[..len]).is_err() {
                    return false;
                }
                active.segment_bytes += len as u64;
                active.dirty_since_ms.get_or_insert(now_ms);
                if urgent {
                    if active.file.flush().is_err() {
                        return false;
                    }
                    active.dirty_since_ms = None;
                }
                self.carry_len = 0;
            }
        }
        true
    }

    fn segment_bytes(&self) -> u64 {
        u64::from(self.config.segment_bytes)
    }

    fn total_bytes(&self) -> u64 {
        u64::from(self.config.total_bytes)
    }

    fn flush_if_due(&mut self, now_ms: u32) -> bool {
        let Some(active) = self.active.as_mut() else {
            return true;
        };
        let buffered = active.file.buffered_bytes();
        if buffered == 0 {
            active.dirty_since_ms = None;
            return true;
        }
        let elapsed = active
            .dirty_since_ms
            .is_some_and(|since| now_ms.wrapping_sub(since) >= self.config.flush_interval_ms());
        if buffered < LOG_FLUSH_BYTES && !elapsed {
            return true;
        }
        if active.file.flush().is_err() {
            return false;
        }
        active.dirty_since_ms = None;
        true
    }

    fn rotate_to_base(&mut self, base: &str, today: Option<CivilTime>) -> bool {
        if !self.close_active() {
            return false;
        }
        let (index, size) = self.select_segment(base);
        self.open_active(base, index, size, today)
    }

    fn rotate_segment(&mut self, today: Option<CivilTime>) -> bool {
        let Some(current) = self.active.as_ref() else {
            return true;
        };
        let base = current.base.clone();
        let next = current.index.saturating_add(1);
        if !self.close_active() {
            return false;
        }
        self.open_active(&base, next, 0, today)
    }

    fn close_active(&mut self) -> bool {
        let Some(mut active) = self.active.take() else {
            return true;
        };
        if active.file.flush().is_err() {
            self.active = Some(active);
            return false;
        }
        let _ = self.files.unprotect_writer(&active.path);
        true
    }

    fn select_segment(&self, base: &str) -> (u32, u64) {
        let mut storage = self.storage;
        let entries = match storage.list(LOG_DIR) {
            Ok(entries) => entries,
            Err(_) => return (0, 0),
        };
        let mut last: Option<(u32, u64)> = None;
        for entry in entries {
            if entry.is_dir {
                continue;
            }
            let Some(index) = parse_segment_index(&entry.name, base) else {
                continue;
            };
            if last.is_none_or(|(current, _)| index > current) {
                last = Some((index, entry.size));
            }
        }
        match last {
            Some((index, size)) if size >= self.segment_bytes() => (index + 1, 0),
            Some(segment) => segment,
            None => (0, 0),
        }
    }

    fn open_active(&mut self, base: &str, index: u32, size: u64, today: Option<CivilTime>) -> bool {
        let path = segment_path(base, index);
        let Ok(file) = AppendFile::new(self.storage, &path, self.config.segment_bytes as usize)
        else {
            return false;
        };
        if self.files.protect_writer(&path).is_err() {
            return false;
        }
        self.active = Some(ActiveFile {
            path: path.clone(),
            base: base.to_string(),
            index,
            file,
            segment_bytes: size,
            dirty_since_ms: None,
        });
        enforce_retention(
            self.files,
            today,
            &path,
            self.config.retention_days,
            self.total_bytes(),
        );
        true
    }
}

fn needs_immediate_flush(line: &[u8]) -> bool {
    line.windows(8).any(|part| part == b" WARN - ")
        || line.windows(9).any(|part| part == b" ERROR - ")
}

fn reached(now: u32, deadline: u32) -> bool {
    now.wrapping_sub(deadline) < 0x8000_0000
}

fn base_name(today: Option<CivilTime>) -> String {
    match today {
        Some(time) => format!("system-{:04}{:02}{:02}", time.year, time.month, time.date),
        None => "system-uptime".to_string(),
    }
}

fn segment_path(base: &str, index: u32) -> String {
    if index == 0 {
        format!("{LOG_DIR}/{base}.log")
    } else {
        format!("{LOG_DIR}/{base}-{index:0SEGMENT_DIGITS$}.log")
    }
}

fn parse_segment_index(name: &str, base: &str) -> Option<u32> {
    let stem = name.strip_suffix(".log")?;
    if stem == base {
        return Some(0);
    }
    let rest = stem.strip_prefix(base)?.strip_prefix('-')?;
    if rest.len() < SEGMENT_DIGITS || !rest.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

fn parse_dated_day(digits: &str) -> Option<i64> {
    if digits.len() != 8 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year: u16 = digits[0..4].parse().ok()?;
    let month: u8 = digits[4..6].parse().ok()?;
    let date: u8 = digits[6..8].parse().ok()?;
    let time = CivilTime {
        year,
        month,
        date,
        hour: 0,
        minute: 0,
        second: 0,
    };
    if !time.valid() {
        return None;
    }
    time.to_epoch_seconds()
        .map(|seconds| seconds.div_euclid(86_400))
}

struct LogFile {
    path: String,
    size: u64,
    day: Option<i64>,
    segment: u32,
}

fn parse_log_file(entry: StorageEntry) -> Option<LogFile> {
    if entry.is_dir || !entry.name.starts_with("system-") || !entry.name.ends_with(".log") {
        return None;
    }
    let stem = entry.name.strip_suffix(".log")?.strip_prefix("system-")?;
    let (base, suffix) = match stem.split_once('-') {
        Some((base, suffix)) => (base, Some(suffix)),
        None => (stem, None),
    };
    let segment = match suffix {
        Some(suffix) if suffix.bytes().all(|byte| byte.is_ascii_digit()) && !suffix.is_empty() => {
            suffix.parse().ok()?
        }
        Some(_) => return None,
        None => 0,
    };
    let day = if base == "uptime" {
        None
    } else {
        Some(parse_dated_day(base)?)
    };
    Some(LogFile {
        path: format!("{LOG_DIR}/{}", entry.name),
        size: entry.size,
        day,
        segment,
    })
}

fn enforce_retention(
    files: &FilesHub,
    today: Option<CivilTime>,
    active_path: &str,
    retention_days: u16,
    total_bytes: u64,
) {
    let mut entries = Vec::new();
    let mut cursor = 0usize;
    while let Ok(listing) = files.list(LOG_DIR, cursor, FILE_LIST_MAX) {
        entries.extend(listing.entries.into_iter().map(|info| StorageEntry {
            name: info.name,
            is_dir: info.is_dir,
            size: info.size,
            modified: info.modified,
        }));
        match listing.next {
            Some(next) => cursor = next,
            None => break,
        }
    }
    let mut logs: Vec<LogFile> = entries.into_iter().filter_map(parse_log_file).collect();
    logs.retain(|entry| entry.path != active_path);
    if let Some(today_day) = today
        .and_then(|time| time.to_epoch_seconds())
        .map(|seconds| seconds.div_euclid(86_400))
    {
        let mut kept = Vec::new();
        for entry in logs {
            let expired = entry
                .day
                .is_some_and(|day| today_day.saturating_sub(day) > i64::from(retention_days));
            if expired && files.delete(&entry.path).is_ok() {
                continue;
            }
            kept.push(entry);
        }
        logs = kept;
    }
    if let Ok(active) = files.stat(active_path) {
        logs.push(LogFile {
            path: active_path.to_string(),
            size: active.size,
            day: today
                .and_then(|time| time.to_epoch_seconds())
                .map(|seconds| seconds.div_euclid(86_400)),
            segment: u32::MAX,
        });
    }
    let mut total: u64 = logs.iter().map(|entry| entry.size).sum();
    if total <= total_bytes {
        return;
    }
    logs.sort_by_key(|entry| (entry.day, entry.segment));
    for entry in logs {
        if total <= total_bytes {
            break;
        }
        if entry.path == active_path {
            continue;
        }
        if files.delete(&entry.path).is_ok() {
            total = total.saturating_sub(entry.size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::boxed::Box;
    use alloc::vec;
    use core::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};

    use iot_core::drivers::log_ring::{LineRing, LogSource};
    use iot_core::drivers::storage::{
        MemoryStorage, NoStorage, StorageEntry, StorageError, StorageSpace,
    };

    use crate::runtime::feature::files::FilesHub;

    struct SharedStorageFake {
        inner: Arc<Mutex<MemoryStorage>>,
        fail_appends: Arc<AtomicBool>,
        appends: Arc<AtomicUsize>,
    }

    impl SharedStorageFake {
        fn lock(&self) -> MutexGuard<'_, MemoryStorage> {
            self.inner.lock().expect("storage mutex")
        }
    }

    impl Storage for SharedStorageFake {
        fn list(&mut self, path: &str) -> Result<Vec<StorageEntry>, StorageError> {
            self.lock().list(path)
        }
        fn stat(&mut self, path: &str) -> Result<StorageEntry, StorageError> {
            self.lock().stat(path)
        }
        fn read(&mut self, path: &str, offset: u64, out: &mut [u8]) -> Result<usize, StorageError> {
            self.lock().read(path, offset, out)
        }
        fn write(&mut self, path: &str, offset: u64, data: &[u8]) -> Result<usize, StorageError> {
            self.lock().write(path, offset, data)
        }
        fn append(&mut self, path: &str, data: &[u8]) -> Result<u64, StorageError> {
            self.appends.fetch_add(1, Ordering::SeqCst);
            if self.fail_appends.load(Ordering::SeqCst) {
                return Err(StorageError::Unavailable);
            }
            self.lock().append(path, data)
        }
        fn remove(&mut self, path: &str) -> Result<(), StorageError> {
            self.lock().remove(path)
        }
        fn mkdir(&mut self, path: &str) -> Result<(), StorageError> {
            self.lock().mkdir(path)
        }
        fn rename(&mut self, from: &str, to: &str) -> Result<(), StorageError> {
            self.lock().rename(from, to)
        }
        fn space(&mut self) -> Result<StorageSpace, StorageError> {
            self.lock().space()
        }
    }

    struct TestSource {
        ring: RefCell<LineRing<2048>>,
    }

    impl TestSource {
        fn new() -> Self {
            Self {
                ring: RefCell::new(LineRing::new()),
            }
        }
        fn push(&self, bytes: &[u8]) {
            self.ring.borrow_mut().push(bytes);
        }
    }

    impl LogSource for TestSource {
        fn drain(&self, out: &mut [u8]) -> usize {
            self.ring.borrow_mut().drain(out)
        }
    }

    fn source_drain(source: &'static TestSource) -> LogDrain {
        LogDrain::new(source)
    }

    fn time(year: u16, month: u8, date: u8) -> CivilTime {
        CivilTime {
            year,
            month,
            date,
            hour: 12,
            minute: 0,
            second: 0,
        }
    }

    fn read_file(storage: SharedStorage, path: &str) -> Option<Vec<u8>> {
        let mut storage = storage;
        let size = storage.stat(path).ok()?.size as usize;
        let mut out = vec![0u8; size];
        let got = storage.read(path, 0, &mut out).ok()?;
        out.truncate(got);
        Some(out)
    }

    struct Fixture {
        files: &'static FilesHub,
        storage: SharedStorage,
        source: &'static TestSource,
    }

    fn fixture(capacity: u64) -> Fixture {
        let storage = SharedStorage::new(Box::new(MemoryStorage::new(capacity)));
        let files = FilesHub::shared(storage, None);
        let source = Box::leak(Box::new(TestSource::new()));
        Fixture {
            files,
            storage,
            source,
        }
    }

    #[test]
    fn valid_clock_writes_dated_file_and_flushes_on_interval() {
        let f = fixture(1024 * 1024);
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        f.source.push(b"one\n");
        writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(writer.active_path(), Some("logs/system-20270101.log"));
        assert_eq!(read_file(f.storage, "logs/system-20270101.log"), None);
        f.source.push(b"two\n");
        writer.tick(60_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        writer.tick(120_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"one\ntwo\n"[..])
        );
    }

    #[test]
    fn four_kib_flushes_without_waiting_for_the_interval() {
        let f = fixture(1024 * 1024);
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        let mut line = [b'z'; 256];
        line[255] = b'\n';
        for _ in 0..16 {
            f.source.ring.borrow_mut().push(&line);
            writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        }
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").map(|bytes| bytes.len()),
            Some(16 * 256)
        );
    }

    #[test]
    fn missing_clock_uses_uptime_file_and_switches_when_clock_recovers() {
        let f = fixture(1024 * 1024);
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        f.source.push(b"boot\n");
        writer.tick(0, None, LogConfig::DEFAULT);
        writer.tick(60_000, None, LogConfig::DEFAULT);
        assert_eq!(
            read_file(f.storage, "logs/system-uptime.log").as_deref(),
            Some(&b"boot\n"[..])
        );
        f.source.push(b"dated\n");
        writer.tick(120_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        writer.tick(180_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"dated\n"[..])
        );
        assert_eq!(writer.active_path(), Some("logs/system-20270101.log"));
    }

    #[test]
    fn day_change_flushes_and_moves_protection_to_the_new_file() {
        let f = fixture(1024 * 1024);
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        f.source.push(b"day1\n");
        writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        writer.tick(60_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(
            f.files.delete("logs/system-20270101.log").unwrap_err(),
            "busy"
        );
        f.source.push(b"day2\n");
        writer.tick(120_000, Some(time(2027, 1, 2)), LogConfig::DEFAULT);
        writer.tick(180_000, Some(time(2027, 1, 2)), LogConfig::DEFAULT);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"day1\n"[..])
        );
        assert_eq!(
            read_file(f.storage, "logs/system-20270102.log").as_deref(),
            Some(&b"day2\n"[..])
        );
        assert!(f.files.delete("logs/system-20270101.log").is_ok());
        assert_eq!(
            f.files.delete("logs/system-20270102.log").unwrap_err(),
            "busy"
        );
    }

    #[test]
    fn clock_and_day_rotation_never_split_a_line_across_files() {
        let f = fixture(1024 * 1024);
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        f.source.push(b"boot-part");
        writer.tick(0, None, LogConfig::DEFAULT);
        f.source.push(b" rest\n");
        writer.tick(1, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        writer.tick(60_001, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(read_file(f.storage, "logs/system-uptime.log"), None);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"boot-part rest\n"[..])
        );

        f.source.push(b"before-midnight\nnext-");
        writer.tick(60_002, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        f.source.push(b"line\n");
        writer.tick(60_003, Some(time(2027, 1, 2)), LogConfig::DEFAULT);
        writer.tick(120_003, Some(time(2027, 1, 2)), LogConfig::DEFAULT);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"boot-part rest\nbefore-midnight\n"[..])
        );
        assert_eq!(
            read_file(f.storage, "logs/system-20270102.log").as_deref(),
            Some(&b"next-line\n"[..])
        );
    }

    #[test]
    fn segments_roll_at_the_size_limit() {
        let f = fixture(4 * 1024 * 1024);
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        let mut line = [b'x'; 256];
        line[255] = b'\n';
        let mut now = 0u32;
        let segment_bytes = u64::from(LogConfig::DEFAULT.segment_bytes);
        let chunks = segment_bytes as usize / line.len();
        for _ in 0..chunks {
            f.source.ring.borrow_mut().push(&line);
            writer.tick(now, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
            now = now.wrapping_add(20);
        }
        let mut storage = f.storage;
        assert_eq!(
            storage.stat("logs/system-20270101.log").unwrap().size,
            segment_bytes
        );
        assert_eq!(writer.active_path(), Some("logs/system-20270101-01.log"));
        f.source.push(b"next\n");
        writer.tick(now, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        writer.tick(
            now.wrapping_add(60_000),
            Some(time(2027, 1, 1)),
            LogConfig::DEFAULT,
        );
        assert_eq!(
            read_file(f.storage, "logs/system-20270101-01.log").as_deref(),
            Some(&b"next\n"[..])
        );
    }

    #[test]
    fn retention_removes_expired_system_logs_only() {
        let f = fixture(8 * 1024 * 1024);
        let mut storage = f.storage;
        storage.mkdir("logs").unwrap();
        storage
            .write("logs/system-20261201.log", 0, b"old")
            .unwrap();
        storage
            .write("logs/system-20261202.log", 0, b"edge")
            .unwrap();
        storage.write("logs/notes.log", 0, b"keep").unwrap();
        storage.write("logs/sensors.csv", 0, b"keep").unwrap();
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert!(storage.stat("logs/system-20261201.log").is_err());
        assert!(storage.stat("logs/system-20261202.log").is_ok());
        assert!(storage.stat("logs/notes.log").is_ok());
        assert!(storage.stat("logs/sensors.csv").is_ok());
    }

    #[test]
    fn total_cap_evicts_oldest_non_active_files() {
        let f = fixture(8 * 1024 * 1024);
        let mut storage = f.storage;
        storage.mkdir("logs").unwrap();
        let chunk = vec![b'a'; 400 * 1024];
        for day in 1..=7 {
            let path = format!("logs/system-202701{day:02}.log");
            storage.write(&path, 0, &chunk).unwrap();
        }
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        f.source.push(b"new\n");
        writer.tick(0, Some(time(2027, 1, 8)), LogConfig::DEFAULT);
        let mut total = 0;
        for entry in storage.list("logs").unwrap() {
            total += entry.size;
        }
        assert!(total <= u64::from(LogConfig::DEFAULT.total_bytes));
        assert!(storage.stat("logs/system-20270101.log").is_err());
        assert!(storage.stat("logs/system-20270102.log").is_err());
        assert_eq!(
            f.files.delete("logs/system-20270108.log").unwrap_err(),
            "busy"
        );
    }

    #[test]
    fn flush_failure_keeps_the_batch_and_retries_after_the_backoff() {
        let inner = Arc::new(Mutex::new(MemoryStorage::new(1024 * 1024)));
        let fail = Arc::new(AtomicBool::new(false));
        let appends = Arc::new(AtomicUsize::new(0));
        let storage = SharedStorage::new(Box::new(SharedStorageFake {
            inner: inner.clone(),
            fail_appends: fail.clone(),
            appends: appends.clone(),
        }));
        let files = FilesHub::shared(storage, None);
        let source = Box::leak(Box::new(TestSource::new()));
        let mut writer = SystemLogWriter::new(source_drain(source), storage, files);
        source.push(b"keep\n");
        writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        fail.store(true, Ordering::SeqCst);
        writer.tick(60_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        let attempts_after_failure = appends.load(Ordering::SeqCst);
        assert!(attempts_after_failure >= 1);
        source.push(b"more\n");
        writer.tick(90_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(appends.load(Ordering::SeqCst), attempts_after_failure);
        assert_eq!(read_file(storage, "logs/system-20270101.log"), None);
        fail.store(false, Ordering::SeqCst);
        writer.tick(120_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        writer.tick(180_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(
            read_file(storage, "logs/system-20270101.log").as_deref(),
            Some(&b"keep\nmore\n"[..])
        );
    }

    #[test]
    fn missing_storage_is_inert_and_retries_without_panicking() {
        let storage = SharedStorage::new(Box::new(NoStorage));
        let files = FilesHub::shared(storage, None);
        let source = Box::leak(Box::new(TestSource::new()));
        let mut writer = SystemLogWriter::new(source_drain(source), storage, files);
        source.push(b"line\n");
        writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(writer.active_path(), None);
        writer.tick(61_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(writer.active_path(), None);
    }

    #[test]
    fn configured_interval_drives_flushing() {
        let f = fixture(1024 * 1024);
        let config = LogConfig {
            flush_interval_secs: 5,
            ..LogConfig::DEFAULT
        };
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        f.source.push(b"one\n");
        writer.tick(0, Some(time(2027, 1, 1)), config);
        assert_eq!(read_file(f.storage, "logs/system-20270101.log"), None);
        writer.tick(5_000, Some(time(2027, 1, 1)), config);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"one\n"[..])
        );
    }

    #[test]
    fn disabling_logging_flushes_closes_and_discards_queued_lines() {
        let f = fixture(1024 * 1024);
        let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
        let disabled = LogConfig {
            enabled: false,
            ..LogConfig::DEFAULT
        };
        f.source.push(b"kept\n");
        writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        f.source.push(b"hidden\n");
        writer.tick(1_000, Some(time(2027, 1, 1)), disabled);
        assert_eq!(writer.active_path(), None);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"kept\n"[..])
        );
        f.source.push(b"also-hidden\n");
        writer.tick(2_000, Some(time(2027, 1, 1)), disabled);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"kept\n"[..])
        );

        f.source.push(b"again\n");
        writer.tick(3_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        writer.tick(33_000, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
        assert_eq!(
            read_file(f.storage, "logs/system-20270101.log").as_deref(),
            Some(&b"kept\nagain\n"[..])
        );
    }

    #[test]
    fn warn_and_error_lines_flush_without_waiting_for_the_interval() {
        for line in [
            &b"[00:00:00.000] WARN - low disk\n"[..],
            &b"[00:00:00.000] ERROR - mount failed\n"[..],
        ] {
            let f = fixture(1024 * 1024);
            let mut writer = SystemLogWriter::new(source_drain(f.source), f.storage, f.files);
            f.source.push(line);
            writer.tick(0, Some(time(2027, 1, 1)), LogConfig::DEFAULT);
            assert_eq!(
                read_file(f.storage, "logs/system-20270101.log").as_deref(),
                Some(line)
            );
        }
    }
}
