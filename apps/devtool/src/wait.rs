//! One-shot waiting: the caller blocks here instead of polling from the shell.

use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::Failure;

#[derive(clap::Subcommand)]
pub enum What {
    /// Wait for an HTTP status (GET unless --head).
    ///
    /// `devtool wait http http://127.0.0.1:4200/ --timeout 120s`
    Http(HttpArgs),
    /// Wait for a TCP connect.
    ///
    /// `devtool wait tcp 127.0.0.1:3000 --timeout 120s`
    Tcp(TcpArgs),
    /// Wait for a file to exist and stop growing; --invert waits for it to go.
    ///
    /// `devtool wait file /tmp/build.log --stable 750ms`
    File(FileArgs),
    /// Wait for a command to exit 0.
    ///
    /// `devtool wait cmd -- curl -fsS http://127.0.0.1:3000/`
    Cmd(CmdArgs),
}

#[derive(clap::Args)]
pub struct CommonArgs {
    /// Give up after this long, e.g. 60s, 2m.
    #[arg(long, default_value = "60s")]
    pub timeout: String,
    /// Time between attempts.
    #[arg(long, default_value = "250ms")]
    pub interval: String,
    /// Print one JSON summary on stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(clap::Args)]
pub struct HttpArgs {
    pub url: String,
    /// Accepted statuses: 200-399, 200,204, 500.
    #[arg(long, default_value = "200-399")]
    pub status_codes: String,
    /// Use HEAD; a dev server may answer it with 404.
    #[arg(long)]
    pub head: bool,
    #[command(flatten)]
    pub common: CommonArgs,
}

#[derive(clap::Args)]
pub struct TcpArgs {
    /// host:port
    pub target: String,
    #[command(flatten)]
    pub common: CommonArgs,
}

#[derive(clap::Args)]
pub struct FileArgs {
    pub path: PathBuf,
    /// Wait for the size to hold still this long (ignored with --contains/--invert).
    #[arg(long, default_value = "750ms")]
    pub stable: String,
    /// Wait until the file contains this text (case-insensitive).
    #[arg(long)]
    pub contains: Option<String>,
    /// Wait until the file is gone (or no longer contains --contains).
    #[arg(long)]
    pub invert: bool,
    #[command(flatten)]
    pub common: CommonArgs,
}

#[derive(clap::Args)]
pub struct CmdArgs {
    /// The command, after `--`.
    #[arg(last = true, required = true)]
    pub command: Vec<String>,
    #[command(flatten)]
    pub common: CommonArgs,
}

pub fn run(what: What) -> Result<u8, Failure> {
    match what {
        What::Http(args) => http(args),
        What::Tcp(args) => tcp(args),
        What::File(args) => file(args),
        What::Cmd(args) => command(args),
    }
}

struct Deadline {
    started: Instant,
    timeout: Duration,
}

impl Deadline {
    fn new(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            timeout,
        }
    }

    fn expired(&self) -> bool {
        self.started.elapsed() >= self.timeout
    }

    fn sleep(&self, interval: Duration) {
        let remaining = self.timeout.saturating_sub(self.started.elapsed());
        std::thread::sleep(interval.min(remaining));
    }
}

fn http(args: HttpArgs) -> Result<u8, Failure> {
    if !args.url.starts_with("http://") && !args.url.starts_with("https://") {
        return Err(Failure::usage(format!(
            "{}: needs an http:// or https:// URL",
            args.url
        )));
    }
    let accepted = statuses(&args.status_codes)?;
    let interval = crate::duration(&args.common.interval)?;
    let deadline = Deadline::new(crate::duration(&args.common.timeout)?);
    let resource = format!("http {}", args.url);
    let mut attempts = 0;
    loop {
        attempts += 1;
        let budget = deadline.timeout.saturating_sub(deadline.started.elapsed());
        if let Some(code) = probe_http(&args.url, args.head, budget)?
            && accepted
                .iter()
                .any(|&(low, high)| (low..=high).contains(&code))
        {
            return ready(
                &args.common,
                &resource,
                code.to_string(),
                &deadline,
                attempts,
            );
        }
        if deadline.expired() {
            return late(&args.common, &resource, &deadline, attempts);
        }
        deadline.sleep(interval);
    }
}

fn tcp(args: TcpArgs) -> Result<u8, Failure> {
    let interval = crate::duration(&args.common.interval)?;
    let deadline = Deadline::new(crate::duration(&args.common.timeout)?);
    let resource = format!("tcp {}", args.target);
    let mut attempts = 0;
    loop {
        attempts += 1;
        if probe_tcp(&args.target) {
            return ready(
                &args.common,
                &resource,
                "connected".into(),
                &deadline,
                attempts,
            );
        }
        if deadline.expired() {
            return late(&args.common, &resource, &deadline, attempts);
        }
        deadline.sleep(interval);
    }
}

fn file(args: FileArgs) -> Result<u8, Failure> {
    let interval = crate::duration(&args.common.interval)?;
    let stable = crate::duration(&args.stable)?;
    let deadline = Deadline::new(crate::duration(&args.common.timeout)?);
    let resource = format!("file {}", args.path.display());
    let needle = args.contains.as_ref().map(|text| text.to_ascii_lowercase());
    let mut settled: Option<(u64, Instant)> = None;
    let mut attempts = 0;
    loop {
        attempts += 1;
        if file_ready(&args, needle.as_deref(), stable, &mut settled) {
            return ready(
                &args.common,
                &resource,
                "present".into(),
                &deadline,
                attempts,
            );
        }
        if deadline.expired() {
            return late(&args.common, &resource, &deadline, attempts);
        }
        deadline.sleep(interval);
    }
}

fn command(args: CmdArgs) -> Result<u8, Failure> {
    let interval = crate::duration(&args.common.interval)?;
    let deadline = Deadline::new(crate::duration(&args.common.timeout)?);
    let resource = format!("cmd {}", args.command.join(" "));
    let mut attempts = 0;
    loop {
        attempts += 1;
        let status = Command::new(&args.command[0])
            .args(&args.command[1..])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|error| Failure::missing(format!("{}: {error}", args.command[0])))?;
        if status.success() {
            return ready(
                &args.common,
                &resource,
                "exit 0".into(),
                &deadline,
                attempts,
            );
        }
        if deadline.expired() {
            return late(&args.common, &resource, &deadline, attempts);
        }
        deadline.sleep(interval);
    }
}

fn ready(
    common: &CommonArgs,
    resource: &str,
    detail: String,
    deadline: &Deadline,
    attempts: u32,
) -> Result<u8, Failure> {
    let elapsed = deadline.started.elapsed();
    if common.json {
        println!(
            "{}",
            serde_json::json!({
                "type": "summary",
                "ok": true,
                "resource": resource,
                "detail": detail,
                "attempts": attempts,
                "elapsed_ms": elapsed.as_millis() as u64,
            })
        );
    } else {
        eprintln!(
            "wait: {resource} ready ({detail}) after {:.1}s, {attempts} attempt(s)",
            elapsed.as_secs_f64()
        );
    }
    Ok(0)
}

fn late(
    common: &CommonArgs,
    resource: &str,
    deadline: &Deadline,
    attempts: u32,
) -> Result<u8, Failure> {
    if common.json {
        println!(
            "{}",
            serde_json::json!({
                "type": "summary",
                "ok": false,
                "resource": resource,
                "attempts": attempts,
                "elapsed_ms": deadline.started.elapsed().as_millis() as u64,
            })
        );
    }
    Err(Failure::deadline(format!(
        "{resource} not ready after {:.1}s ({attempts} attempts)",
        deadline.timeout.as_secs_f64()
    )))
}

fn statuses(spec: &str) -> Result<Vec<(u16, u16)>, Failure> {
    let mut ranges = Vec::new();
    for part in spec
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let range = match part.split_once('-') {
            Some((low, high)) => {
                let low = low
                    .parse::<u16>()
                    .map_err(|_| Failure::usage(format!("{part}: not a status range")))?;
                let high = high
                    .parse::<u16>()
                    .map_err(|_| Failure::usage(format!("{part}: not a status range")))?;
                (low, high)
            }
            None => {
                let one = part
                    .parse::<u16>()
                    .map_err(|_| Failure::usage(format!("{part}: not a status code")))?;
                (one, one)
            }
        };
        ranges.push(range);
    }
    if ranges.is_empty() {
        return Err(Failure::usage("--status-codes is empty"));
    }
    Ok(ranges)
}

fn probe_http(url: &str, head: bool, budget: Duration) -> Result<Option<u16>, Failure> {
    let seconds = budget.as_secs_f64().clamp(0.5, 10.0);
    let mut command = Command::new("curl");
    command.args([
        "-sS",
        "-o",
        "/dev/null",
        "-w",
        "%{http_code}",
        "--connect-timeout",
        "3",
        "--max-time",
        &format!("{seconds:.1}"),
    ]);
    if head {
        command.arg("-I");
    }
    command.arg(url);
    let output = command
        .output()
        .map_err(|error| Failure::missing(format!("curl: {error}")))?;
    let code = String::from_utf8_lossy(&output.stdout).trim().parse().ok();
    Ok(code.filter(|code| *code != 0))
}

fn probe_tcp(target: &str) -> bool {
    let Ok(addresses) = target.to_socket_addrs() else {
        return false;
    };
    addresses
        .into_iter()
        .any(|address| TcpStream::connect_timeout(&address, Duration::from_secs(2)).is_ok())
}

fn file_ready(
    args: &FileArgs,
    needle: Option<&str>,
    stable: Duration,
    settled: &mut Option<(u64, Instant)>,
) -> bool {
    if args.invert {
        return match needle {
            Some(text) => !holds(&args.path, text),
            None => !args.path.exists(),
        };
    }
    if let Some(text) = needle {
        return holds(&args.path, text);
    }
    let Ok(meta) = std::fs::metadata(&args.path) else {
        *settled = None;
        return false;
    };
    if meta.len() == 0 {
        *settled = None;
        return false;
    }
    match *settled {
        Some((len, since)) if len == meta.len() => since.elapsed() >= stable,
        _ => {
            *settled = Some((meta.len(), Instant::now()));
            false
        }
    }
}

fn holds(path: &Path, needle: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return false;
    }
    text.to_ascii_lowercase().contains(needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn common(timeout: &str) -> CommonArgs {
        CommonArgs {
            timeout: timeout.into(),
            interval: "20ms".into(),
            json: false,
        }
    }

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("devtool-wait-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_status_spec_covers_lists_and_ranges() {
        let ranges = statuses("200-204,301,404").unwrap();
        let accepts = |code: u16| {
            ranges
                .iter()
                .any(|&(low, high)| (low..=high).contains(&code))
        };
        assert!(accepts(200) && accepts(204) && accepts(301) && accepts(404));
        assert!(!accepts(500));
        assert!(statuses("nope").is_err());
    }

    #[test]
    fn a_file_that_appears_later_is_waited_for() {
        let path = scratch("appears");
        let _ = std::fs::remove_file(&path);
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(120));
                std::fs::write(&path, b"done\n").unwrap();
            })
        };
        let args = FileArgs {
            path: path.clone(),
            stable: "20ms".into(),
            contains: None,
            invert: false,
            common: common("5s"),
        };
        let result = file(args);
        writer.join().unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn contains_reads_what_is_already_there() {
        let path = scratch("contains");
        std::fs::write(&path, b"build Finished\n").unwrap();
        let args = FileArgs {
            path: path.clone(),
            stable: "20ms".into(),
            contains: Some("finished".into()),
            invert: false,
            common: common("1s"),
        };
        let result = file(args);
        let _ = std::fs::remove_file(&path);
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn invert_waits_for_the_file_to_go() {
        let path = scratch("gone");
        std::fs::write(&path, b"here\n").unwrap();
        let args = FileArgs {
            path: path.clone(),
            stable: "20ms".into(),
            contains: None,
            invert: true,
            common: common("300ms"),
        };
        let result = file(args);
        let _ = std::fs::remove_file(&path);
        assert_eq!(result.unwrap_err().code(), 124);
    }

    #[test]
    fn a_command_is_retried_until_it_succeeds() {
        let args = CmdArgs {
            command: vec!["sh".into(), "-c".into(), "exit 0".into()],
            common: common("1s"),
        };
        assert_eq!(command(args).unwrap(), 0);
        let failing = CmdArgs {
            command: vec!["sh".into(), "-c".into(), "exit 1".into()],
            common: common("200ms"),
        };
        assert_eq!(command(failing).unwrap_err().code(), 124);
    }

    #[test]
    fn a_missing_command_is_a_prerequisite_failure_not_a_timeout() {
        let args = CmdArgs {
            command: vec!["devtool-no-such-command".into()],
            common: common("200ms"),
        };
        assert_eq!(command(args).unwrap_err().code(), 3);
    }

    #[test]
    fn a_listening_port_is_ready() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let args = TcpArgs {
            target: address.to_string(),
            common: common("1s"),
        };
        assert_eq!(tcp(args).unwrap(), 0);
    }

    #[test]
    fn an_http_status_inside_the_range_is_ready() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        });
        let args = HttpArgs {
            url: format!("http://{address}/"),
            status_codes: "200-399".into(),
            head: false,
            common: common("5s"),
        };
        let result = http(args);
        server.join().unwrap();
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn a_plain_file_must_stop_growing() {
        let path = scratch("stable");
        let mut handle = std::fs::File::create(&path).unwrap();
        handle.write_all(b"one\n").unwrap();
        drop(handle);
        let args = FileArgs {
            path: path.clone(),
            stable: "80ms".into(),
            contains: None,
            invert: false,
            common: common("2s"),
        };
        let result = file(args);
        let _ = std::fs::remove_file(&path);
        assert!(result.is_ok(), "{result:?}");
    }
}
