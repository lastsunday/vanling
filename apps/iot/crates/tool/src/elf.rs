//! Reading a built image: the main stack's span, a symbol, an address, a disassembly. The numbers come
//! from `nm` on the host; only the disassembly and `--line` need the esp toolchain, whose image name is
//! asked of `scripts/iot-xtensa.sh` so the version has one home.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The main stack, as the linker finally laid it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    pub start: u64,
    pub end: u64,
    pub floor: u64,
}

impl Stack {
    pub fn span(&self) -> u64 {
        self.start - self.end
    }

    pub fn headroom(&self) -> u64 {
        self.span() - self.floor
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub address: u64,
    pub size: u64,
    pub name: String,
}

/// The product image the tool reads when no `--elf` is given; `None` is the S3.
pub fn default_elf(chip: Option<&str>) -> Result<PathBuf, String> {
    let chip = match chip {
        Some(name) => Chip::parse(name)?,
        None => Chip::S3,
    };
    Ok(iot_dir().join(format!("target/{}/release/vanling", chip.target())))
}

pub fn symbols(elf: &Path) -> Result<Vec<Symbol>, String> {
    let output = Command::new("nm")
        .args(["-n", "-S", "-C"])
        .arg(elf)
        .output()
        .map_err(|e| format!("nm: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "nm exited with {} for {}",
            output.status,
            elf.display()
        ));
    }
    let symbols = parse_symbols(&String::from_utf8_lossy(&output.stdout));
    if symbols.is_empty() {
        return Err(format!("{} holds no symbols", elf.display()));
    }
    Ok(symbols)
}

/// `nm -n -S -C` lines: `address size type name`, with `size` only when the symbol has one and
/// undefined symbols carrying no address at all.
pub fn parse_symbols(text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let Some(address) = fields.next().and_then(hex) else {
            continue;
        };
        let Some(first) = fields.next() else {
            continue;
        };
        let (size, name) = match (hex(first), fields.next(), fields.next()) {
            (Some(size), Some(_kind), Some(name)) => (size, name),
            (None, Some(name), None) => (0, name),
            _ => continue,
        };
        symbols.push(Symbol {
            address,
            size,
            name: name.to_string(),
        });
    }
    symbols
}

pub fn stack(elf: &Path, floor: u64) -> Result<Stack, String> {
    let symbols = symbols(elf)?;
    stack_from_symbols(&symbols, floor)
}

fn stack_from_symbols(symbols: &[Symbol], floor: u64) -> Result<Stack, String> {
    let start = address_of(symbols, "_stack_start_cpu0")?;
    let end = address_of(symbols, "_stack_end_cpu0")?;
    if start <= end {
        return Err(format!(
            "_stack_start_cpu0 {start:#x} is not above _stack_end_cpu0 {end:#x}"
        ));
    }
    Ok(Stack { start, end, floor })
}

/// The floor the build pins with `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM`, read from the
/// manifest so the tool and the link-time assertion cannot disagree.
pub fn stack_floor() -> Result<u64, String> {
    let path = iot_dir().join(".cargo/config.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_stack_floor(&text)
}

pub fn parse_stack_floor(text: &str) -> Result<u64, String> {
    let value = text
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once('=')?;
            (key.trim() == "ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM").then_some(value)
        })
        .ok_or("the manifest sets no ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM")?;
    value
        .trim()
        .trim_matches('"')
        .parse()
        .map_err(|e| format!("ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM: {e}"))
}

/// Every symbol whose name contains `query`, as `0x… <name>` lines.
pub fn find(elf: &Path, query: &str) -> Result<Vec<Symbol>, String> {
    let symbols = symbols(elf)?;
    let found: Vec<Symbol> = symbols
        .iter()
        .filter(|symbol| symbol.name.contains(query))
        .cloned()
        .collect();
    if found.is_empty() {
        return Err(format!("no symbol contains {query}"));
    }
    Ok(found)
}

/// The symbol an address falls in, and how far into it.
pub fn locate(elf: &Path, program_counter: u64) -> Result<String, String> {
    let symbols = symbols(elf)?;
    let symbol = symbols
        .iter()
        .filter(|symbol| symbol.address <= program_counter)
        .max_by_key(|symbol| symbol.address)
        .ok_or_else(|| format!("{program_counter:#x} is below every symbol"))?;
    Ok(format!(
        "{:#x} = {} +{:#x}",
        program_counter,
        symbol.name,
        program_counter - symbol.address
    ))
}

/// Disassembles the one symbol `query` names. An ambiguous query is an error with the
/// candidates listed, not a silent first match.
pub fn disassemble(elf: &Path, query: &str) -> Result<String, String> {
    require_xtensa(elf, read_sections(elf)?.machine)?;
    let symbols = symbols(elf)?;
    let exact: Vec<&Symbol> = symbols
        .iter()
        .filter(|symbol| symbol.name == query)
        .collect();
    let candidates = if exact.is_empty() {
        symbols
            .iter()
            .filter(|symbol| symbol.size > 0 && symbol.name.contains(query))
            .collect()
    } else {
        exact
    };
    let symbol = match candidates.as_slice() {
        [] => return Err(format!("no function contains {query}")),
        [one] => *one,
        many => {
            let names: Vec<&str> = many
                .iter()
                .take(8)
                .map(|symbol| symbol.name.as_str())
                .collect();
            return Err(format!(
                "{} functions contain {query}: {}",
                many.len(),
                names.join(", ")
            ));
        }
    };
    let end = if symbol.size > 0 {
        symbol.address + symbol.size
    } else {
        symbols
            .iter()
            .filter(|next| next.address > symbol.address)
            .map(|next| next.address)
            .min()
            .unwrap_or(symbol.address + 0x100)
    };
    let relative = elf
        .strip_prefix(repo_root())
        .map_err(|_| format!("{} is outside the repository", elf.display()))?;
    let script = format!(
        "source /home/esp/export-esp.sh >/dev/null 2>&1; \
         xtensa-esp32s3-elf-objdump -d -C --start-address={:#x} --stop-address={:#x} /project/{}",
        symbol.address,
        end,
        relative.display()
    );
    docker(&script)
}

/// `--line`: the source line, through the same image.
pub fn locate_line(elf: &Path, program_counter: u64) -> Result<String, String> {
    require_xtensa(elf, read_sections(elf)?.machine)?;
    let relative = elf
        .strip_prefix(repo_root())
        .map_err(|_| format!("{} is outside the repository", elf.display()))?;
    let script = format!(
        "source /home/esp/export-esp.sh >/dev/null 2>&1; \
         xtensa-esp32s3-elf-addr2line -f -C -e /project/{} {:#x}",
        relative.display(),
        program_counter
    );
    docker(&script)
}

pub fn with_commas(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Which chip's internal memory map the image belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    S3,
    C6,
}

const EM_XTENSA: u16 = 94;
const EM_RISCV: u16 = 243;

impl Chip {
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "s3" => Ok(Self::S3),
            "c6" => Ok(Self::C6),
            other => Err(format!("unknown chip {other} (expected s3 or c6)")),
        }
    }

    pub fn from_machine(machine: u16) -> Result<Self, String> {
        match machine {
            EM_XTENSA => Ok(Self::S3),
            EM_RISCV => Ok(Self::C6),
            other => Err(format!(
                "cannot infer chip from ELF machine {other}; pass --chip s3|c6"
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::S3 => "S3",
            Self::C6 => "C6",
        }
    }

    fn target(self) -> &'static str {
        match self {
            Self::S3 => "xtensa-esp32s3-none-elf",
            Self::C6 => "riscv32imac-unknown-none-elf",
        }
    }

    fn machine(self) -> u16 {
        match self {
            Self::S3 => EM_XTENSA,
            Self::C6 => EM_RISCV,
        }
    }

    fn profile(self) -> ChipProfile {
        match self {
            Self::S3 => ChipProfile {
                dram_start: 0x3fc8_8000,
                rom_stack: 8 * 1024,
                cache: 32 * 1024,
                reclaimed: Some(32 * 1024),
                psram: Some(8 * 1024 * 1024),
                heap_symbol: None,
            },
            Self::C6 => ChipProfile {
                dram_start: 0x4080_0000,
                rom_stack: 8 * 1024,
                cache: 32 * 1024,
                reclaimed: None,
                psram: None,
                heap_symbol: Some("DRAM_HEAP"),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ChipProfile {
    dram_start: u64,
    rom_stack: u64,
    cache: u64,
    reclaimed: Option<u64>,
    psram: Option<u64>,
    heap_symbol: Option<&'static str>,
}

/// One ELF section, enough to account for the internal RAM image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub address: u64,
    pub size: u64,
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElfSections {
    pub machine: u16,
    pub sections: Vec<Section>,
}

const SHF_ALLOC: u32 = 0x2;

pub fn read_sections(elf: &Path) -> Result<ElfSections, String> {
    let bytes = std::fs::read(elf).map_err(|e| format!("{}: {e}", elf.display()))?;
    parse_sections(&bytes).map_err(|error| format!("{}: {error}", elf.display()))
}

pub fn parse_sections(bytes: &[u8]) -> Result<ElfSections, String> {
    if bytes.len() < 52 || &bytes[..4] != b"\x7fELF" {
        return Err("not an ELF file".into());
    }
    if bytes[4] != 1 {
        return Err("only ELF32 images are supported".into());
    }
    if bytes[5] != 1 {
        return Err("only little-endian ELF images are supported".into());
    }
    let machine = u16_at(bytes, 18)?;
    let shoff = u32_at(bytes, 32)? as usize;
    let shentsize = u16_at(bytes, 46)? as usize;
    let shnum = u16_at(bytes, 48)? as usize;
    let shstrndx = u16_at(bytes, 50)? as usize;
    if shentsize < 40 {
        return Err(format!("section header size {shentsize} is too small"));
    }
    if shnum == 0 || shoff == 0 {
        return Err("ELF has no section headers".into());
    }
    if shstrndx >= shnum {
        return Err(format!(
            "section name string table {shstrndx} is outside {shnum} sections"
        ));
    }
    let header = |index: usize| -> Result<usize, String> {
        let offset = index
            .checked_mul(shentsize)
            .ok_or("section header overflow")?;
        let at = shoff.checked_add(offset).ok_or("section header overflow")?;
        let end = at.checked_add(40).ok_or("section header overflow")?;
        if end > bytes.len() {
            Err(format!("section header {index} is outside the file"))
        } else {
            Ok(at)
        }
    };
    let names_header = header(shstrndx)?;
    let names_offset = u32_at(bytes, names_header + 16)? as usize;
    let names_size = u32_at(bytes, names_header + 20)? as usize;
    let names_end = names_offset
        .checked_add(names_size)
        .filter(|end| *end <= bytes.len())
        .ok_or("section name string table is outside the file")?;
    let names = &bytes[names_offset..names_end];
    let mut sections = Vec::with_capacity(shnum);
    for index in 0..shnum {
        let at = header(index)?;
        let name_offset = u32_at(bytes, at)? as usize;
        let flags = u32_at(bytes, at + 8)?;
        let address = u32_at(bytes, at + 12)? as u64;
        let size = u32_at(bytes, at + 20)? as u64;
        let name = if name_offset < names.len() {
            let tail = &names[name_offset..];
            let end = tail
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(tail.len());
            String::from_utf8_lossy(&tail[..end]).into_owned()
        } else {
            return Err(format!(
                "section {index} has a name outside the string table"
            ));
        };
        sections.push(Section {
            name,
            address,
            size,
            flags,
        });
    }
    Ok(ElfSections { machine, sections })
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .and_then(|slice| slice.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| format!("ELF byte range {at}..{} is outside the file", at + 2))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .and_then(|slice| slice.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| format!("ELF byte range {at}..{} is outside the file", at + 4))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RamSection {
    pub name: String,
    pub address: u64,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RamReport {
    pub chip: Chip,
    pub dram_start: u64,
    pub window_end: u64,
    pub window: u64,
    pub static_total: u64,
    pub fixed_static: u64,
    pub heap_total: u64,
    pub heap: Vec<Symbol>,
    pub alignment: u64,
    pub sections: Vec<RamSection>,
    pub symbols: Vec<Symbol>,
    pub stack: Stack,
    pub rom_stack: u64,
    pub cache: u64,
    pub reclaimed: Option<u64>,
    pub psram: Option<u64>,
}

pub fn ram(elf: &Path, chip: Option<&str>) -> Result<RamReport, String> {
    let layout = read_sections(elf)?;
    let chip = resolve_chip(elf, chip, layout.machine)?;
    let symbols = symbols(elf)?;
    let stack = stack_from_symbols(&symbols, stack_floor()?)?;
    build_ram(chip, &layout.sections, &symbols, stack)
}

/// The chip an image belongs to, checked against `--chip` when one was passed.
pub fn chip_of(elf: &Path, requested: Option<&str>) -> Result<Chip, String> {
    let layout = read_sections(elf)?;
    resolve_chip(elf, requested, layout.machine)
}

fn require_xtensa(elf: &Path, machine: u16) -> Result<(), String> {
    if machine == EM_XTENSA {
        Ok(())
    } else {
        Err(format!(
            "{} is {} (machine {machine}); disassembly and --line use the xtensa toolchain (S3 only)",
            elf.display(),
            arch_name(machine)
        ))
    }
}

fn resolve_chip(elf: &Path, requested: Option<&str>, machine: u16) -> Result<Chip, String> {
    match requested {
        Some(name) => {
            let chip = Chip::parse(name)?;
            if chip.machine() != machine {
                return Err(format!(
                    "{} is {} (machine {machine}), not {} ({})",
                    elf.display(),
                    arch_name(machine),
                    chip.name(),
                    arch_name(chip.machine())
                ));
            }
            Ok(chip)
        }
        None => Chip::from_machine(machine),
    }
}

fn arch_name(machine: u16) -> &'static str {
    match machine {
        EM_XTENSA => "Xtensa",
        EM_RISCV => "RISC-V",
        _ => "unknown",
    }
}

fn build_ram(
    chip: Chip,
    elf_sections: &[Section],
    symbols: &[Symbol],
    stack: Stack,
) -> Result<RamReport, String> {
    let profile = chip.profile();
    let window_end = stack
        .start
        .checked_add(profile.rom_stack)
        .ok_or("main stack top overflows the address space")?;
    if stack.end < profile.dram_start {
        return Err(format!(
            "stack bottom {:#x} is below {} DRAM start {:#x}",
            stack.end,
            chip.name(),
            profile.dram_start
        ));
    }
    let window = window_end - profile.dram_start;
    let static_total = stack.end - profile.dram_start;
    let mut sections: Vec<RamSection> = elf_sections
        .iter()
        .filter(|section| {
            section.flags & SHF_ALLOC != 0
                && section.size > 0
                && section.address >= profile.dram_start
                && section
                    .address
                    .checked_add(section.size)
                    .is_some_and(|end| end <= stack.end)
        })
        .map(|section| RamSection {
            name: section.name.clone(),
            address: section.address,
            size: section.size,
        })
        .collect();
    sections.sort_by_key(|section| section.address);
    let section_bytes: u64 = sections.iter().map(|section| section.size).sum();
    if section_bytes > static_total {
        return Err(format!(
            "sections in {} DRAM sum to {section_bytes} B, above the static span {static_total} B",
            chip.name()
        ));
    }
    let alignment = static_total - section_bytes;
    let in_static = |symbol: &&Symbol| {
        symbol.size > 0
            && symbol.address >= profile.dram_start
            && symbol
                .address
                .checked_add(symbol.size)
                .is_some_and(|end| end <= stack.end)
    };
    let is_heap = |symbol: &Symbol| {
        profile
            .heap_symbol
            .is_some_and(|name| symbol.name.rsplit("::").next() == Some(name))
    };
    let mut heap: Vec<Symbol> = symbols
        .iter()
        .filter(|symbol| in_static(symbol) && is_heap(symbol))
        .cloned()
        .collect();
    heap.sort_by(|left, right| {
        right
            .size
            .cmp(&left.size)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.address.cmp(&right.address))
    });
    let heap_total: u64 = heap.iter().map(|symbol| symbol.size).sum();
    let fixed_static = static_total.checked_sub(heap_total).ok_or_else(|| {
        format!("heap symbols sum to {heap_total} B, above static {static_total} B")
    })?;
    let mut fixed_symbols: Vec<Symbol> = symbols
        .iter()
        .filter(|symbol| in_static(symbol) && !is_heap(symbol))
        .cloned()
        .collect();
    fixed_symbols.sort_by(|left, right| {
        right
            .size
            .cmp(&left.size)
            .then_with(|| left.address.cmp(&right.address))
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(RamReport {
        chip,
        dram_start: profile.dram_start,
        window_end,
        window,
        static_total,
        fixed_static,
        heap_total,
        heap,
        alignment,
        sections,
        symbols: fixed_symbols,
        stack,
        rom_stack: profile.rom_stack,
        cache: profile.cache,
        reclaimed: profile.reclaimed,
        psram: profile.psram,
    })
}

fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

pub fn format_ram(report: &RamReport, top: usize) -> String {
    let mut out = String::new();
    let window = report.window;
    writeln!(
        out,
        "{} internal DRAM window: {} B (linkable)",
        report.chip.name(),
        with_commas(window)
    )
    .expect("writing to a String cannot fail");
    writeln!(
        out,
        "  fixed static:   {:>10} B  {:>5.1}%",
        with_commas(report.fixed_static),
        percent(report.fixed_static, window)
    )
    .expect("writing to a String cannot fail");
    for section in &report.sections {
        writeln!(
            out,
            "    {:<14} {:>10} B",
            section.name,
            with_commas(section.size)
        )
        .expect("writing to a String cannot fail");
    }
    if report.alignment > 0 {
        writeln!(
            out,
            "    {:<14} {:>10} B",
            "(alignment)",
            with_commas(report.alignment)
        )
        .expect("writing to a String cannot fail");
    }
    if report.heap_total > 0 {
        let names: Vec<&str> = report
            .heap
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        writeln!(
            out,
            "  internal heap:  {:>10} B  {:>5.1}%  {}",
            with_commas(report.heap_total),
            percent(report.heap_total, window),
            names.join(", ")
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(
        out,
        "  main stack:     {:>10} B  {:>5.1}%  (floor {} B, above floor {} B)",
        with_commas(report.stack.span()),
        percent(report.stack.span(), window),
        with_commas(report.stack.floor),
        with_commas(report.stack.headroom())
    )
    .expect("writing to a String cannot fail");
    writeln!(
        out,
        "  ROM boot stack: {:>10} B  {:>5.1}%",
        with_commas(report.rom_stack),
        percent(report.rom_stack, window)
    )
    .expect("writing to a String cannot fail");
    if let Some(reclaimed) = report.reclaimed {
        writeln!(
            out,
            "  reclaimed DRAM: {:>10} B  (outside the linkable window)",
            with_commas(reclaimed)
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(
        out,
        "  data cache:     {:>10} B  (outside the linkable window)",
        with_commas(report.cache)
    )
    .expect("writing to a String cannot fail");
    if let Some(psram) = report.psram {
        writeln!(
            out,
            "  PSRAM window:   {:>10} B  (runtime heap is not in the ELF)",
            with_commas(psram)
        )
        .expect("writing to a String cannot fail");
    }
    if top > 0 && !report.symbols.is_empty() {
        writeln!(out, "\nlargest fixed static symbols:").expect("writing to a String cannot fail");
        for symbol in report.symbols.iter().take(top) {
            writeln!(
                out,
                "  {:>10} B  {:>5.1}%  {}",
                with_commas(symbol.size),
                percent(symbol.size, window),
                symbol.name
            )
            .expect("writing to a String cannot fail");
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    pub name: String,
    pub old: u64,
    pub new: u64,
    pub delta: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RamDiff {
    pub chip: Chip,
    pub old_static: u64,
    pub new_static: u64,
    pub old_fixed: u64,
    pub new_fixed: u64,
    pub old_heap: u64,
    pub new_heap: u64,
    pub old_stack: u64,
    pub new_stack: u64,
    pub old_floor: u64,
    pub new_floor: u64,
    pub sections: Vec<Delta>,
    pub symbols: Vec<Delta>,
}

pub fn ram_diff(old_elf: &Path, new_elf: &Path, chip: Option<&str>) -> Result<RamDiff, String> {
    let old = ram(old_elf, chip)?;
    let new = ram(new_elf, chip)?;
    diff_reports(&old, &new)
}

pub fn diff_reports(old: &RamReport, new: &RamReport) -> Result<RamDiff, String> {
    if old.chip != new.chip {
        return Err(format!(
            "cannot compare {} with {}; chips differ",
            old.chip.name(),
            new.chip.name()
        ));
    }
    let old_sections: BTreeMap<&str, u64> = old
        .sections
        .iter()
        .map(|section| (section.name.as_str(), section.size))
        .collect();
    let new_sections: BTreeMap<&str, u64> = new
        .sections
        .iter()
        .map(|section| (section.name.as_str(), section.size))
        .collect();
    let old_symbols = symbol_sizes(old);
    let new_symbols = symbol_sizes(new);
    Ok(RamDiff {
        chip: new.chip,
        old_static: old.static_total,
        new_static: new.static_total,
        old_fixed: old.fixed_static,
        new_fixed: new.fixed_static,
        old_heap: old.heap_total,
        new_heap: new.heap_total,
        old_stack: old.stack.span(),
        new_stack: new.stack.span(),
        old_floor: old.stack.floor,
        new_floor: new.stack.floor,
        sections: map_deltas(&old_sections, &new_sections, false),
        symbols: map_deltas(&old_symbols, &new_symbols, true),
    })
}

fn symbol_sizes(report: &RamReport) -> BTreeMap<&str, u64> {
    let mut sizes = BTreeMap::new();
    for symbol in &report.symbols {
        *sizes.entry(symbol.name.as_str()).or_insert(0) += symbol.size;
    }
    sizes
}

fn map_deltas(old: &BTreeMap<&str, u64>, new: &BTreeMap<&str, u64>, by_delta: bool) -> Vec<Delta> {
    let mut names: Vec<&str> = old.keys().chain(new.keys()).copied().collect();
    names.sort_unstable();
    names.dedup();
    let mut deltas: Vec<Delta> = names
        .into_iter()
        .filter_map(|name| {
            let old_size = old.get(name).copied().unwrap_or(0);
            let new_size = new.get(name).copied().unwrap_or(0);
            (old_size != new_size).then(|| Delta {
                name: name.to_string(),
                old: old_size,
                new: new_size,
                delta: new_size as i64 - old_size as i64,
            })
        })
        .collect();
    if by_delta {
        deltas.sort_by(|left, right| {
            right
                .delta
                .cmp(&left.delta)
                .then_with(|| left.name.cmp(&right.name))
        });
    }
    deltas
}

fn signed_with_commas(value: i64) -> String {
    if value >= 0 {
        format!("+{}", with_commas(value as u64))
    } else {
        format!("-{}", with_commas(value.unsigned_abs()))
    }
}

pub fn format_diff(diff: &RamDiff, top: usize) -> String {
    let mut out = String::new();
    writeln!(out, "RAM diff ({}):", diff.chip.name()).expect("writing to a String cannot fail");
    writeln!(
        out,
        "  fixed static:  {} -> {} B ({})",
        with_commas(diff.old_fixed),
        with_commas(diff.new_fixed),
        signed_with_commas(diff.new_fixed as i64 - diff.old_fixed as i64)
    )
    .expect("writing to a String cannot fail");
    if diff.old_heap > 0 || diff.new_heap > 0 {
        writeln!(
            out,
            "  internal heap: {} -> {} B ({})",
            with_commas(diff.old_heap),
            with_commas(diff.new_heap),
            signed_with_commas(diff.new_heap as i64 - diff.old_heap as i64)
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(
        out,
        "  main stack:    {} -> {} B ({})",
        with_commas(diff.old_stack),
        with_commas(diff.new_stack),
        signed_with_commas(diff.new_stack as i64 - diff.old_stack as i64)
    )
    .expect("writing to a String cannot fail");
    if diff.old_floor != diff.new_floor {
        writeln!(
            out,
            "  stack floor:   {} -> {} B ({})",
            with_commas(diff.old_floor),
            with_commas(diff.new_floor),
            signed_with_commas(diff.new_floor as i64 - diff.old_floor as i64)
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(out, "sections:").expect("writing to a String cannot fail");
    if diff.sections.is_empty() {
        writeln!(out, "  (unchanged)").expect("writing to a String cannot fail");
    } else {
        for section in &diff.sections {
            writeln!(
                out,
                "  {:>10} B  {}  ({} -> {} B)",
                signed_with_commas(section.delta),
                section.name,
                with_commas(section.old),
                with_commas(section.new)
            )
            .expect("writing to a String cannot fail");
        }
    }
    if top > 0 {
        let grew: Vec<&Delta> = diff
            .symbols
            .iter()
            .filter(|symbol| symbol.delta > 0)
            .take(top)
            .collect();
        let shrank: Vec<&Delta> = diff
            .symbols
            .iter()
            .rev()
            .filter(|symbol| symbol.delta < 0)
            .take(top)
            .collect();
        if grew.is_empty() && shrank.is_empty() {
            writeln!(out, "symbols:\n  (unchanged)").expect("writing to a String cannot fail");
        } else {
            if !grew.is_empty() {
                writeln!(out, "symbol growth:").expect("writing to a String cannot fail");
                for symbol in grew {
                    writeln!(
                        out,
                        "  {:>10} B  {}  ({} -> {} B)",
                        signed_with_commas(symbol.delta),
                        symbol.name,
                        with_commas(symbol.old),
                        with_commas(symbol.new)
                    )
                    .expect("writing to a String cannot fail");
                }
            }
            if !shrank.is_empty() {
                writeln!(out, "symbol shrink:").expect("writing to a String cannot fail");
                for symbol in shrank {
                    writeln!(
                        out,
                        "  {:>10} B  {}  ({} -> {} B)",
                        signed_with_commas(symbol.delta),
                        symbol.name,
                        with_commas(symbol.old),
                        with_commas(symbol.new)
                    )
                    .expect("writing to a String cannot fail");
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peak {
    pub used: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeLog {
    pub main_stack: Option<u64>,
    pub display_peak: Option<Peak>,
    pub encode_base: Option<Peak>,
    pub core1_peak: Option<Peak>,
    pub psram_heap: Option<(u64, u64)>,
    pub panics: usize,
    pub stack_overflows: usize,
}

pub fn parse_runtime_log(text: &str) -> RuntimeLog {
    let mut log = RuntimeLog::default();
    for line in text.lines() {
        if line.contains("[DISPLAY]") {
            if let Some((stack, _)) = number_after(line, "main stack ") {
                log.main_stack = Some(stack);
            }
            if let Some(peak) = peak_after(line, "stack peak ") {
                keep_peak(&mut log.display_peak, peak);
            }
        }
        if line.contains("[VOICE]")
            && let Some(peak) = peak_after(line, "encode base ")
        {
            keep_peak(&mut log.encode_base, peak);
        }
        if line.contains("[STACK]")
            && let Some(peak) = peak_after(line, "core 1 peak ")
        {
            keep_peak(&mut log.core1_peak, peak);
        }
        if line.contains("[HEAP]")
            && line.contains("PSRAM")
            && let Some((heap, rest)) = number_after(line, "[HEAP] ")
            && let Some((window, _)) = number_after(rest, "of a ")
        {
            log.psram_heap = Some((heap, window));
        }
        if line.contains("panicked at") {
            log.panics += 1;
        }
        if line.contains("Stack overflow detected") {
            log.stack_overflows += 1;
        }
    }
    log
}

fn take_number(text: &str) -> Option<(u64, &str)> {
    let text = text.trim_start();
    let digits = text
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0 {
        return None;
    }
    let (head, rest) = text.split_at(digits);
    Some((head.parse().ok()?, rest))
}

fn number_after<'a>(text: &'a str, marker: &str) -> Option<(u64, &'a str)> {
    let (_, rest) = text.split_once(marker)?;
    take_number(rest)
}

fn peak_after(line: &str, marker: &str) -> Option<Peak> {
    let (used, rest) = number_after(line, marker)?;
    let (_, rest) = rest.split_once("B of ")?;
    let (total, _) = take_number(rest)?;
    Some(Peak { used, total })
}

fn keep_peak(slot: &mut Option<Peak>, peak: Peak) {
    match slot {
        Some(current) if current.used >= peak.used => {}
        _ => *slot = Some(peak),
    }
}

pub fn format_runtime(runtime: &RuntimeLog, report: &RamReport) -> String {
    let mut out = String::new();
    let mut any = false;
    let elf_stack = report.stack.span();
    if let Some(stack) = runtime.main_stack {
        let note = if stack == elf_stack {
            "matches ELF".to_string()
        } else {
            format!(
                "ELF now {} B ({})",
                with_commas(elf_stack),
                signed_with_commas(elf_stack as i64 - stack as i64)
            )
        };
        writeln!(
            out,
            "  main stack (log): {} B  ({note})",
            with_commas(stack)
        )
        .expect("writing to a String cannot fail");
        any = true;
    }
    if let Some(peak) = runtime.display_peak {
        writeln!(
            out,
            "  display peak:     {} B of {} B  (headroom at log {} B, in ELF {} B)",
            with_commas(peak.used),
            with_commas(peak.total),
            with_commas(peak.total.saturating_sub(peak.used)),
            with_commas(elf_stack.saturating_sub(peak.used))
        )
        .expect("writing to a String cannot fail");
        any = true;
    }
    if let Some(peak) = runtime.encode_base {
        writeln!(
            out,
            "  encode base:      {} B of {} B  (above it in ELF {} B)",
            with_commas(peak.used),
            with_commas(peak.total),
            with_commas(elf_stack.saturating_sub(peak.used))
        )
        .expect("writing to a String cannot fail");
        any = true;
    }
    if let Some(peak) = runtime.core1_peak {
        writeln!(
            out,
            "  core 1 peak:      {} B of {} B  (headroom {} B)",
            with_commas(peak.used),
            with_commas(peak.total),
            with_commas(peak.total.saturating_sub(peak.used))
        )
        .expect("writing to a String cannot fail");
        any = true;
    }
    if let Some((heap, window)) = runtime.psram_heap {
        writeln!(
            out,
            "  PSRAM heap:       {} B of {} B window",
            with_commas(heap),
            with_commas(window)
        )
        .expect("writing to a String cannot fail");
        any = true;
    }
    if runtime.panics > 0 || runtime.stack_overflows > 0 {
        writeln!(
            out,
            "  panics in log:    {} (stack overflow: {})",
            runtime.panics, runtime.stack_overflows
        )
        .expect("writing to a String cannot fail");
        any = true;
    }
    if !any {
        writeln!(out, "  (no memory lines found)").expect("writing to a String cannot fail");
    }
    out
}

fn address_of(symbols: &[Symbol], name: &str) -> Result<u64, String> {
    symbols
        .iter()
        .find(|symbol| symbol.name == name)
        .map(|symbol| symbol.address)
        .ok_or_else(|| format!("the image has no {name}"))
}

fn hex(field: &str) -> Option<u64> {
    u64::from_str_radix(field, 16).ok()
}

fn iot_dir() -> PathBuf {
    repo_root().join("apps/iot")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("a crate under apps/iot/crates is always four levels below the root")
        .to_path_buf()
}

fn docker(script: &str) -> Result<String, String> {
    let root = repo_root();
    let image = Command::new("bash")
        .arg(root.join("scripts/iot-xtensa.sh"))
        .arg("--image")
        .output()
        .map_err(|e| format!("scripts/iot-xtensa.sh: {e}"))?;
    let image = String::from_utf8_lossy(&image.stdout).trim().to_string();
    if image.is_empty() {
        return Err("scripts/iot-xtensa.sh --image printed no image".into());
    }
    let output = Command::new("docker")
        .args([
            "run",
            "--rm",
            "-v",
            &format!("{}:/project", root.display()),
            "-w",
            "/project",
            &image,
            "bash",
            "-lc",
            script,
        ])
        .output()
        .map_err(|e| format!("docker: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "docker run {image} exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NM: &str = "\
3fcd97e0 00000000 A _stack_end_cpu0\n\
3fce9710 00000000 A _stack_start_cpu0\n\
4227ef20 0000089e t <iot_bsp_esp::boards::lckfb_szpi_esp32s3::Board>::new_camera\n\
42284c7c 00000224 t Camera::receive\n\
                 U drop_glue\n";

    fn fixture() -> Vec<Symbol> {
        parse_symbols(NM)
    }

    #[test]
    fn the_line_shapes_nm_prints_both_parse() {
        let symbols = fixture();
        assert_eq!(symbols.len(), 4, "{symbols:?}");
        assert_eq!(
            symbols[2],
            Symbol {
                address: 0x4227ef20,
                size: 0x89e,
                name: "<iot_bsp_esp::boards::lckfb_szpi_esp32s3::Board>::new_camera".into(),
            }
        );
        assert_eq!(symbols[3].address, 0x42284c7c);
    }

    #[test]
    fn the_span_comes_from_the_two_stack_symbols_and_the_floor_from_the_manifest() {
        let start = address_of(&fixture(), "_stack_start_cpu0").unwrap();
        let end = address_of(&fixture(), "_stack_end_cpu0").unwrap();
        let stack = Stack {
            start,
            end,
            floor: 57344,
        };
        assert_eq!(stack.span(), 65328);
        assert_eq!(stack.headroom(), 7984);
    }

    #[test]
    fn a_missing_stack_symbol_is_named_in_the_error() {
        let error = address_of(&fixture(), "_stack_start_cpu1").unwrap_err();
        assert_eq!(error, "the image has no _stack_start_cpu1");
    }

    #[test]
    fn the_floor_is_the_quoted_value_in_the_manifest() {
        assert_eq!(
            parse_stack_floor("ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM = \"57344\"").unwrap(),
            57344
        );
        assert!(parse_stack_floor("nothing here").is_err());
    }

    #[test]
    fn thousand_separators_only_open_between_digit_groups() {
        assert_eq!(with_commas(0), "0");
        assert_eq!(with_commas(999), "999");
        assert_eq!(with_commas(1000), "1,000");
        assert_eq!(with_commas(65328), "65,328");
    }

    fn put16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn elf_fixture() -> Vec<u8> {
        let names = b"\0.shstrtab\0.data\0.bss\0";
        let names_at = 52;
        let shoff = (names_at + names.len() + 3) & !3;
        let mut bytes = vec![0u8; shoff + 4 * 40];
        bytes[..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 1;
        bytes[5] = 1;
        bytes[6] = 1;
        put16(&mut bytes, 18, 94);
        put32(&mut bytes, 32, shoff as u32);
        put16(&mut bytes, 46, 40);
        put16(&mut bytes, 48, 4);
        put16(&mut bytes, 50, 1);
        bytes[names_at..names_at + names.len()].copy_from_slice(names);

        let strtab = shoff + 40;
        put32(&mut bytes, strtab, 1);
        put32(&mut bytes, strtab + 16, names_at as u32);
        put32(&mut bytes, strtab + 20, names.len() as u32);

        let data = shoff + 80;
        put32(&mut bytes, data, 11);
        put32(&mut bytes, data + 8, SHF_ALLOC);
        put32(&mut bytes, data + 12, 0x3fc9_42a0);
        put32(&mut bytes, data + 20, 0x5864);

        let bss = shoff + 120;
        put32(&mut bytes, bss, 17);
        put32(&mut bytes, bss + 8, SHF_ALLOC);
        put32(&mut bytes, bss + 12, 0x3fc9_9d00);
        put32(&mut bytes, bss + 20, 0x3fa38);
        bytes
    }

    #[test]
    fn sections_come_from_the_elf_header_with_names_and_addresses() {
        let parsed = parse_sections(&elf_fixture()).unwrap();
        assert_eq!(parsed.machine, 94);
        assert_eq!(parsed.sections.len(), 4);
        assert_eq!(parsed.sections[1].name, ".shstrtab");
        assert_eq!(
            parsed.sections[2],
            Section {
                name: ".data".into(),
                address: 0x3fc9_42a0,
                size: 0x5864,
                flags: SHF_ALLOC,
            }
        );
        assert_eq!(parsed.sections[2].name, ".data");
        assert_eq!(parsed.sections[2].size, 22_628);
    }

    #[test]
    fn a_non_elf_or_truncated_image_is_rejected_by_name() {
        assert_eq!(
            parse_sections(b"not an image").unwrap_err(),
            "not an ELF file"
        );
        let mut bad = elf_fixture();
        bad.truncate(60);
        assert!(parse_sections(&bad).unwrap_err().contains("section header"));
    }

    #[test]
    fn the_chip_is_inferred_from_the_elf_machine() {
        assert_eq!(Chip::from_machine(94).unwrap(), Chip::S3);
        assert_eq!(Chip::from_machine(243).unwrap(), Chip::C6);
        assert!(Chip::from_machine(3).unwrap_err().contains("--chip"));
        assert_eq!(Chip::parse("s3").unwrap(), Chip::S3);
        assert_eq!(Chip::parse("c6").unwrap(), Chip::C6);
        assert!(Chip::parse("c3").is_err());
    }

    #[test]
    fn the_default_image_follows_the_chip() {
        let s3 = default_elf(None).unwrap();
        assert_eq!(s3, default_elf(Some("s3")).unwrap());
        assert!(s3.ends_with("target/xtensa-esp32s3-none-elf/release/vanling"));
        let c6 = default_elf(Some("c6")).unwrap();
        assert!(c6.ends_with("target/riscv32imac-unknown-none-elf/release/vanling"));
        assert!(
            default_elf(Some("c3"))
                .unwrap_err()
                .contains("unknown chip")
        );
    }

    #[test]
    fn disassembly_is_xtensa_only() {
        let path = Path::new("image.elf");
        assert!(require_xtensa(path, 94).is_ok());
        let error = require_xtensa(path, 243).unwrap_err();
        assert!(error.contains("RISC-V"));
        assert!(error.contains("S3 only"));
    }

    #[test]
    fn each_chip_profile_matches_its_linker_script() {
        let s3 = Chip::S3.profile();
        assert_eq!(s3.dram_start, 0x3fc8_8000);
        assert_eq!(s3.rom_stack, 0x2000);
        assert_eq!(s3.reclaimed, Some(32 * 1024));
        let c6 = Chip::C6.profile();
        assert_eq!(c6.dram_start, 0x4080_0000);
        assert_eq!(c6.rom_stack, 0x2000);
        assert_eq!(c6.heap_symbol, Some("DRAM_HEAP"));
    }

    fn sym(address: u64, size: u64, name: &str) -> Symbol {
        Symbol {
            address,
            size,
            name: name.into(),
        }
    }

    fn section(name: &str, address: u64, size: u64) -> Section {
        Section {
            name: name.into(),
            address,
            size,
            flags: SHF_ALLOC,
        }
    }

    fn s3_sections() -> Vec<Section> {
        vec![
            section(".rwdata_dummy", 0x3fc8_8000, 0xc2a0),
            section(".data", 0x3fc9_42a0, 0x5864),
            section(".data.wifi", 0x3fc9_9b04, 0x1f0),
            section(".bss", 0x3fc9_9d00, 0x3fa38),
            section(".stack", 0x3fcd_9738, 0x1fc8),
            Section {
                name: ".rodata".into(),
                address: 0x4200_0000,
                size: 1000,
                flags: SHF_ALLOC,
            },
        ]
    }

    fn s3_symbols() -> Vec<Symbol> {
        vec![
            sym(0x3fcd_9738, 0, "_stack_end_cpu0"),
            sym(0x3fce_9710, 0, "_stack_start_cpu0"),
            sym(0x3fca_2480, 153_600, "FRAME_ARENA"),
            sym(0x3fcc_e45c, 16_400, "iot_core::drivers::media::MIC"),
        ]
    }

    fn s3_stack() -> Stack {
        Stack {
            start: 0x3fce_9710,
            end: 0x3fcd_9738,
            floor: 57_344,
        }
    }

    #[test]
    fn s3_static_ram_is_summed_from_sections_and_stack_symbols() {
        let report = build_ram(Chip::S3, &s3_sections(), &s3_symbols(), s3_stack()).unwrap();
        assert_eq!(report.window, 407_312);
        assert_eq!(report.static_total, 333_624);
        assert_eq!(report.fixed_static, 333_624);
        assert_eq!(report.heap_total, 0);
        assert_eq!(report.alignment, 12);
        assert_eq!(report.sections.len(), 4);
        assert_eq!(report.stack.span(), 65_496);
        assert_eq!(report.stack.headroom(), 8_152);
        assert_eq!(report.symbols.len(), 2);
        assert_eq!(report.symbols[0].name, "FRAME_ARENA");
        let text = format_ram(&report, 10);
        assert!(text.contains("S3 internal DRAM window: 407,312 B"));
        assert!(text.contains("65,496 B"));
        assert!(text.contains("FRAME_ARENA"));
        assert!(!text.contains(".rodata"));
    }

    #[test]
    fn c6_heap_symbol_is_reported_as_heap_not_fixed_static() {
        let sections = vec![section(".bss", 0x4080_0000, 0x5d638)];
        let symbols = vec![
            sym(0x4085_d638, 0, "_stack_end_cpu0"),
            sym(0x4087_c610, 0, "_stack_start_cpu0"),
            sym(
                0x4082_4d50,
                0x2e000,
                "iot_chip_esp::heap::esp32c6::DRAM_HEAP",
            ),
            sym(0x4080_0000, 1000, "small_buffer"),
        ];
        let stack = Stack {
            start: 0x4087_c610,
            end: 0x4085_d638,
            floor: 57_344,
        };
        let report = build_ram(Chip::C6, &sections, &symbols, stack).unwrap();
        assert_eq!(report.window, 517_648);
        assert_eq!(report.static_total, 382_520);
        assert_eq!(report.heap_total, 188_416);
        assert_eq!(report.fixed_static, 194_104);
        assert_eq!(report.heap.len(), 1);
        assert_eq!(
            report.heap[0].name,
            "iot_chip_esp::heap::esp32c6::DRAM_HEAP"
        );
        assert_eq!(report.symbols.len(), 1);
        assert_eq!(report.symbols[0].name, "small_buffer");
        assert_eq!(report.alignment, 0);
        let text = format_ram(&report, 10);
        assert!(text.contains("C6 internal DRAM window: 517,648 B"));
        assert!(text.contains("internal heap:"));
        assert!(text.contains("DRAM_HEAP"));
    }

    #[test]
    fn a_diff_names_the_section_and_symbol_that_took_the_stack() {
        let old = build_ram(Chip::S3, &s3_sections(), &s3_symbols(), s3_stack()).unwrap();
        let mut sections = s3_sections();
        sections[3].size += 1000;
        let mut symbols = s3_symbols();
        symbols[2].size += 1000;
        let stack = Stack {
            end: s3_stack().end + 1000,
            ..s3_stack()
        };
        let new = build_ram(Chip::S3, &sections, &symbols, stack).unwrap();
        let diff = diff_reports(&old, &new).unwrap();
        assert_eq!(diff.new_static, 334_624);
        assert_eq!(diff.new_stack, 64_496);
        assert_eq!(diff.symbols.len(), 1);
        assert_eq!(diff.symbols[0].name, "FRAME_ARENA");
        assert_eq!(diff.sections.len(), 1);
        assert_eq!(diff.sections[0].name, ".bss");
        let text = format_diff(&diff, 10);
        assert!(text.contains("fixed static:  333,624 -> 334,624 B (+1,000)"));
        assert!(text.contains("main stack:    65,496 -> 64,496 B (-1,000)"));
        assert!(text.contains("+1,000 B  FRAME_ARENA"));
        assert!(text.contains("+1,000 B  .bss"));
    }

    #[test]
    fn a_diff_refuses_to_compare_different_chips() {
        let s3 = build_ram(Chip::S3, &s3_sections(), &s3_symbols(), s3_stack()).unwrap();
        let sections = vec![section(".bss", 0x4080_0000, 0x5d638)];
        let symbols = vec![
            sym(0x4085_d638, 0, "_stack_end_cpu0"),
            sym(0x4087_c610, 0, "_stack_start_cpu0"),
        ];
        let stack = Stack {
            start: 0x4087_c610,
            end: 0x4085_d638,
            floor: 57_344,
        };
        let c6 = build_ram(Chip::C6, &sections, &symbols, stack).unwrap();
        let error = diff_reports(&s3, &c6).unwrap_err();
        assert!(error.contains("chips differ"));
    }

    #[test]
    fn an_explicit_chip_must_match_the_elf_machine() {
        let path = Path::new("image.elf");
        assert_eq!(resolve_chip(path, Some("s3"), 94).unwrap(), Chip::S3);
        assert_eq!(resolve_chip(path, None, 243).unwrap(), Chip::C6);
        let error = resolve_chip(path, Some("c6"), 94).unwrap_err();
        assert!(error.contains("not C6 (RISC-V)"));
        assert!(resolve_chip(path, Some("c3"), 94).is_err());
    }

    #[test]
    fn a_stack_below_dram_start_is_rejected() {
        let stack = Stack {
            start: 0x3fc8_8000,
            end: 0x3fc8_7ff0,
            floor: 57_344,
        };
        let error = build_ram(Chip::S3, &[], &[], stack).unwrap_err();
        assert!(error.contains("below S3 DRAM start"));
    }

    #[test]
    fn sections_above_the_stack_are_not_counted_as_static() {
        let sections = vec![
            section(".data", 0x3fc8_8000, 1000),
            section(".stack", 0x3fcd_9738, 8136),
        ];
        let symbols = vec![
            sym(0x3fce_9710, 0, "_stack_start_cpu0"),
            sym(0x3fcd_9738, 0, "_stack_end_cpu0"),
        ];
        let report = build_ram(Chip::S3, &sections, &symbols, s3_stack()).unwrap();
        assert_eq!(report.sections.len(), 1);
        assert_eq!(report.sections[0].name, ".data");
        assert_eq!(report.fixed_static, 333_624);
    }

    const RUNTIME_LOG: &str = "\
[DISPLAY] main stack 65496 B
[DISPLAY] stack peak 39213 B of 65496 B
[VOICE] encode base 29440 B of 65496 B
[DISPLAY] stack peak 38000 B of 65496 B
[STACK] core 1 peak 2880 B of 8192 B
[HEAP] 6291456 B at 0x3c580000 in PSRAM, of a 8388608-byte window
";

    #[test]
    fn runtime_log_reads_the_peaks_and_runtime_heap() {
        let log = parse_runtime_log(RUNTIME_LOG);
        assert_eq!(log.main_stack, Some(65_496));
        assert_eq!(
            log.display_peak,
            Some(Peak {
                used: 39_213,
                total: 65_496
            })
        );
        assert_eq!(
            log.encode_base,
            Some(Peak {
                used: 29_440,
                total: 65_496
            })
        );
        assert_eq!(
            log.core1_peak,
            Some(Peak {
                used: 2_880,
                total: 8_192
            })
        );
        assert_eq!(log.psram_heap, Some((6_291_456, 8_388_608)));
        assert_eq!(log.panics, 0);
        assert_eq!(log.stack_overflows, 0);
    }

    #[test]
    fn runtime_log_keeps_the_highest_peak_and_counts_panics() {
        let text = "\
[DISPLAY] stack peak 30000 B of 65496 B
[DISPLAY] stack peak 40000 B of 65496 B
thread 'main' panicked at src/main.rs:1:1
Stack overflow detected
";
        let log = parse_runtime_log(text);
        assert_eq!(log.display_peak.unwrap().used, 40_000);
        assert_eq!(log.panics, 1);
        assert_eq!(log.stack_overflows, 1);
    }

    #[test]
    fn runtime_report_compares_log_peaks_with_the_elf_stack() {
        let report = build_ram(Chip::S3, &s3_sections(), &s3_symbols(), s3_stack()).unwrap();
        let runtime = parse_runtime_log(RUNTIME_LOG);
        let text = format_runtime(&runtime, &report);
        assert!(text.contains("main stack (log): 65,496 B  (matches ELF)"));
        assert!(text.contains("display peak:     39,213 B of 65,496 B"));
        assert!(text.contains("in ELF 26,283 B"));
        assert!(
            text.contains("encode base:      29,440 B of 65,496 B  (above it in ELF 36,056 B)")
        );
        assert!(text.contains("PSRAM heap:       6,291,456 B of 8,388,608 B window"));
        let empty = format_runtime(&RuntimeLog::default(), &report);
        assert!(empty.contains("(no memory lines found)"));
    }
}
