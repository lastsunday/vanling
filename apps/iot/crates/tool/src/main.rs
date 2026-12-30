//! Host-side tool for the IoT firmware.

use iot_core::drivers::media::ResourceTier;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use iot_tool::{device, elf, font, media, midi, pinyin, report};

struct Topic {
    key: &'static str,
    usage: &'static str,
    about: &'static str,
    examples: &'static [&'static str],
}

const TOPICS: &[Topic] = &[
    Topic {
        key: "font",
        usage: "font | font --from <bdf> | font --merge <bdf> --chars <list> [--allow-missing]",
        about: "rebuild the panel's glyph table.\nno flag re-cuts the built-in face; --from re-cuts a BDF; --merge adds glyphs.",
        examples: &[
            "font",
            "font --from path/to/font.bdf",
            "font --merge path/to/font.bdf extra.txt --allow-missing",
        ],
    },
    Topic {
        key: "midi",
        usage: "midi",
        about: "rebuild the sound catalogue's .mid files from the recipes.",
        examples: &["midi"],
    },
    Topic {
        key: "pinyin",
        usage: "pinyin --from <kMandarin.txt> [--freq <kHanyuPinlu.txt>]\n       iot-tool pinyin [--st <STCharacters.txt>] [--ts <TSCharacters.txt>]",
        about: "rebuild the IME table; --freq adds frequency order, --st/--ts the simplified/traditional maps.",
        examples: &[
            "pinyin --from kMandarin.txt",
            "pinyin --from kMandarin.txt --freq kHanyuPinlu.txt",
        ],
    },
    Topic {
        key: "ports",
        usage: "ports",
        about: "list the serial ports espflash can see.",
        examples: &["ports"],
    },
    Topic {
        key: "flash",
        usage: "flash <s3|c6> <elf> [--flash-size <size>] [--partition-table <csv>]\n       iot-tool flash [--after <reset>] [--monitor] [--port <port>]",
        about: "write an image to the board.\n--port, else $IOT_PORT, else the only attached board.",
        examples: &[
            "flash s3 path/to/vanling",
            "flash s3 --port /dev/cu.usbmodem0000 --after reset path/to/vanling",
            "flash c6 --monitor path/to/vanling",
        ],
    },
    Topic {
        key: "reset",
        usage: "reset <s3|c6> [--port <port>]",
        about: "reset the board.",
        examples: &["reset s3", "reset s3 --port /dev/cu.usbmodem0000"],
    },
    Topic {
        key: "log",
        usage: "log <s3|c6> [--secs <n>] [--idle <n>] [--until <text>] [--grep <text>]\n       iot-tool log [--out <file>] [--after <reset>|--no-reset] [--port <port>]",
        about: "read the serial port.\nstops at the first of --secs (hard cap), --idle quiet seconds (0 waits it out), or a\nline containing --until (case-insensitive; missing it fails the command). --grep\nkeeps only matching lines on the console, --out keeps everything; --no-reset reads\nthe port without the chip noticing, so traffic keeps flowing.",
        examples: &[
            "log s3 --until panic --grep \"stack overflow\" --out /tmp/log.txt",
            "log s3 --secs 60 --idle 10",
            "log s3 --no-reset --idle 10 --secs 60",
            "log c6 --until \"boot page\"",
        ],
    },
    Topic {
        key: "media",
        usage: "media <audio|video|page|tone|remote|file> --host <ip> --key <key>\n       iot-tool media [--port 443] [--ca <pem>] [--secs <n>] [--out <dir>]\n       iot-tool media [--page <path>] [--tier <low|medium|high|unlimited>]",
        about: "run one media-lane probe; renders the real lanes and exits non-zero on a defect.\nsubcommands: audio, video, page, tone, remote, file (run `help media <sub>`).\n--key also reads $IOT_DEVICE_KEY; --page holds a page of your choosing; --secs\ndefaults to 5 for audio, 3 for tone/file and 10 for the rest.",
        examples: &[
            "media audio --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --ca ca.pem --secs 5",
            "media video --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --out /tmp/media",
            "media page --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --page Settings",
        ],
    },
    Topic {
        key: "media audio",
        usage: "media audio --host <ip> --key <key> [--ca <pem>] [--secs <n>] [--out <dir>]",
        about: "audio lane: wire rate, gaps and level (default --secs 5).",
        examples: &["media audio --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --ca ca.pem --secs 5"],
    },
    Topic {
        key: "media video",
        usage: "media video --host <ip> --key <key> [--ca <pem>] [--secs <n>] [--out <dir>]",
        about: "video lane: decode, geometry, colour and block seams (default --secs 10).",
        examples: &["media video --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --out /tmp/media"],
    },
    Topic {
        key: "media page",
        usage: "media page --host <ip> --key <key> [--page <path>] [--secs <n>]",
        about: "page lane: switch away from Camera, then require frames anyway (default --secs 10).",
        examples: &["media page --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --page Settings"],
    },
    Topic {
        key: "media tone",
        usage: "media tone --host <ip> --key <key> [--tier <low|medium|high|unlimited>] [--secs <n>]",
        about: "tone lane: the speaker's byte rate against the wire's 16 kHz (default --secs 3).",
        examples: &["media tone --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --tier high"],
    },
    Topic {
        key: "media remote",
        usage: "media remote --host <ip> --key <key> [--secs <n>]",
        about: "remote lane: send 320x240 JPEG frames up /ws/video; fails if the device closes the lane.",
        examples: &["media remote --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --secs 10"],
    },
    Topic {
        key: "media file",
        usage: "media file --host <ip> --key <key> [--secs <n>]",
        about: "file lane: 48 kbit/s Opus in one-second 0x15 batches, checking the speaker rate and counters.",
        examples: &["media file --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --secs 3"],
    },
    Topic {
        key: "elf",
        usage: "elf <stack|ram|symbol|addr|disasm> [args...] [--elf <file>] [--chip s3|c6]",
        about: "inspect a built image; defaults to that chip's product image, S3 when unset.\nsubcommands: stack, ram, ram diff, symbol, addr, disasm (run `help elf <sub>`).",
        examples: &[
            "elf stack",
            "elf ram --chip s3 --baseline old.elf",
            "elf symbol app_main",
        ],
    },
    Topic {
        key: "elf stack",
        usage: "elf stack [--elf <file>] [--chip s3|c6]",
        about: "main stack span, its floor and the headroom.",
        examples: &["elf stack", "elf stack --elf path/to/vanling --chip s3"],
    },
    Topic {
        key: "elf ram",
        usage: "elf ram [--elf <file>] [--chip s3|c6] [--top <n>] [--baseline <file>]\n       iot-tool elf ram [--log <file>] [--min-stack <bytes>] [--check [<bytes>]]\n       iot-tool elf ram [--color auto|always|never]\n       iot-tool elf ram diff <old.elf> <new.elf> [--chip s3|c6] [--color auto|always|never]",
        about: "static RAM, stack, heap, largest statics and charts of the window and available RAM.\n--baseline adds deltas from an older image, --log adds runtime peaks and PSRAM free,\n--min-stack/--check fail when the main stack is below the byte count (bare --check\nuses the manifest floor). --color defaults to auto: colour only on a terminal, off\nwith NO_COLOR.",
        examples: &[
            "elf ram",
            "elf ram --chip s3 --baseline old.elf --log /tmp/log.txt --check",
            "elf ram --top 20 --min-stack 8192 --color always",
            "elf ram diff old.elf new.elf --top 20",
        ],
    },
    Topic {
        key: "elf symbol",
        usage: "elf symbol <name> [--elf <file>] [--chip s3|c6]",
        about: "every symbol whose name contains <name>, with address and size.",
        examples: &[
            "elf symbol app_main",
            "elf symbol wifi --elf path/to/vanling",
        ],
    },
    Topic {
        key: "elf addr",
        usage: "elf addr <0xpc> [--line] [--elf <file>] [--chip s3|c6]",
        about: "the symbol an address falls in; --line adds the source line.",
        examples: &["elf addr 0x42001234", "elf addr 0x42001234 --line"],
    },
    Topic {
        key: "elf disasm",
        usage: "elf disasm <symbol> [--elf <file>] [--chip s3|c6]",
        about: "that one function's instructions (needs docker).",
        examples: &["elf disasm app_main"],
    },
];

const GROUPS: &[(&str, &[&str])] = &[
    ("assets", &["font", "midi", "pinyin"]),
    (
        "boards (--port, else $IOT_PORT, else the only attached board)",
        &["ports", "flash", "reset", "log"],
    ),
    (
        "media (renders the real lanes; exits non-zero on a defect)",
        &["media"],
    ),
    (
        "images ([--elf <file>] [--chip s3|c6]; defaults to that chip's product image, S3 when unset)",
        &["elf"],
    ),
];

const QUICK_EXAMPLES: &[&str] = &[
    "log s3 --until panic --grep \"stack overflow\" --out /tmp/log.txt",
    "log s3 --no-reset --idle 10 --secs 60",
    "flash s3 --port /dev/cu.usbmodem0000 --after reset path/to/vanling",
    "elf stack --chip s3",
    "elf ram",
    "elf ram --chip s3 --baseline old.elf --log /tmp/log.txt --check",
    "elf ram diff old.elf new.elf --top 20",
    "elf addr 0x42001234 --line",
    "media audio --host 192.0.2.10 --key \"$IOT_DEVICE_KEY\" --ca ca.pem --secs 5",
];

fn topic(key: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|topic| topic.key == key)
}

fn overview() -> String {
    let name = env!("CARGO_PKG_NAME");
    let mut out = format!("usage: {name} <command>\n       {name} help [<command>]\n");
    for (heading, keys) in GROUPS {
        let _ = writeln!(out, "\n{heading}:");
        for key in *keys {
            if let Some(topic) = topic(key) {
                let summary = topic.about.lines().next().unwrap_or_default();
                let _ = writeln!(out, "  {key:<8} {summary}");
            }
        }
    }
    out.push_str("\nexamples:\n");
    for example in QUICK_EXAMPLES {
        let _ = writeln!(out, "  {name} {example}");
    }
    let _ = writeln!(
        out,
        "\nrun `{name} help <command>` for one command's flags and examples"
    );
    out
}

fn topic_help(topic: &Topic) -> String {
    let name = env!("CARGO_PKG_NAME");
    let mut out = format!(
        "usage: {name} {}\n\n{}\n\nexamples:\n",
        topic.usage, topic.about
    );
    for example in topic.examples {
        let _ = writeln!(out, "  {name} {example}");
    }
    out
}

/// Longest known topic prefix of `words`, so `elf ram --elf x --help` finds `elf ram`.
fn help_for(words: &[String]) -> Option<String> {
    (1..=words.len().min(2))
        .rev()
        .find_map(|len| topic(&words[..len].join(" ")).map(topic_help))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("help") {
        let topic = &args[1..];
        if topic.is_empty() {
            print!("{}", overview());
            return ExitCode::SUCCESS;
        }
        return match help_for(topic) {
            Some(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            None => {
                eprintln!("help: unknown topic {}\n", topic.join(" "));
                eprint!("{}", overview());
                ExitCode::FAILURE
            }
        };
    }
    if let Some(position) = args.iter().position(|a| a == "--help" || a == "-h") {
        let before = &args[..position];
        return match help_for(before) {
            Some(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            None if before.is_empty() => {
                print!("{}", overview());
                ExitCode::SUCCESS
            }
            None => {
                eprintln!("{}: unknown command {}", env!("CARGO_PKG_NAME"), before[0]);
                ExitCode::FAILURE
            }
        };
    }
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        eprint!("{}", overview());
        return ExitCode::FAILURE;
    };

    let result = match command.as_str() {
        "font" => font_command(args),
        "midi" => midi::write(&midi::sounds_dir()).map_err(|e| e.to_string()),
        "pinyin" => pinyin_command(args),
        "ports" => ports_command(),
        "flash" => flash_command(args),
        "reset" => reset_command(args),
        "log" => log_command(args),
        "elf" => elf_command(args),
        "media" => media_command(args),
        _ => {
            eprint!("{}", overview());
            return ExitCode::FAILURE;
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{command}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn font_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    match args.next().as_deref() {
        None => font::write(),
        Some("--from") => font::recut(Path::new(&value(&mut args, "--from")?)),
        Some("--merge") => {
            let bdf = value(&mut args, "--merge")?;
            let chars = value(&mut args, "--chars")?;
            let allow_missing = args.next().as_deref() == Some("--allow-missing");
            font::merge(Path::new(&bdf), Path::new(&chars), allow_missing)
        }
        Some(other) => Err(format!("unknown argument {other}")),
    }
}

fn pinyin_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut from = None;
    let mut freq = None;
    let mut st = None;
    let mut ts = None;
    while let Some(flag) = args.next() {
        let slot = match flag.as_str() {
            "--from" => &mut from,
            "--freq" => &mut freq,
            "--st" => &mut st,
            "--ts" => &mut ts,
            other => return Err(format!("unknown argument {other}")),
        };
        *slot = Some(value(&mut args, &flag)?);
    }
    let Some(from) = from else {
        return Err("--from needs a kMandarin.txt path".into());
    };
    pinyin::write(
        Path::new(&from),
        freq.as_deref().map(Path::new),
        st.as_deref().map(Path::new),
        ts.as_deref().map(Path::new),
    )
}

fn ports_command() -> Result<(), String> {
    let listed = device::ports()?;
    if listed.is_empty() {
        return Err("no serial port found".into());
    }
    for port in listed {
        println!("{port}");
    }
    Ok(())
}

fn flash_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let board = board(&mut args)?;
    let mut flash = device::Flash {
        board,
        elf: PathBuf::new(),
        flash_size: None,
        partition_table: None,
        after: None,
        monitor: false,
    };
    let mut port = None;
    let mut image = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--flash-size" => flash.flash_size = Some(value(&mut args, &flag)?),
            "--partition-table" => {
                flash.partition_table = Some(PathBuf::from(value(&mut args, &flag)?))
            }
            "--after" => flash.after = Some(value(&mut args, &flag)?),
            "--port" => port = Some(value(&mut args, &flag)?),
            "--monitor" => flash.monitor = true,
            other if other.starts_with("--") => return Err(format!("unknown argument {other}")),
            other => image = Some(PathBuf::from(other)),
        }
    }
    flash.elf = image.ok_or("needs the ELF to write")?;
    device::flash(&flash, port.as_deref())
}

fn reset_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let board = board(&mut args)?;
    let port = optional_flag(&mut args, "--port")?;
    device::reset(board, port.as_deref())
}

fn log_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let board = board(&mut args)?;
    let mut log = device::Log {
        board,
        secs: 20,
        idle_secs: 5,
        until: None,
        grep: None,
        out: None,
        after: None,
        no_reset: false,
    };
    let mut port = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--secs" => {
                let secs = value(&mut args, &flag)?;
                log.secs = secs.parse().map_err(|e| format!("--secs {secs}: {e}"))?;
            }
            "--idle" => {
                let secs = value(&mut args, &flag)?;
                log.idle_secs = secs.parse().map_err(|e| format!("--idle {secs}: {e}"))?;
            }
            "--until" => {
                let text = value(&mut args, &flag)?;
                if text.is_empty() {
                    return Err("--until needs a pattern".into());
                }
                log.until = Some(text);
            }
            "--grep" => {
                let text = value(&mut args, &flag)?;
                if text.is_empty() {
                    return Err("--grep needs a pattern".into());
                }
                log.grep = Some(text);
            }
            "--out" => log.out = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--after" => log.after = Some(value(&mut args, &flag)?),
            "--no-reset" => log.no_reset = true,
            "--port" => port = Some(value(&mut args, &flag)?),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    device::log(&log, port.as_deref())
}

fn elf_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let Some(subcommand) = args.next() else {
        return Err("needs stack, ram, symbol, addr or disasm".into());
    };
    if subcommand == "ram" {
        return ram_command(args);
    }
    let mut image = None;
    let mut chip = None;
    let mut line = false;
    let mut positional = Vec::new();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--elf" => image = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--chip" => chip = Some(value(&mut args, "--chip")?),
            "--line" => line = true,
            other if other.starts_with("--") => return Err(format!("unknown argument {other}")),
            _ => positional.push(flag),
        }
    }
    let image = match image {
        Some(path) => path,
        None => elf::default_elf(chip.as_deref())?,
    };
    if chip.is_some() {
        elf::chip_of(&image, chip.as_deref())?;
    }
    match subcommand.as_str() {
        "stack" => {
            let stack = elf::stack(&image, elf::stack_floor()?)?;
            println!(
                "main stack: {} B ({:#x}..{:#x})",
                elf::with_commas(stack.span()),
                stack.end,
                stack.start
            );
            println!("floor:      {} B", elf::with_commas(stack.floor));
            println!("headroom:   {} B", elf::with_commas(stack.headroom()));
            Ok(())
        }
        "symbol" => {
            let query = positional.first().ok_or("symbol needs a name")?;
            for symbol in elf::find(&image, query)? {
                println!(
                    "{:#010x} +{:#06x} {}",
                    symbol.address, symbol.size, symbol.name
                );
            }
            Ok(())
        }
        "addr" => {
            let pc = parse_pc(positional.first().ok_or("addr needs an address")?)?;
            println!("{}", elf::locate(&image, pc)?);
            if line {
                print!("{}", elf::locate_line(&image, pc)?);
            }
            Ok(())
        }
        "disasm" => {
            let query = positional.first().ok_or("disasm needs a symbol")?;
            print!("{}", elf::disassemble(&image, query)?);
            Ok(())
        }
        other => Err(format!("unknown command {other}")),
    }
}

fn ram_command(args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut args = args.peekable();
    let mut diff_mode = false;
    let mut image = None;
    let mut baseline = None;
    let mut log_path = None;
    let mut chip = None;
    let mut top = 12usize;
    let mut min_stack = None;
    let mut check = false;
    let mut color = report::ColorChoice::Auto;
    let mut positional = Vec::new();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "diff"
                if !diff_mode
                    && positional.is_empty()
                    && image.is_none()
                    && baseline.is_none()
                    && log_path.is_none()
                    && min_stack.is_none()
                    && !check =>
            {
                diff_mode = true;
            }
            "--elf" => image = Some(PathBuf::from(value(&mut args, "--elf")?)),
            "--baseline" => baseline = Some(PathBuf::from(value(&mut args, "--baseline")?)),
            "--log" => log_path = Some(PathBuf::from(value(&mut args, "--log")?)),
            "--chip" => chip = Some(value(&mut args, "--chip")?),
            "--top" => {
                let raw = value(&mut args, "--top")?;
                top = raw
                    .parse()
                    .map_err(|error| format!("--top {raw}: {error}"))?;
                if top == 0 {
                    return Err("--top must be at least 1".into());
                }
            }
            "--min-stack" => {
                let raw = value(&mut args, "--min-stack")?;
                min_stack = Some(
                    raw.parse()
                        .map_err(|error| format!("--min-stack {raw}: {error}"))?,
                );
            }
            "--check" => {
                check = true;
                let explicit = args.peek().and_then(|next| next.parse::<u64>().ok());
                if let Some(limit) = explicit {
                    args.next();
                    min_stack = Some(limit);
                }
            }
            "--color" => color = report::ColorChoice::parse(&value(&mut args, "--color")?)?,
            other if other.starts_with("--") => return Err(format!("unknown argument {other}")),
            other => positional.push(other.to_string()),
        }
    }
    if diff_mode {
        if image.is_some()
            || baseline.is_some()
            || log_path.is_some()
            || min_stack.is_some()
            || check
        {
            return Err(
                "ram diff takes <old.elf> <new.elf>, not --elf/--baseline/--log/--min-stack/--check"
                    .into(),
            );
        }
        let [old, new] = positional.as_slice() else {
            return Err("ram diff needs <old.elf> <new.elf>".into());
        };
        let style = report::Style::from_choice(color);
        let diff = elf::ram_diff(Path::new(old), Path::new(new), chip.as_deref())?;
        print!("{}", report::format_diff(&diff, top, style));
        return Ok(());
    }
    if let Some(unexpected) = positional.first() {
        return Err(format!("unexpected argument {unexpected}"));
    }
    let image = match image {
        Some(path) => path,
        None => elf::default_elf(chip.as_deref())?,
    };
    let style = report::Style::from_choice(color);
    let report = elf::ram(&image, chip.as_deref())?;
    print!("{}", report::format_ram(&report, top, style));
    let mut runtime = None;
    if let Some(log_path) = log_path {
        let text = std::fs::read_to_string(&log_path)
            .map_err(|error| format!("{}: {error}", log_path.display()))?;
        let parsed = elf::parse_runtime_log(&text);
        println!("\nruntime log ({}):", log_path.display());
        print!("{}", report::format_runtime(&parsed, &report, style));
        runtime = Some(parsed);
    }
    if let Some(baseline) = baseline {
        let diff = elf::ram_diff(&baseline, &image, chip.as_deref())?;
        print!("{}", report::format_diff(&diff, top, style));
    }
    let threshold = if check {
        Some((min_stack.unwrap_or(report.stack.floor), min_stack.is_none()))
    } else {
        min_stack.map(|limit| (limit, false))
    };
    if let Some((limit, from_floor)) = threshold {
        let span = report.stack.span();
        let label = if from_floor {
            "stack floor"
        } else {
            "--min-stack"
        };
        if span < limit {
            return Err(format!(
                "main stack {} B is below {label} {} B",
                elf::with_commas(span),
                elf::with_commas(limit)
            ));
        }
        println!(
            "check: main stack {} B >= {label} {} B: ok",
            elf::with_commas(span),
            elf::with_commas(limit)
        );
    }
    if let Some(runtime) = runtime
        && check
        && runtime.stack_overflows > 0
    {
        return Err(format!(
            "log contains {} stack overflow(s)",
            runtime.stack_overflows
        ));
    }
    Ok(())
}

fn board(args: &mut impl Iterator<Item = String>) -> Result<device::Board, String> {
    let name = args.next().ok_or("needs s3 or c6")?;
    device::Board::parse(&name)
}

fn optional_flag(
    args: &mut impl Iterator<Item = String>,
    flag: &str,
) -> Result<Option<String>, String> {
    match args.next() {
        None => Ok(None),
        Some(next) if next == flag => Ok(Some(value(args, flag)?)),
        Some(other) => Err(format!("unknown argument {other}")),
    }
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} needs a value"))
}

fn media_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let check = args
        .next()
        .ok_or("media needs audio, video, page, tone, remote or file")?;
    let mut host = None;
    let mut port = 443u16;
    let mut key = std::env::var("IOT_DEVICE_KEY").ok();
    let mut ca = None;
    let mut secs = None;
    let mut out = None;
    let mut page = None;
    let mut tier = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--host" => host = Some(value(&mut args, &flag)?),
            "--port" => {
                port = value(&mut args, &flag)?
                    .parse()
                    .map_err(|error| format!("--port: {error}"))?
            }
            "--key" => key = Some(value(&mut args, &flag)?),
            "--ca" => ca = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--secs" => {
                secs = Some(
                    value(&mut args, &flag)?
                        .parse()
                        .map_err(|error| format!("--secs: {error}"))?,
                )
            }
            "--out" => out = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--page" => page = Some(value(&mut args, &flag)?),
            "--tier" => {
                let id = value(&mut args, &flag)?;
                tier = Some(ResourceTier::from_id(&id).ok_or_else(|| {
                    format!("--tier: unknown tier {id} (low, medium, high or unlimited)")
                })?);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let key = key.ok_or("media needs --key or $IOT_DEVICE_KEY")?;
    if ca.is_none() {
        eprintln!("media: no --ca, so the device certificate is not verified (the key still is)");
    }
    let secs = secs.unwrap_or(match check.as_str() {
        "audio" => 5.0,
        "tone" | "file" => 3.0,
        _ => 10.0,
    });
    media::run(
        &check,
        media::Options {
            host: host.unwrap_or_else(|| "vanling.local".into()),
            port,
            key,
            ca,
            secs,
            out,
            page,
            tier,
        },
    )
}

fn parse_pc(field: &str) -> Result<u64, String> {
    let digits = field.trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(digits, 16).map_err(|e| format!("{field}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_string()).collect()
    }

    #[test]
    fn overview_lists_examples() {
        let text = overview();
        assert!(text.contains("iot-tool help"));
        assert!(text.contains("examples:"));
        assert!(text.contains("log s3 --until panic"));
        for (_, keys) in GROUPS {
            for key in *keys {
                assert!(text.contains(key), "overview misses {key}");
            }
        }
    }

    #[test]
    fn every_topic_has_usage_and_examples() {
        for topic in TOPICS {
            let text = topic_help(topic);
            assert!(text.starts_with("usage:"), "{}", topic.key);
            assert!(text.contains("iot-tool "), "{}", topic.key);
            assert!(text.contains("examples:\n"), "{}", topic.key);
            assert!(!topic.examples.is_empty(), "{}", topic.key);
        }
    }

    #[test]
    fn help_picks_the_longest_topic_prefix() {
        let text = help_for(&words(&["elf", "ram", "--elf", "x"])).unwrap();
        assert!(text.contains("elf ram diff"));
        let text = help_for(&words(&["log", "s3"])).unwrap();
        assert!(text.starts_with("usage: iot-tool log"));
        assert!(help_for(&words(&["nope"])).is_none());
    }
}
