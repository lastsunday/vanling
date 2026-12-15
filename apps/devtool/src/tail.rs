//! Follow a file — a build's output, a log someone else appends to — with the same three
//! stops as a serial capture: the deadline, a quiet stretch, and the line asked for.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::Failure;

#[derive(clap::Args)]
pub struct TailArgs {
    pub path: PathBuf,
    /// Lines to show from what the file already holds (0 for none).
    #[arg(long, default_value_t = 10)]
    pub lines: usize,
    /// Hard cap.
    #[arg(long, default_value_t = 1800)]
    pub secs: u64,
    /// Stop after this many quiet seconds (0 waits it out).
    #[arg(long, default_value_t = 30)]
    pub idle: u64,
    /// Stop at the first line containing this text (case-insensitive).
    #[arg(long)]
    pub until: Option<String>,
    /// Keep only matching lines on the console (case-insensitive).
    #[arg(long)]
    pub grep: Option<String>,
}

enum Stop {
    Matched,
    Quiet,
    Deadline,
}

#[derive(Default)]
struct Watch {
    matched: AtomicBool,
}

pub fn tail(args: TailArgs) -> Result<u8, Failure> {
    let needle = args
        .until
        .as_ref()
        .map(|text| text.to_ascii_lowercase().into_bytes());
    let filter = args
        .grep
        .as_ref()
        .map(|text| text.to_ascii_lowercase().into_bytes());
    let watch = Watch::default();
    let started = Instant::now();
    let deadline = started + Duration::from_secs(args.secs);
    let idle = Duration::from_secs(args.idle);

    let mut offset = 0;
    if let Ok(existing) = std::fs::read(&args.path) {
        offset = existing.len() as u64;
        let pieces: Vec<&[u8]> = existing.split(|byte| *byte == b'\n').collect();
        let total = if existing.ends_with(b"\n") {
            pieces.len() - 1
        } else {
            pieces.len()
        };
        let shown_from = total.saturating_sub(args.lines);
        for (index, line) in pieces[..total].iter().enumerate() {
            emit(
                line,
                &watch,
                needle.as_deref(),
                filter.as_deref(),
                index >= shown_from,
            );
        }
        if watch.matched.load(Ordering::Relaxed) {
            eprintln!(
                "tail: saw {:?} in what was already there",
                args.until.as_deref().unwrap_or("")
            );
            return Ok(0);
        }
    }

    let mut quiet_since = Instant::now();
    let mut pending = Vec::new();
    let stop = loop {
        let mut grew = false;
        if let Ok(mut file) = std::fs::File::open(&args.path) {
            let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
            if len > offset && file.seek(SeekFrom::Start(offset)).is_ok() {
                let mut chunk = Vec::new();
                if file.read_to_end(&mut chunk).is_ok() {
                    offset += chunk.len() as u64;
                    pending.extend_from_slice(&chunk);
                    grew = true;
                }
            }
        }
        if grew {
            quiet_since = Instant::now();
        }
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();
            emit(
                &line[..line.len() - 1],
                &watch,
                needle.as_deref(),
                filter.as_deref(),
                true,
            );
        }
        if watch.matched.load(Ordering::Relaxed) {
            break Stop::Matched;
        }
        if !idle.is_zero() && quiet_since.elapsed() >= idle {
            break Stop::Quiet;
        }
        if Instant::now() >= deadline {
            break Stop::Deadline;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if !pending.is_empty() {
        emit(&pending, &watch, needle.as_deref(), filter.as_deref(), true);
    }

    let elapsed = started.elapsed().as_secs_f64();
    match stop {
        Stop::Matched => {
            eprintln!(
                "tail: saw {:?} after {elapsed:.1} s",
                args.until.as_deref().unwrap_or("")
            );
            Ok(0)
        }
        Stop::Quiet => {
            eprintln!("tail: quiet for {} s after {elapsed:.1} s", args.idle);
            unanswered(args.until.as_deref())
        }
        Stop::Deadline => {
            eprintln!("tail: reached {} s", args.secs);
            unanswered(args.until.as_deref())
        }
    }
}

fn unanswered(until: Option<&str>) -> Result<u8, Failure> {
    match until {
        Some(text) => Err(Failure::deadline(format!("nothing matched {text:?}"))),
        None => Ok(0),
    }
}

fn emit(line: &[u8], watch: &Watch, until: Option<&[u8]>, filter: Option<&[u8]>, show: bool) {
    let folded = line.to_ascii_lowercase();
    let found = |needle: &[u8]| {
        needle.is_empty() || folded.windows(needle.len()).any(|window| window == needle)
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("devtool-tail-{}-{name}", std::process::id()))
    }

    fn run(
        path: &std::path::Path,
        lines: usize,
        secs: u64,
        until: Option<&str>,
    ) -> Result<u8, Failure> {
        tail(TailArgs {
            path: path.to_path_buf(),
            lines,
            secs,
            idle: 5,
            until: until.map(str::to_string),
            grep: None,
        })
    }

    #[test]
    fn a_line_above_the_window_still_matches() {
        let path = scratch("whole");
        std::fs::write(&path, "first\nsecond\nthird\n").unwrap();
        let result = run(&path, 1, 5, Some("FIRST"));
        let _ = std::fs::remove_file(&path);
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn a_file_that_grows_after_the_start_is_followed() {
        let path = scratch("grows");
        std::fs::write(&path, "compiling\n").unwrap();
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                let mut file = std::fs::OpenOptions::new()
                    .append(true)
                    .open(&path)
                    .unwrap();
                file.write_all(b"flashing has completed\n").unwrap();
            })
        };
        let result = run(&path, 0, 10, Some("Flashing has completed"));
        writer.join().unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn a_missing_line_is_a_deadline() {
        let path = scratch("miss");
        std::fs::write(&path, "nothing to see\n").unwrap();
        let error = run(&path, 10, 0, Some("Flashing has completed")).unwrap_err();
        let _ = std::fs::remove_file(&path);
        assert_eq!(error.code(), 124);
    }

    #[test]
    fn a_filter_keeps_quiet_lines_off_but_still_matches_until() {
        let watch = Watch::default();
        emit(
            b"nothing to see\n",
            &watch,
            Some(b"panic"),
            Some(b"panic"),
            true,
        );
        assert!(!watch.matched.load(Ordering::Relaxed));
        emit(
            b"=== PANIC ===\n",
            &watch,
            Some(b"panic"),
            Some(b"camera"),
            true,
        );
        assert!(watch.matched.load(Ordering::Relaxed));
    }
}
