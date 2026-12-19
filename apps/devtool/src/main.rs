//! Bounded host commands: wait for a condition, run with a deadline, follow a file,
//! replace exact text, map changes to checks, scan for forbidden patterns, and keep
//! `.en.md` source hashes honest.

use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};

mod affected;
mod docs;
mod glob;
mod replace;
mod run;
mod scan;
mod tail;
mod wait;

#[derive(Parser)]
#[command(
    name = "devtool",
    version,
    about = "Bounded, early-exiting commands for humans and agents",
    after_help = "Exit codes: 0 satisfied, 1 ran but not satisfied, 2 usage, 3 prerequisite, 124 deadline."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a command with a deadline, an idle stop, and an early-exit line.
    ///
    /// `devtool run --timeout 120s -- cargo test`
    Run(run::RunArgs),
    /// Wait until a resource is ready.
    ///
    /// `devtool wait http http://127.0.0.1:3000/`
    Wait {
        #[command(subcommand)]
        what: wait::What,
    },
    /// Follow a file until a deadline, a quiet stretch, or a wanted line.
    ///
    /// `devtool tail /tmp/build.log --until Finished`
    Tail(tail::TailArgs),
    /// Map the working tree's changed paths to the checks this repository requires.
    ///
    /// `devtool affected --run`
    Affected(affected::AffectedArgs),
    /// Scan files for forbidden patterns from a JSON rule file.
    ///
    /// `devtool scan --rules apps/devtool/rules.json`
    Scan(scan::ScanArgs),
    /// Replace exact text, refusing absent or ambiguous patterns.
    ///
    /// `devtool replace --glob 'tests/**/*.tsx' --old @old.txt --new @new.txt --expect 3`
    Replace(replace::ReplaceArgs),
    /// Documentation bookkeeping.
    Docs {
        #[command(subcommand)]
        what: docs::What,
    },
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
