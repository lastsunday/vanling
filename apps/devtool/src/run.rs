//! Bounded execution: a deadline, an optional idle stop, an early-exit line, and a
//! process group so a timeout takes the children with it.

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;

use crate::Failure;

#[derive(clap::Args)]
pub struct RunArgs {
    /// Hard deadline, e.g. 120s, 2m, 500ms.
    #[arg(long, default_value = "120s")]
    pub timeout: String,
    /// Grace between SIGTERM and SIGKILL.
    #[arg(long, default_value = "2s")]
    pub kill_after: String,
    /// Treat this much silence as a hang (0 disables).
    #[arg(long, default_value = "0")]
    pub idle: String,
    /// Stop as soon as a line contains this text (case-insensitive).
    #[arg(long)]
    pub until: Option<String>,
    /// Echo only lines containing this text (case-insensitive).
    #[arg(long)]
    pub grep: Option<String>,
    /// Full output; defaults to `.devtool/run-<pid>.log`.
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Bytes echoed before output is truncated; the file keeps everything.
    #[arg(long, default_value_t = 65536)]
    pub max_bytes: usize,
    /// Emit one JSON summary on stderr.
    #[arg(long)]
    pub json: bool,
    /// The command, after `--`.
    #[arg(last = true, required = true)]
    pub command: Vec<String>,
}

enum Stop {
    Exited,
    Matched,
    Idle,
    Deadline,
}

struct Output {
    sink: std::fs::File,
    path: PathBuf,
    max_bytes: usize,
    echoed: usize,
    truncated: bool,
}

impl Output {
    fn new(out: Option<PathBuf>, max_bytes: usize) -> Result<Self, Failure> {
        let path = out
            .unwrap_or_else(|| PathBuf::from(format!(".devtool/run-{}.log", std::process::id())));
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)
                .map_err(|error| Failure::missing(format!("{}: {error}", parent.display())))?;
        }
        let sink = std::fs::File::create(&path)
            .map_err(|error| Failure::missing(format!("{}: {error}", path.display())))?;
        Ok(Self {
            sink,
            path,
            max_bytes,
            echoed: 0,
            truncated: false,
        })
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.sink
            .write_all(bytes)
            .map_err(|error| Failure::missing(format!("{}: {error}", self.path.display())))
    }

    fn echo(&mut self, line: &[u8], show: bool) {
        if !show || self.truncated {
            return;
        }
        if self.echoed + line.len() + 1 > self.max_bytes {
            self.truncated = true;
            return;
        }
        let mut stdout = std::io::stdout();
        let _ = stdout.write_all(line);
        let _ = stdout.write_all(b"\n");
        let _ = stdout.flush();
        self.echoed += line.len() + 1;
    }
}

pub fn run(args: RunArgs) -> Result<u8, Failure> {
    let timeout = crate::duration(&args.timeout)?;
    let kill_after = crate::duration(&args.kill_after)?;
    let idle = crate::duration(&args.idle)?;
    let needle = args
        .until
        .as_ref()
        .map(|text| text.to_ascii_lowercase().into_bytes());
    let filter = args
        .grep
        .as_ref()
        .map(|text| text.to_ascii_lowercase().into_bytes());
    let mut output = Output::new(args.out.clone(), args.max_bytes)?;

    let mut child = Command::new(&args.command[0])
        .args(&args.command[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|error| Failure::missing(format!("{}: {error}", args.command[0])))?;
    let pid = child.id() as i32;
    let (sender, receiver) = channel::<Vec<u8>>();
    pump(
        child.stdout.take().expect("stdout is piped"),
        sender.clone(),
    );
    pump(child.stderr.take().expect("stderr is piped"), sender);

    let started = Instant::now();
    let mut last_output = started;
    let mut pending = Vec::new();
    let mut matched = false;
    let mut exit = 0;
    let stop = loop {
        match receiver.recv_timeout(Duration::from_millis(20)) {
            Ok(chunk) => {
                output.write(&chunk)?;
                last_output = Instant::now();
                pending.extend_from_slice(&chunk);
                matched |= drain(
                    &mut pending,
                    &mut output,
                    needle.as_deref(),
                    filter.as_deref(),
                );
                if matched {
                    break Stop::Matched;
                }
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                exit = child
                    .wait()
                    .ok()
                    .and_then(|status| status.code())
                    .unwrap_or(1);
                break Stop::Exited;
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                exit = status.code().unwrap_or(1);
                break Stop::Exited;
            }
            Ok(None) => {}
            Err(error) => return Err(Failure::missing(format!("wait: {error}"))),
        }
        if !idle.is_zero() && last_output.elapsed() >= idle {
            break Stop::Idle;
        }
        if started.elapsed() >= timeout {
            break Stop::Deadline;
        }
    };

    if !matches!(stop, Stop::Exited) {
        terminate(&mut child, pid, kill_after);
    }
    drain_rest(&receiver, &mut output, &mut pending);
    matched |= drain(
        &mut pending,
        &mut output,
        needle.as_deref(),
        filter.as_deref(),
    );
    if !pending.is_empty() {
        let line = std::mem::take(&mut pending);
        let show = wanted(&line, filter.as_deref(), needle.as_deref());
        output.echo(&line, show);
    }
    let _ = child.wait();

    let elapsed = started.elapsed().as_secs_f64();
    let name = args.command.join(" ");
    if output.truncated {
        eprintln!(
            "devtool: console output stopped at {} B; read {} or raise --max-bytes",
            output.max_bytes,
            output.path.display()
        );
    }
    let code = match stop {
        Stop::Exited if needle.is_some() && !matched => {
            eprintln!(
                "devtool: {name} exited {exit} before the --until line ({elapsed:.1}s), full log {}",
                output.path.display()
            );
            1
        }
        Stop::Exited => {
            if exit != 0 {
                eprintln!(
                    "devtool: {name} failed (exit {exit}, {elapsed:.1}s), full log {}",
                    output.path.display()
                );
            }
            exit
        }
        Stop::Matched => {
            eprintln!("devtool: {name} matched --until after {elapsed:.1}s");
            0
        }
        Stop::Idle => {
            eprintln!(
                "devtool: {name} silent for {:.1}s, stopped, full log {}",
                idle.as_secs_f64(),
                output.path.display()
            );
            124
        }
        Stop::Deadline => {
            eprintln!(
                "devtool: {name} timed out after {elapsed:.1}s, full log {}",
                output.path.display()
            );
            124
        }
    };
    if args.json {
        eprintln!(
            "{}",
            serde_json::json!({
                "type": "summary",
                "ok": code == 0,
                "code": code,
                "elapsed_ms": started.elapsed().as_millis() as u64,
                "truncated": output.truncated,
                "path": output.path.display().to_string(),
            })
        );
    }
    Ok(code.clamp(0, 255) as u8)
}

fn pump(mut pipe: impl Read + Send + 'static, sender: Sender<Vec<u8>>) {
    std::thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) | Err(_) => return,
                Ok(read) => {
                    if sender.send(buffer[..read].to_vec()).is_err() {
                        return;
                    }
                }
            }
        }
    });
}

fn drain(
    pending: &mut Vec<u8>,
    output: &mut Output,
    until: Option<&[u8]>,
    filter: Option<&[u8]>,
) -> bool {
    let mut matched = false;
    while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
        let line: Vec<u8> = pending.drain(..=end).collect();
        let body = &line[..line.len() - 1];
        let wanted = wanted(body, filter, until);
        if until.is_some_and(|needle| contains(body, needle)) {
            matched = true;
        }
        output.echo(body, wanted);
    }
    matched
}

fn wanted(line: &[u8], filter: Option<&[u8]>, until: Option<&[u8]>) -> bool {
    until.is_some_and(|needle| contains(line, needle))
        || filter.is_none_or(|needle| contains(line, needle))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack
        .to_ascii_lowercase()
        .windows(needle.len())
        .any(|window| window == needle)
}

fn drain_rest(receiver: &Receiver<Vec<u8>>, output: &mut Output, pending: &mut Vec<u8>) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match receiver.recv_timeout(Duration::from_millis(20)) {
            Ok(chunk) => {
                let _ = output.write(&chunk);
                pending.extend_from_slice(&chunk);
            }
            Err(RecvTimeoutError::Timeout) => {
                if Instant::now() >= deadline {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn terminate(child: &mut std::process::Child, pid: i32, grace: Duration) {
    let _ = killpg(Pid::from_raw(pid), Signal::SIGTERM);
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = killpg(Pid::from_raw(pid), Signal::SIGKILL);
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("devtool-run-{}-{name}", std::process::id()))
    }

    fn args(command: &[&str], timeout: &str) -> RunArgs {
        RunArgs {
            timeout: timeout.into(),
            kill_after: "200ms".into(),
            idle: "0".into(),
            until: None,
            grep: None,
            out: Some(scratch("log")),
            max_bytes: 65536,
            json: false,
            command: command.iter().map(|part| part.to_string()).collect(),
        }
    }

    #[test]
    fn a_zero_exit_passes_through() {
        let code = run(args(&["sh", "-c", "echo hello; exit 0"], "5s")).unwrap();
        assert_eq!(code, 0);
    }

    #[test]
    fn a_child_exit_code_is_kept() {
        let code = run(args(&["sh", "-c", "exit 7"], "5s")).unwrap();
        assert_eq!(code, 7);
    }

    #[test]
    fn a_deadline_kills_the_group_and_returns_124() {
        let started = Instant::now();
        let code = run(args(&["sh", "-c", "sleep 5"], "300ms")).unwrap();
        assert_eq!(code, 124);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn until_returns_before_the_child_ends() {
        let started = Instant::now();
        let mut args = args(&["sh", "-c", "echo READY; sleep 5"], "10s");
        args.until = Some("ready".into());
        assert_eq!(run(args).unwrap(), 0);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_missing_command_is_a_prerequisite_failure() {
        let error = run(args(&["devtool-no-such-command"], "1s")).unwrap_err();
        assert_eq!(error.code(), 3);
    }

    #[test]
    fn an_until_that_never_shows_fails_the_run() {
        let mut args = args(&["sh", "-c", "exit 0"], "5s");
        args.until = Some("never".into());
        assert_eq!(run(args).unwrap(), 1);
    }

    #[test]
    fn a_lowercase_needle_matches_an_uppercase_line() {
        assert!(contains(b"READY", b"ready"));
        assert!(!contains(b"boot", b"panic"));
    }

    #[test]
    fn the_console_stops_at_the_byte_cap_while_the_file_keeps_everything() {
        let path = scratch("truncate");
        let mut output = Output::new(Some(path.clone()), 4).unwrap();
        output.write(b"hello\n").unwrap();
        output.echo(b"hello", true);
        assert!(output.truncated);
        assert_eq!(std::fs::read(&path).unwrap(), b"hello\n");
        let _ = std::fs::remove_file(path);
    }
}
