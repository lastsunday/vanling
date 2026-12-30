//! Host-side tool for the IoT firmware.

use iot_core::drivers::media::ResourceTier;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use iot_tool::{device, elf, font, media, midi, pinyin};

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
         media (renders the real lanes; exits non-zero on a defect):\n\
         \x20 audio|video|page|tone|remote|file --host <ip> --key <key> [--port 443] [--ca <pem>]\n\
         \x20     [--secs <n>] [--out <dir>] [--page <path>] [--tier <low|medium|high|unlimited>]\n\
         \x20     audio: wire rate, gaps and level; video: decode, geometry, colour and block\n\
         \x20     seams; page: switches away from Camera, then requires frames anyway; tone:\n\
         \x20     the speaker's byte rate against the wire's 16 kHz; remote: sends 320x240\n\
         \x20     JPEG frames up /ws/video and fails if the device closes the lane; file: 48 kbit/s\n\
         \x20     Opus in one-second 0x15 batches, checking the speaker rate and counters.\n\
         \x20     --page holds a page of your choosing; --key also reads $IOT_DEVICE_KEY\n\
         \n\
         images ([--elf <file>] [--chip s3|c6]; defaults to that chip's product image, S3 when unset):\n\
         \x20 elf stack                  main stack span, its floor and the headroom\n\
         \x20 elf ram [--chip s3|c6] [--top <n>] [--baseline <file>] [--log <file>]\n\
         \x20     [--min-stack <bytes>] [--check [<bytes>]]\n\
         \x20     static RAM, stack, heap and largest statics; --baseline adds deltas,\n\
         \x20     --log adds runtime peaks, --min-stack/--check fail when the main stack\n\
         \x20     is below the byte count (bare --check uses the manifest stack floor)\n\
         \x20 elf ram diff <old.elf> <new.elf> [--chip s3|c6] [--top <n>]\n\
         \x20     static RAM and stack deltas between two images of the same chip\n\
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
        let diff = elf::ram_diff(Path::new(old), Path::new(new), chip.as_deref())?;
        print!("{}", elf::format_diff(&diff, top));
        return Ok(());
    }
    if let Some(unexpected) = positional.first() {
        return Err(format!("unexpected argument {unexpected}"));
    }
    let image = match image {
        Some(path) => path,
        None => elf::default_elf(chip.as_deref())?,
    };
    let report = elf::ram(&image, chip.as_deref())?;
    print!("{}", elf::format_ram(&report, top));
    let mut runtime = None;
    if let Some(log_path) = log_path {
        let text = std::fs::read_to_string(&log_path)
            .map_err(|error| format!("{}: {error}", log_path.display()))?;
        let parsed = elf::parse_runtime_log(&text);
        println!("\nruntime log ({}):", log_path.display());
        print!("{}", elf::format_runtime(&parsed, &report));
        runtime = Some(parsed);
    }
    if let Some(baseline) = baseline {
        let diff = elf::ram_diff(&baseline, &image, chip.as_deref())?;
        print!("{}", elf::format_diff(&diff, top));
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
