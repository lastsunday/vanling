//! The boards on the bench: which serial port, and the espflash commands that use it. Every command
//! funnels through one decision — `--port`, then `$IOT_PORT`, then the only port visible. Two attached
//! boards are an error rather than a guess: flashing the S3 image at the C6 is what this prevents.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// The two boards on the bench: the S3 is the product target, the C6 the smoke target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Board {
    S3,
    C6,
}

impl Board {
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "s3" => Ok(Self::S3),
            "c6" => Ok(Self::C6),
            other => Err(format!("unknown board {other} (s3 or c6)")),
        }
    }

    pub fn chip(self) -> &'static str {
        match self {
            Self::S3 => "esp32s3",
            Self::C6 => "esp32c6",
        }
    }

    /// The reset the chip needs. The S3's native-USB path does not re-sample strapping, so a
    /// plain DTR reset re-enters the ROM downloader; the C6 boots on the plain reset.
    pub fn reset(self) -> &'static str {
        match self {
            Self::S3 => "watchdog-reset",
            Self::C6 => "hard-reset",
        }
    }
}

/// A flash run, as the task arguments spell it out.
#[derive(Debug)]
pub struct Flash {
    pub board: Board,
    pub elf: PathBuf,
    pub flash_size: Option<String>,
    pub partition_table: Option<PathBuf>,
    pub after: Option<String>,
    pub monitor: bool,
}

/// A serial capture, bounded three ways: the deadline, a quiet stretch, and the line asked
/// for. Whichever comes first wins, so a boot that panics does not cost the whole `--secs`.
#[derive(Debug)]
pub struct Log {
    pub board: Board,
    pub secs: u64,
    pub idle_secs: u64,
    pub until: Option<String>,
    pub grep: Option<String>,
    pub out: Option<PathBuf>,
    pub after: Option<String>,
    pub no_reset: bool,
}

pub fn ports() -> Result<Vec<String>, String> {
    let output = Command::new("espflash")
        .args(["list-ports"])
        .env("ESPFLASH_SKIP_UPDATE_CHECK", "true")
        .output()
        .map_err(|e| format!("espflash: {e}"))?;
    if !output.status.success() {
        return Err(format!("espflash list-ports exited with {}", output.status));
    }
    Ok(listed_ports(&String::from_utf8_lossy(&output.stdout)))
}

/// The call-out lines of `espflash list-ports`, `/dev/cu.*` only while this host offers them
/// (macOS lists each port twice, once as `tty`).
pub fn listed_ports(text: &str) -> Vec<String> {
    let all: Vec<String> = text
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|port| port.starts_with("/dev/"))
        .map(str::to_string)
        .collect();
    let callouts: Vec<String> = all
        .iter()
        .filter(|port| port.starts_with("/dev/cu."))
        .cloned()
        .collect();
    if callouts.is_empty() { all } else { callouts }
}

pub fn pick_port(explicit: Option<&str>, listed: &[String]) -> Result<String, String> {
    if let Some(port) = explicit {
        return Ok(port.to_string());
    }
    match listed {
        [] => Err("no board found; plug one in or pass --port".into()),
        [only] => Ok(only.clone()),
        many => Err(format!(
            "{} boards are attached ({}); pass --port or set IOT_PORT",
            many.len(),
            many.join(", ")
        )),
    }
}

/// `--port`, else `$IOT_PORT`, else the one attached board.
pub fn resolve_port(explicit: Option<&str>) -> Result<String, String> {
    if let Some(port) = explicit {
        return Ok(port.to_string());
    }
    let environment = std::env::var("IOT_PORT")
        .ok()
        .filter(|port| !port.is_empty());
    let listed = if environment.is_some() {
        Vec::new()
    } else {
        ports()?
    };
    pick_port(environment.as_deref(), &listed)
}

pub fn flash_args(flash: &Flash, port: &str) -> Vec<String> {
    let mut args = vec![
        "flash".to_string(),
        "--chip".to_string(),
        flash.board.chip().to_string(),
        "-a".to_string(),
        flash
            .after
            .clone()
            .unwrap_or_else(|| flash.board.reset().to_string()),
        "--port".to_string(),
        port.to_string(),
    ];
    if let Some(size) = &flash.flash_size {
        args.extend(["--flash-size".to_string(), size.clone()]);
    }
    if let Some(table) = &flash.partition_table {
        args.extend(["--partition-table".to_string(), table.display().to_string()]);
    }
    if flash.monitor {
        args.push("--monitor".to_string());
    }
    args.push(flash.elf.display().to_string());
    args
}

pub fn monitor_args(log: &Log, port: &str) -> Vec<String> {
    vec![
        "monitor".to_string(),
        "--non-interactive".to_string(),
        "--port".to_string(),
        port.to_string(),
        "--after".to_string(),
        log.after
            .clone()
            .unwrap_or_else(|| log.board.reset().to_string()),
    ]
}

/// The passive reader `--no-reset` uses. espflash's monitor loads its stub even with `--no-reset`, and
/// that stub stops the application: the console goes silent *and* the network stops answering
/// (`@/records/iot/logging.md`). Opening the callout device reads the bytes without touching the chip.
pub fn plain_args(port: &str) -> Vec<String> {
    vec![port.to_string()]
}

pub fn reset_args(board: Board, port: &str) -> Vec<String> {
    vec![
        "reset".to_string(),
        "--chip".to_string(),
        board.chip().to_string(),
        "-a".to_string(),
        board.reset().to_string(),
        "--port".to_string(),
        port.to_string(),
    ]
}

pub fn flash(flash: &Flash, port: Option<&str>) -> Result<(), String> {
    if !flash.elf.is_file() {
        return Err(format!(
            "{} is missing; build the image first",
            flash.elf.display()
        ));
    }
    let port = resolve_port(port)?;
    espflash(&flash_args(flash, &port))
}

pub fn reset(board: Board, port: Option<&str>) -> Result<(), String> {
    let port = resolve_port(port)?;
    espflash(&reset_args(board, &port))
}

/// Why a capture ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Matched,
    Quiet,
    Deadline,
    Exited,
}

/// What the reader reports back: how much has arrived, and whether the wanted line showed up.
#[derive(Debug, Default)]
struct Watch {
    bytes: AtomicU64,
    matched: AtomicBool,
}

/// Resets, then reads until the deadline, the quiet stretch, or the wanted line. espflash owns
/// the port for the whole capture, so there is no `cat` to compete with the reset and no reset
/// left hanging.
pub fn log(log: &Log, port: Option<&str>) -> Result<(), String> {
    let port = resolve_port(port)?;
    let (program, args) = capture_command(log, &port);
    let mut child = Command::new(program)
        .args(&args)
        .env("ESPFLASH_SKIP_UPDATE_CHECK", "true")
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let sink = open_sink(log.out.as_deref())?;
    let source = child.stdout.take().expect("monitor stdout is piped");
    let watch = Arc::new(Watch::default());
    let reader = spawn_reader(source, sink, Arc::clone(&watch), log);
    let started = Instant::now();
    let stop = match await_stop(&mut child, &watch, log, program, started) {
        Ok(stop) => stop,
        Err(error) => {
            let _ = reader.join();
            return Err(error);
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader.join();
    report(stop, log, started)
}

fn capture_command(log: &Log, port: &str) -> (&'static str, Vec<String>) {
    if log.no_reset {
        ("cat", plain_args(port))
    } else {
        ("espflash", monitor_args(log, port))
    }
}

fn open_sink(path: Option<&Path>) -> Result<Option<std::fs::File>, String> {
    match path {
        Some(path) => Ok(Some(
            std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?,
        )),
        None => Ok(None),
    }
}

fn spawn_reader(
    source: impl Read + Send + 'static,
    mut sink: Option<std::fs::File>,
    watch: Arc<Watch>,
    log: &Log,
) -> std::thread::JoinHandle<()> {
    let lowered = |text: &Option<String>| {
        text.as_ref()
            .map(|text| text.to_ascii_lowercase().into_bytes())
    };
    let needle = lowered(&log.until);
    let filter = lowered(&log.grep);
    std::thread::spawn(move || {
        tee(
            source,
            &mut sink,
            &watch,
            needle.as_deref(),
            filter.as_deref(),
        )
    })
}

fn await_stop(
    child: &mut Child,
    watch: &Watch,
    log: &Log,
    program: &str,
    started: Instant,
) -> Result<Stop, String> {
    let deadline = started + Duration::from_secs(log.secs);
    let idle = Duration::from_secs(log.idle_secs);
    let mut seen = 0;
    let mut quiet_since = started;
    let stop = loop {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                return Err(format!("{program} exited with {status}"));
            }
            Ok(Some(_)) => break Stop::Exited,
            Ok(None) => {}
            Err(e) => return Err(format!("{program}: {e}")),
        }
        if watch.matched.load(Ordering::Relaxed) {
            break Stop::Matched;
        }
        let arrived = watch.bytes.load(Ordering::Relaxed);
        if arrived != seen {
            seen = arrived;
            quiet_since = Instant::now();
        }
        if !idle.is_zero() && quiet_since.elapsed() >= idle {
            break Stop::Quiet;
        }
        if Instant::now() >= deadline {
            break Stop::Deadline;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok(stop)
}

fn report(stop: Stop, log: &Log, started: Instant) -> Result<(), String> {
    let elapsed = started.elapsed().as_secs_f64();
    match stop {
        Stop::Matched => {
            eprintln!(
                "log: saw {:?} after {elapsed:.1} s",
                log.until.as_deref().unwrap_or("")
            );
            Ok(())
        }
        Stop::Quiet => {
            eprintln!("log: quiet for {} s after {elapsed:.1} s", log.idle_secs);
            unanswered(log.until.as_deref())
        }
        Stop::Deadline => {
            eprintln!("log: reached {} s", log.secs);
            unanswered(log.until.as_deref())
        }
        Stop::Exited => unanswered(log.until.as_deref()),
    }
}

fn unanswered(until: Option<&str>) -> Result<(), String> {
    match until {
        Some(text) => Err(format!("nothing matched {text:?}")),
        None => Ok(()),
    }
}

/// Everything lands in `--out`; the console keeps only the lines that were asked for. A line
/// matching `--until` is always shown — it is the evidence the capture stopped for.
fn tee(
    mut source: impl Read,
    sink: &mut Option<std::fs::File>,
    watch: &Watch,
    until: Option<&[u8]>,
    filter: Option<&[u8]>,
) {
    let mut buffer = [0u8; 4096];
    let mut pending = Vec::new();
    loop {
        let Ok(read) = source.read(&mut buffer) else {
            return;
        };
        if read == 0 {
            return;
        }
        let chunk = &buffer[..read];
        if let Some(file) = sink.as_mut() {
            let _ = file.write_all(chunk);
        }
        watch.bytes.fetch_add(read as u64, Ordering::Relaxed);
        pending.extend_from_slice(chunk);
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            emit(&line, watch, until, filter, true);
        }
        // A board that never ends a line must not grow this buffer without bound.
        if pending.len() > 4096 {
            let line = core::mem::take(&mut pending);
            emit(&line, watch, until, filter, true);
        }
    }
}

/// Lines, not chunks, so a needle split across two reads still lands in one line. `show`
/// false still scans — that is how a `tail` matches `--until` in lines it does not print.
fn emit(line: &[u8], watch: &Watch, until: Option<&[u8]>, filter: Option<&[u8]>, show: bool) {
    let folded = line.to_ascii_lowercase();
    let found = |needle: &[u8]| folded.windows(needle.len()).any(|window| window == needle);
    let wanted = until.is_some_and(found);
    if wanted {
        watch.matched.store(true, Ordering::Relaxed);
    }
    if !show || (filter.is_some_and(|text| !found(text)) && !wanted) {
        return;
    }
    let mut console = std::io::stdout();
    let _ = console.write_all(line);
    if !line.ends_with(b"\n") {
        let _ = console.write_all(b"\n");
    }
    let _ = console.flush();
}

fn espflash(args: &[String]) -> Result<(), String> {
    let status = Command::new("espflash")
        .args(args)
        .env("ESPFLASH_SKIP_UPDATE_CHECK", "true")
        .status()
        .map_err(|e| format!("espflash: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("espflash exited with {status}"))
    }
}

/// The port list is read from espflash's own text rather than re-derived from USB ids: its
/// format is the one the commands above already accept.
#[cfg(test)]
mod tests {
    use super::*;

    fn ports(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_call_out_lines_stay_and_tty_duplicates_go() {
        let listed = listed_ports(
            "/dev/cu.usbmodem14201   1001:303A  Espressif\n\
             /dev/tty.usbmodem14201  1001:303A  Espressif\n\
             /dev/cu.usbmodem1442301 1001:303A  Espressif\n",
        );
        assert_eq!(
            listed,
            ports(&["/dev/cu.usbmodem14201", "/dev/cu.usbmodem1442301"])
        );
    }

    #[test]
    fn a_host_without_callout_ports_keeps_what_it_has() {
        let listed = listed_ports("/dev/ttyUSB0 1001:303A Espressif\n");
        assert_eq!(listed, ports(&["/dev/ttyUSB0"]));
    }

    #[test]
    fn an_explicit_port_wins_over_the_list() {
        assert_eq!(
            pick_port(Some("/dev/cu.usbmodem1"), &ports(&["/dev/cu.usbmodem2"])).unwrap(),
            "/dev/cu.usbmodem1"
        );
    }

    #[test]
    fn one_board_is_used_and_two_are_refused() {
        assert_eq!(
            pick_port(None, &ports(&["/dev/cu.usbmodem1"])).unwrap(),
            "/dev/cu.usbmodem1"
        );
        let error =
            pick_port(None, &ports(&["/dev/cu.usbmodem1", "/dev/cu.usbmodem2"])).unwrap_err();
        assert!(error.contains("IOT_PORT"), "{error}");
        assert!(pick_port(None, &[]).unwrap_err().contains("plug one in"));
    }

    #[test]
    fn the_flash_line_names_the_chip_its_reset_and_the_image() {
        let flash = Flash {
            board: Board::S3,
            elf: PathBuf::from("target/vanling"),
            flash_size: Some("16mb".into()),
            partition_table: Some(PathBuf::from("partitions/s3.csv")),
            after: None,
            monitor: false,
        };
        assert_eq!(
            flash_args(&flash, "/dev/cu.usbmodem1"),
            [
                "flash",
                "--chip",
                "esp32s3",
                "-a",
                "watchdog-reset",
                "--port",
                "/dev/cu.usbmodem1",
                "--flash-size",
                "16mb",
                "--partition-table",
                "partitions/s3.csv",
                "target/vanling",
            ]
        );
        let c6 = Flash {
            board: Board::C6,
            flash_size: None,
            partition_table: None,
            after: Some("hard-reset".into()),
            monitor: true,
            ..flash
        };
        let args = flash_args(&c6, "p");
        assert!(args.windows(2).any(|pair| pair == ["--chip", "esp32c6"]));
        assert!(args.windows(2).any(|pair| pair == ["-a", "hard-reset"]));
        assert!(args.contains(&"--monitor".to_string()));
        assert_eq!(args.last().unwrap(), "target/vanling");
    }

    #[test]
    fn a_capture_resets_by_default_and_does_not_ask_espflash_when_it_must_not() {
        let log = Log {
            board: Board::S3,
            secs: 20,
            idle_secs: 5,
            until: None,
            grep: None,
            out: None,
            after: None,
            no_reset: false,
        };
        let args = monitor_args(&log, "/dev/cu.usbmodem1");
        assert!(args.contains(&"--non-interactive".to_string()));
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--after", "watchdog-reset"])
        );
        assert!(!args.contains(&"--no-reset".to_string()));

        // A passive capture must never reach espflash: its stub stops the application.
        assert_eq!(plain_args("/dev/cu.usbmodem1"), ["/dev/cu.usbmodem1"]);
    }

    #[test]
    fn a_wanted_line_is_matched_within_one_line() {
        let watch = Watch::default();
        emit(b"boot\n=== PA\n", &watch, Some(b"panic"), None, true);
        assert!(!watch.matched.load(Ordering::Relaxed));
        emit(b"=== PANIC ===\n", &watch, Some(b"panic"), None, true);
        assert!(watch.matched.load(Ordering::Relaxed));
    }

    #[test]
    fn a_filter_keeps_the_quiet_lines_off_the_console_but_still_matches_until() {
        let watch = Watch::default();
        emit(
            b"nothing to see\n",
            &watch,
            Some(b"panic"),
            Some(b"panic"),
            true,
        );
        assert!(!watch.matched.load(Ordering::Relaxed));
        // The wanted line is shown even when it misses the filter.
        emit(
            b"=== PANIC ===\n",
            &watch,
            Some(b"panic"),
            Some(b"camera"),
            true,
        );
        assert!(watch.matched.load(Ordering::Relaxed));
    }

    #[test]
    fn a_capture_without_its_wanted_line_fails() {
        let log = Log {
            board: Board::S3,
            secs: 20,
            idle_secs: 5,
            until: Some("PANIC".into()),
            grep: None,
            out: None,
            after: None,
            no_reset: false,
        };
        assert!(
            unanswered(log.until.as_deref())
                .unwrap_err()
                .contains("PANIC")
        );
        assert!(unanswered(None).is_ok());
    }

    #[test]
    fn the_reset_line_names_the_chips_own_reset() {
        assert_eq!(
            reset_args(Board::C6, "p")[3..5].to_vec(),
            ["-a", "hard-reset"]
        );
        assert_eq!(
            reset_args(Board::S3, "p")[3..5].to_vec(),
            ["-a", "watchdog-reset"]
        );
    }

    #[test]
    fn a_flash_without_its_image_never_reaches_the_port() {
        let run = Flash {
            board: Board::S3,
            elf: PathBuf::from("/nonexistent/vanling"),
            flash_size: None,
            partition_table: None,
            after: None,
            monitor: false,
        };
        let error = flash(&run, Some("p")).unwrap_err();
        assert!(error.contains("missing"), "{error}");
    }
}
