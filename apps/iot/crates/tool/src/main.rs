//! Entry point for the repository's tools.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use iot_tool::{device, docs, elf, font, media, midi, pinyin, text};

fn usage() -> String {
    format!(
        "usage: {name} <command>\n\n\
         assets:\n\
         \x20 font    rebuild the panel's glyph table (--from <bdf> re-cuts; --merge <bdf> --chars <list> adds)\n\
         \x20 midi    rebuild the sound catalogue's .mid files\n\
         \x20 pinyin  rebuild the IME table (--from <kMandarin.txt> [--freq <kHanyuPinlu.txt>] [--st <STCharacters.txt>] [--ts <TSCharacters.txt>])\n\
         \n\
         boards (--port, else $IOT_PORT, else the only attached board):\n\
         \x20 ports                      list the serial ports espflash can see\n\
         \x20 flash <s3|c6> [--flash-size <size>] [--partition-table <csv>] [--after <reset>] [--monitor] <elf>\n\
         \x20 reset <s3|c6>              reset the board\n\
         \x20 log <s3|c6> [--secs <n>] [--idle <n>] [--until <text>] [--grep <text>] [--out <file>]\n\
         \x20     [--after <reset>|--no-reset]\n\
         \x20     stops at the first of: --secs (hard cap), --idle quiet seconds (0 waits it out),\n\
         \x20     or a line containing --until (case-insensitive; missing it fails the command);\n\
         \x20     --grep keeps only matching lines on the console, --out keeps everything;\n\
         \x20     --no-reset reads the port without the chip noticing, so traffic keeps flowing\n\
         \n\
         files:\n\
         \x20 tail <path> [--secs <n>] [--idle <n>] [--until <text>] [--grep <text>]\n\
         \x20     [--lines <n>]\n\
         \x20     the last --lines lines (default 10, 0 for none), then follows the file; the same\n\
         \x20     three stops as `log`, and --until also matches what was already there\n\
         \n\
         media (renders the real lanes; exits non-zero on a defect):\n\
         \x20 audio|video|page|tone --host <ip> --key <key> [--port 443] [--ca <pem>]\n\
         \x20     [--secs <n>] [--out <dir>] [--page <path>]\n\
         \x20     audio: wire rate, gaps and level; video: decode, geometry, colour and block\n\
         \x20     seams; page: switches away from Camera, then requires frames anyway; tone:\n\
         \x20     the speaker's byte rate against the wire's 16 kHz. --page holds a page of\n\
         \x20     your choosing; --key also reads $IOT_DEVICE_KEY\n\
         \n\
         docs:\n\
         \x20 translation [--write]      every .en.md source hash; --write recomputes the stale ones\n\
         \n\
         text:\n\
         \x20 replace --file <path> --old <text|@file> --new <text|@file> [--all] [--dry-run] [--backup]\n\
         \x20     the exact text, once — refusing when it is absent or (without --all) ambiguous\n\
         \n\
         images ([--elf <file>], defaulting to the S3 product image):\n\
         \x20 elf stack                  main stack span, its floor and the headroom\n\
         \x20 elf symbol <name>          every symbol whose name contains it\n\
         \x20 elf addr <0xpc> [--line]   the symbol an address falls in\n\
         \x20 elf disasm <symbol>        that one function's instructions (needs docker)",
        name = env!("CARGO_PKG_NAME"),
    )
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(command) = args.next() else {
        eprint!("{}", usage());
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
        "tail" => tail_command(args),
        "docs" => docs_command(args),
        "text" => text_command(args),
        "elf" => elf_command(args),
        "media" => media_command(args),
        _ => {
            eprint!("{}", usage());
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

fn tail_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let Some(path) = args.next().filter(|path| !path.starts_with("--")) else {
        return Err("tail needs a file".into());
    };
    let mut tail = device::Tail {
        path: PathBuf::from(path),
        lines: 10,
        secs: 1800,
        idle_secs: 30,
        until: None,
        grep: None,
    };
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--secs" => {
                let secs = value(&mut args, &flag)?;
                tail.secs = secs.parse().map_err(|e| format!("--secs {secs}: {e}"))?;
            }
            "--idle" => {
                let secs = value(&mut args, &flag)?;
                tail.idle_secs = secs.parse().map_err(|e| format!("--idle {secs}: {e}"))?;
            }
            "--lines" => {
                let lines = value(&mut args, &flag)?;
                tail.lines = lines.parse().map_err(|e| format!("--lines {lines}: {e}"))?;
            }
            "--until" => {
                let text = value(&mut args, &flag)?;
                if text.is_empty() {
                    return Err("--until needs a pattern".into());
                }
                tail.until = Some(text);
            }
            "--grep" => {
                let text = value(&mut args, &flag)?;
                if text.is_empty() {
                    return Err("--grep needs a pattern".into());
                }
                tail.grep = Some(text);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    device::tail(&tail)
}

fn docs_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    match args.next().as_deref() {
        Some("translation") => match args.next().as_deref() {
            None => docs::translation(false),
            Some("--write") => docs::translation(true),
            Some(other) => Err(format!("unknown argument {other}")),
        },
        None => Err("needs translation".into()),
        Some(other) => Err(format!("unknown command {other}")),
    }
}

fn text_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    match args.next().as_deref() {
        Some("replace") => replace_command(args),
        None => Err("needs replace".into()),
        Some(other) => Err(format!("unknown command {other}")),
    }
}

fn replace_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut edit = text::Replace {
        file: PathBuf::new(),
        old: String::new(),
        new: String::new(),
        all: false,
        dry_run: false,
        backup: false,
    };
    let mut file = None;
    let mut old = None;
    let mut new = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--file" => file = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--old" => old = Some(text_value(&mut args, &flag)?),
            "--new" => new = Some(text_value(&mut args, &flag)?),
            "--all" => edit.all = true,
            "--dry-run" => edit.dry_run = true,
            "--backup" => edit.backup = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    edit.file = file.ok_or("--file is required")?;
    edit.old = old.ok_or("--old is required")?;
    edit.new = new.ok_or("--new is required")?;
    text::replace(&edit)
}

/// `@path` reads the text from a file, so a block edit needs no shell quoting.
fn text_value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    let raw = value(args, flag)?;
    match raw.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}")),
        None => Ok(raw),
    }
}

fn elf_command(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let Some(subcommand) = args.next() else {
        return Err("needs stack, symbol, addr or disasm".into());
    };
    let mut image = None;
    let mut line = false;
    let mut positional = Vec::new();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--elf" => image = Some(PathBuf::from(value(&mut args, &flag)?)),
            "--line" => line = true,
            other if other.starts_with("--") => return Err(format!("unknown argument {other}")),
            _ => positional.push(flag),
        }
    }
    let image = image.unwrap_or_else(elf::default_elf);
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
        .ok_or("media needs audio, video, page or tone")?;
    let mut host = None;
    let mut port = 443u16;
    let mut key = std::env::var("IOT_DEVICE_KEY").ok();
    let mut ca = None;
    let mut secs = None;
    let mut out = None;
    let mut page = None;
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
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let key = key.ok_or("media needs --key or $IOT_DEVICE_KEY")?;
    if ca.is_none() {
        eprintln!("media: no --ca, so the device certificate is not verified (the key still is)");
    }
    let secs = secs.unwrap_or(match check.as_str() {
        "audio" => 5.0,
        "tone" => 3.0,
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
        },
    )
}

fn parse_pc(field: &str) -> Result<u64, String> {
    let digits = field.trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(digits, 16).map_err(|e| format!("{field}: {e}"))
}
