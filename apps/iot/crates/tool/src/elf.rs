//! Reading a built image: the main stack's span, a symbol, an address, a disassembly.
//!
//! The numbers come from `nm` on the host. Only the disassembly and `--line` need the esp
//! toolchain, which lives in the Docker image the build already uses; its name is asked of
//! `scripts/iot-xtensa.sh` so the toolchain version has one home.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The main stack, as the linker finally laid it out.
#[derive(Debug, PartialEq, Eq)]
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

pub fn default_elf() -> PathBuf {
    iot_dir().join("target/xtensa-esp32s3-none-elf/release/vanling")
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
    let start = address_of(&symbols, "_stack_start_cpu0")?;
    let end = address_of(&symbols, "_stack_end_cpu0")?;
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
}
