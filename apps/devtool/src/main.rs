//! Bounded host commands: wait for a condition, run with a deadline, follow a file,
//! replace exact text, map changes to checks, scan for forbidden patterns, and keep
//! `.en.md` source hashes honest.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};

mod affected;
mod docs;
mod glob;
mod replace;
mod run;
mod scan;
mod tail;
mod text;
mod wait;

#[derive(Parser)]
#[command(
    name = "devtool",
    version,
    about = "Bounded, early-exiting commands for humans and agents",
    after_help = "Examples:\n  \
        devtool wait http http://127.0.0.1:3000/ --timeout 120s\n  \
        devtool run --timeout 300s --grep error --context 2 --max-lines 80 -- cargo test\n  \
        devtool tail /tmp/build.log --until Finished\n  \
        devtool replace --file src/lib.rs --old @/tmp/old.txt --new @/tmp/new.txt\n  \
        devtool affected --run\n  \
        devtool scan --changed\n  \
        devtool docs translation --write\n\n\
        Exit codes: 0 satisfied, 1 ran but not satisfied, 2 usage, 3 prerequisite, 124 deadline."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a command with a deadline, an idle stop, and an early-exit line.
    #[command(after_help = "Examples:\n  \
            devtool run --timeout 120s -- cargo test\n  \
            devtool run --until \"test result\" --idle 60s -- cargo test -- --nocapture\n  \
            devtool run --grep error --context 2 --max-lines 80 -- cargo build\n  \
            devtool run --json --timeout 600s -- moon run server-ui:test")]
    Run(run::RunArgs),
    /// Wait until a resource is ready.
    #[command(after_help = "Examples:\n  \
            devtool wait http http://127.0.0.1:3000/ --timeout 120s\n  \
            devtool wait tcp 127.0.0.1:3000 --timeout 120s\n  \
            devtool wait file /tmp/build.log --contains Finished\n  \
            devtool wait cmd -- curl -fsS http://127.0.0.1:3000/\n\n\
            Run `devtool wait <http|tcp|file|cmd> --help` for each kind's flags.")]
    Wait {
        #[command(subcommand)]
        what: wait::What,
    },
    /// Follow a file until a deadline, a quiet stretch, or a wanted line.
    #[command(after_help = "Examples:\n  \
            devtool tail /tmp/build.log --until Finished\n  \
            devtool tail /tmp/build.log --grep error --lines 0\n  \
            devtool tail /tmp/build.log --secs 60 --idle 0")]
    Tail(tail::TailArgs),
    /// Map the working tree's changed paths to the checks this repository requires.
    #[command(after_help = "Examples:\n  \
            devtool affected\n  \
            devtool affected --paths\n  \
            devtool affected --run --timeout 300s")]
    Affected(affected::AffectedArgs),
    /// Scan files for forbidden patterns from a JSON rule file.
    #[command(after_help = "Examples:\n  \
            devtool scan --changed\n  \
            devtool scan --root apps/server\n  \
            devtool scan --rules apps/devtool/rules.json --root apps/iot")]
    Scan(scan::ScanArgs),
    /// Replace exact text, refusing absent or ambiguous patterns.
    #[command(after_help = "Examples:\n  \
            devtool replace --file src/lib.rs --old \"old call\" --new \"new call\"\n  \
            devtool replace --file src/lib.rs --old @/tmp/old.txt --new @/tmp/new.txt --all\n  \
            devtool replace --glob 'tests/**/*.tsx' --old @old.txt --new @new.txt --expect 3 --dry-run")]
    Replace(replace::ReplaceArgs),
    /// Documentation bookkeeping.
    #[command(after_help = "Examples:\n  \
            devtool docs translation\n  \
            devtool docs translation --write")]
    Docs {
        #[command(subcommand)]
        what: docs::What,
    },
}

/// A monotonic deadline shared by the waiting and tailing commands.
pub struct Deadline {
    started: Instant,
    timeout: Duration,
}

impl Deadline {
    pub fn new(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            timeout,
        }
    }

    pub fn expired(&self) -> bool {
        self.started.elapsed() >= self.timeout
    }

    pub fn sleep(&self, interval: Duration) {
        std::thread::sleep(interval.min(self.remaining()));
    }

    pub fn remaining(&self) -> Duration {
        self.timeout.saturating_sub(self.started.elapsed())
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }
}

#[cfg(test)]
pub fn scratch(prefix: &str, name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("devtool-{prefix}-{}-{name}", std::process::id()))
}

/// Why a command stopped short of success.
#[derive(Debug)]
pub enum Failure {
    /// The command line was wrong.
    Usage(String),
    /// Something the command needs is not there.
    Missing(String),
    /// The deadline passed first.
    Deadline(String),
}

impl Failure {
    pub fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    pub fn missing(message: impl Into<String>) -> Self {
        Self::Missing(message.into())
    }

    pub fn deadline(message: impl Into<String>) -> Self {
        Self::Deadline(message.into())
    }

    pub fn code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Missing(_) => 3,
            Self::Deadline(_) => 124,
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(message) | Self::Missing(message) | Self::Deadline(message) => {
                formatter.write_str(message)
            }
        }
    }
}

pub fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Run(args) => run::run(args),
        Command::Wait { what } => wait::run(what),
        Command::Tail(args) => tail::tail(args),
        Command::Affected(args) => affected::run(args),
        Command::Scan(args) => scan::run(args),
        Command::Replace(args) => replace::replace(args),
        Command::Docs { what } => docs::run(what),
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("devtool: {error}");
            ExitCode::from(error.code())
        }
    }
}

/// `120`, `120s`, `500ms`, `2m`; a bare number is seconds.
pub fn duration(text: &str) -> Result<Duration, Failure> {
    let text = text.trim();
    let (number, scale) = if let Some(rest) = text.strip_suffix("ms") {
        (rest, 0.001)
    } else if let Some(rest) = text.strip_suffix('s') {
        (rest, 1.0)
    } else if let Some(rest) = text.strip_suffix('m') {
        (rest, 60.0)
    } else {
        (text, 1.0)
    };
    let value: f64 = number
        .parse()
        .map_err(|_| Failure::usage(format!("{text}: not a duration (try 120s, 750ms, 2m)")))?;
    if !value.is_finite() || value < 0.0 {
        return Err(Failure::usage(format!("{text}: not a duration")));
    }
    Ok(Duration::from_secs_f64(value * scale))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn every_subcommand_shows_examples() {
        let mut command = Cli::command();
        command.build();
        assert!(command.render_help().to_string().contains("Examples:"));
        for sub in command.get_subcommands() {
            if sub.get_name() == "help" {
                continue;
            }
            let mut cmd = sub.clone();
            cmd.build();
            assert!(
                cmd.render_help().to_string().contains("Examples:"),
                "{} has no examples",
                sub.get_name()
            );
            for nested in sub.get_subcommands() {
                if nested.get_name() == "help" {
                    continue;
                }
                let mut cmd = nested.clone();
                cmd.build();
                assert!(
                    cmd.render_help().to_string().contains("Examples:"),
                    "{} {} has no examples",
                    sub.get_name(),
                    nested.get_name()
                );
            }
        }
    }
}
