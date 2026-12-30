//! Terminal rendering of RAM reports: coloured bars, composition charts and diffs.

use std::fmt::Write as _;

use crate::elf::{Delta, RamDiff, RamReport, RuntimeLog, with_commas};

fn push_line(out: &mut String, args: std::fmt::Arguments) {
    let _ = out.write_fmt(args);
    out.push('\n');
}

fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

impl ColorChoice {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "auto" => Ok(Self::Auto),
            "always" => Ok(Self::Always),
            "never" => Ok(Self::Never),
            other => Err(format!(
                "--color: expected auto, always or never (got {other})"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub color: bool,
    pub width: usize,
}

impl Style {
    pub fn plain() -> Self {
        Self {
            color: false,
            width: 40,
        }
    }

    pub fn from_choice(choice: ColorChoice) -> Self {
        use std::io::IsTerminal;
        let color = match choice {
            ColorChoice::Always => true,
            ColorChoice::Never => false,
            ColorChoice::Auto => {
                std::io::stdout().is_terminal()
                    && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
            }
        };
        let width = std::env::var("COLUMNS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .map(|columns| columns.saturating_sub(30).clamp(20, 60))
            .unwrap_or(40);
        Self { color, width }
    }
}

pub(crate) const FIXED_COLOR: &str = "38;5;39";
pub(crate) const HEAP_COLOR: &str = "38;5;170";
pub(crate) const STACK_COLOR: &str = "38;5;41";
pub(crate) const ROM_COLOR: &str = "38;5;220";
pub(crate) const FREE_COLOR: &str = "38;5;240";
pub(crate) const UP_COLOR: &str = "38;5;203";
pub(crate) const DOWN_COLOR: &str = "38;5;41";

fn paint(style: Style, code: &str, text: &str) -> String {
    if style.color && !text.is_empty() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

pub(crate) fn cells(size: u64, total: u64, width: usize) -> usize {
    if total == 0 || size == 0 || width == 0 {
        return 0;
    }
    let exact = (size as u128 * width as u128 + total as u128 / 2) / total as u128;
    (exact as usize).clamp(1, width)
}

fn bar(size: u64, total: u64, glyph: char, code: &str, style: Style) -> String {
    let width = style.width;
    let filled = cells(size, total, width);
    let mut out = paint(style, code, &glyph.to_string().repeat(filled));
    let empty = width.saturating_sub(filled);
    if empty > 0 {
        out.push_str(&paint(style, FREE_COLOR, &"·".repeat(empty)));
    }
    out
}

pub(crate) fn composition(parts: &[(u64, char, &str)], total: u64, style: Style) -> String {
    let width = style.width;
    if total == 0 {
        return paint(style, FREE_COLOR, &"·".repeat(width));
    }
    let mut out = String::new();
    let mut previous = 0usize;
    let mut cumulative = 0u64;
    for (size, glyph, code) in parts {
        cumulative = cumulative.saturating_add(*size);
        let end = ((cumulative.min(total) as u128 * width as u128 + total as u128 / 2)
            / total as u128) as usize;
        let count = end.saturating_sub(previous);
        previous = end;
        if count > 0 {
            out.push_str(&paint(style, code, &glyph.to_string().repeat(count)));
        }
    }
    if previous < width {
        out.push_str(&paint(style, FREE_COLOR, &"·".repeat(width - previous)));
    }
    out
}

fn legend_entry(
    style: Style,
    glyph: char,
    code: &str,
    label: &str,
    value: u64,
    total: u64,
) -> String {
    format!(
        "{} {label} {:.1}%",
        paint(style, code, &glyph.to_string()),
        percent(value, total)
    )
}

fn usage_row(
    out: &mut String,
    label: &str,
    size: u64,
    window: u64,
    mark: (char, &str),
    style: Style,
    note: &str,
) {
    let (glyph, code) = mark;
    let line = format!(
        "{:<20} {:>10} B  {:>5.1}%  {}",
        label,
        with_commas(size),
        percent(size, window),
        bar(size, window, glyph, code, style)
    );
    if note.is_empty() {
        push_line(out, format_args!("{line}"));
    } else {
        push_line(out, format_args!("{line}  {note}"));
    }
}

pub fn format_ram(report: &RamReport, top: usize, style: Style) -> String {
    let mut out = String::new();
    let window = report.window;
    let span = report.stack.span();
    push_line(
        &mut out,
        format_args!(
            "{} internal DRAM window: {} B (linkable)",
            report.chip.name(),
            with_commas(window)
        ),
    );
    let free = window.saturating_sub(
        report
            .fixed_static
            .saturating_add(report.heap_total)
            .saturating_add(span)
            .saturating_add(report.rom_stack),
    );
    let mut parts = vec![(report.fixed_static, '█', FIXED_COLOR)];
    if report.heap_total > 0 {
        parts.push((report.heap_total, '▓', HEAP_COLOR));
    }
    parts.push((span, '▒', STACK_COLOR));
    parts.push((report.rom_stack, '░', ROM_COLOR));
    parts.push((free, '·', FREE_COLOR));
    push_line(&mut out, format_args!("\ncomposition"));
    push_line(
        &mut out,
        format_args!(
            "  [{}] {:.1}% used · {:.1}% free",
            composition(&parts, window, style),
            percent(window.saturating_sub(free), window),
            percent(free, window)
        ),
    );
    let mut legend = vec![legend_entry(
        style,
        '█',
        FIXED_COLOR,
        "fixed static",
        report.fixed_static,
        window,
    )];
    if report.heap_total > 0 {
        legend.push(legend_entry(
            style,
            '▓',
            HEAP_COLOR,
            "internal heap",
            report.heap_total,
            window,
        ));
    }
    legend.push(legend_entry(
        style,
        '▒',
        STACK_COLOR,
        "main stack",
        span,
        window,
    ));
    legend.push(legend_entry(
        style,
        '░',
        ROM_COLOR,
        "ROM stack",
        report.rom_stack,
        window,
    ));
    legend.push(legend_entry(style, '·', FREE_COLOR, "free", free, window));
    push_line(&mut out, format_args!("  {}", legend.join("  ")));

    push_line(&mut out, format_args!("\navailable RAM"));
    let parts_sum = report
        .fixed_static
        .saturating_add(report.heap_total)
        .saturating_add(span)
        .saturating_add(report.rom_stack);
    push_line(
        &mut out,
        format_args!(
            "  {:<17} {:>10} B  {:>5.1}%  fixed {} + heap {} + stack {} + ROM {} = {} B{}",
            "window free",
            with_commas(free),
            percent(free, window),
            with_commas(report.fixed_static),
            with_commas(report.heap_total),
            with_commas(span),
            with_commas(report.rom_stack),
            with_commas(parts_sum),
            if free == 0 { " (fully allocated)" } else { "" }
        ),
    );
    push_line(
        &mut out,
        format_args!(
            "  {:<17} {:>10} B  {:>5.1}%  headroom above the {} B floor; reclaimable only by lowering it",
            "stack above floor",
            with_commas(report.stack.headroom()),
            percent(report.stack.headroom(), window),
            with_commas(report.stack.floor),
        ),
    );
    match report.psram {
        Some(psram) => push_line(
            &mut out,
            format_args!(
                "  {:<17} {:>10}    --  window {} B; runtime use is not in the ELF (pass --log to measure)",
                "PSRAM free",
                "--",
                with_commas(psram)
            ),
        ),
        None => push_line(
            &mut out,
            format_args!(
                "  {:<17} {:>10}    --  this chip has no PSRAM window",
                "PSRAM free", "--"
            ),
        ),
    }

    push_line(&mut out, format_args!("\nusage by region"));
    usage_row(
        &mut out,
        "  fixed static:",
        report.fixed_static,
        window,
        ('█', FIXED_COLOR),
        style,
        "",
    );
    for section in &report.sections {
        usage_row(
            &mut out,
            &format!("    {}", section.name),
            section.size,
            window,
            ('█', FIXED_COLOR),
            style,
            "",
        );
    }
    if report.alignment > 0 {
        usage_row(
            &mut out,
            "    (alignment)",
            report.alignment,
            window,
            ('█', FIXED_COLOR),
            style,
            "",
        );
    }
    if report.heap_total > 0 {
        let names: Vec<&str> = report
            .heap
            .iter()
            .map(|symbol| symbol.name.as_str())
            .collect();
        usage_row(
            &mut out,
            "  internal heap:",
            report.heap_total,
            window,
            ('▓', HEAP_COLOR),
            style,
            &names.join(", "),
        );
    }
    usage_row(
        &mut out,
        "  main stack:",
        span,
        window,
        ('▒', STACK_COLOR),
        style,
        &format!(
            "(floor {} B, above floor {} B)",
            with_commas(report.stack.floor),
            with_commas(report.stack.headroom())
        ),
    );
    usage_row(
        &mut out,
        "  ROM boot stack:",
        report.rom_stack,
        window,
        ('░', ROM_COLOR),
        style,
        "",
    );
    if let Some(reclaimed) = report.reclaimed {
        push_line(
            &mut out,
            format_args!(
                "  reclaimed DRAM: {:>10} B  (outside the linkable window)",
                with_commas(reclaimed)
            ),
        );
    }
    push_line(
        &mut out,
        format_args!(
            "  data cache:     {:>10} B  (outside the linkable window)",
            with_commas(report.cache)
        ),
    );
    if let Some(psram) = report.psram {
        push_line(
            &mut out,
            format_args!(
                "  PSRAM window:   {:>10} B  (runtime heap is not in the ELF)",
                with_commas(psram)
            ),
        );
    }
    if top > 0 && !report.symbols.is_empty() {
        push_line(&mut out, format_args!("\nlargest fixed static symbols:"));
        for symbol in report.symbols.iter().take(top) {
            push_line(
                &mut out,
                format_args!(
                    "  {:>10} B  {:>5.1}%  {}  {}",
                    with_commas(symbol.size),
                    percent(symbol.size, window),
                    bar(symbol.size, window, '█', FIXED_COLOR, style),
                    symbol.name
                ),
            );
        }
    }
    out
}

fn signed_with_commas(value: i64) -> String {
    if value >= 0 {
        format!("+{}", with_commas(value as u64))
    } else {
        format!("-{}", with_commas(value.unsigned_abs()))
    }
}

fn delta_bar(delta: i64, scale: u64, style: Style) -> String {
    if delta == 0 || scale == 0 {
        return String::new();
    }
    let n = ((delta.unsigned_abs() as u128 * style.width as u128 + scale as u128 / 2)
        / scale as u128) as usize;
    let n = n.clamp(1, style.width);
    let code = if delta > 0 { UP_COLOR } else { DOWN_COLOR };
    paint(style, code, &"█".repeat(n))
}

fn delta_line(line: String, delta: i64, scale: u64, style: Style) -> String {
    let bar = delta_bar(delta, scale, style);
    if bar.is_empty() {
        line
    } else {
        format!("{line}  {bar}")
    }
}

fn max_delta<'a>(deltas: impl Iterator<Item = &'a Delta>) -> u64 {
    deltas
        .map(|delta| delta.delta.unsigned_abs())
        .max()
        .unwrap_or(0)
}

pub fn format_diff(diff: &RamDiff, top: usize, style: Style) -> String {
    let mut out = String::new();
    let fixed_delta = diff.new_fixed as i64 - diff.old_fixed as i64;
    let heap_delta = diff.new_heap as i64 - diff.old_heap as i64;
    let stack_delta = diff.new_stack as i64 - diff.old_stack as i64;
    let floor_delta = diff.new_floor as i64 - diff.old_floor as i64;
    let summary_scale = [fixed_delta, heap_delta, stack_delta, floor_delta]
        .into_iter()
        .map(|delta| delta.unsigned_abs())
        .max()
        .unwrap_or(0);
    let sections_scale = max_delta(diff.sections.iter());
    let symbols_scale = max_delta(diff.symbols.iter());
    push_line(&mut out, format_args!("RAM diff ({}):", diff.chip.name()));
    push_line(
        &mut out,
        format_args!(
            "{}",
            delta_line(
                format!(
                    "  fixed static:  {} -> {} B ({})",
                    with_commas(diff.old_fixed),
                    with_commas(diff.new_fixed),
                    signed_with_commas(fixed_delta)
                ),
                fixed_delta,
                summary_scale,
                style
            )
        ),
    );
    if diff.old_heap > 0 || diff.new_heap > 0 {
        push_line(
            &mut out,
            format_args!(
                "{}",
                delta_line(
                    format!(
                        "  internal heap: {} -> {} B ({})",
                        with_commas(diff.old_heap),
                        with_commas(diff.new_heap),
                        signed_with_commas(heap_delta)
                    ),
                    heap_delta,
                    summary_scale,
                    style
                )
            ),
        );
    }
    push_line(
        &mut out,
        format_args!(
            "{}",
            delta_line(
                format!(
                    "  main stack:    {} -> {} B ({})",
                    with_commas(diff.old_stack),
                    with_commas(diff.new_stack),
                    signed_with_commas(stack_delta)
                ),
                stack_delta,
                summary_scale,
                style
            )
        ),
    );
    if diff.old_floor != diff.new_floor {
        push_line(
            &mut out,
            format_args!(
                "{}",
                delta_line(
                    format!(
                        "  stack floor:   {} -> {} B ({})",
                        with_commas(diff.old_floor),
                        with_commas(diff.new_floor),
                        signed_with_commas(floor_delta)
                    ),
                    floor_delta,
                    summary_scale,
                    style
                )
            ),
        );
    }
    push_line(&mut out, format_args!("sections:"));
    if diff.sections.is_empty() {
        push_line(&mut out, format_args!("  (unchanged)"));
    } else {
        for section in &diff.sections {
            push_line(
                &mut out,
                format_args!(
                    "{}",
                    delta_line(
                        format!(
                            "  {:>10} B  {}  ({} -> {} B)",
                            signed_with_commas(section.delta),
                            section.name,
                            with_commas(section.old),
                            with_commas(section.new)
                        ),
                        section.delta,
                        sections_scale,
                        style
                    )
                ),
            );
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
            push_line(&mut out, format_args!("symbols:\n  (unchanged)"));
        } else {
            if !grew.is_empty() {
                push_line(&mut out, format_args!("symbol growth:"));
                for symbol in grew {
                    push_line(
                        &mut out,
                        format_args!(
                            "{}",
                            delta_line(
                                format!(
                                    "  {:>10} B  {}  ({} -> {} B)",
                                    signed_with_commas(symbol.delta),
                                    symbol.name,
                                    with_commas(symbol.old),
                                    with_commas(symbol.new)
                                ),
                                symbol.delta,
                                symbols_scale,
                                style
                            )
                        ),
                    );
                }
            }
            if !shrank.is_empty() {
                push_line(&mut out, format_args!("symbol shrink:"));
                for symbol in shrank {
                    push_line(
                        &mut out,
                        format_args!(
                            "{}",
                            delta_line(
                                format!(
                                    "  {:>10} B  {}  ({} -> {} B)",
                                    signed_with_commas(symbol.delta),
                                    symbol.name,
                                    with_commas(symbol.old),
                                    with_commas(symbol.new)
                                ),
                                symbol.delta,
                                symbols_scale,
                                style
                            )
                        ),
                    );
                }
            }
        }
    }
    out
}

pub fn format_runtime(runtime: &RuntimeLog, report: &RamReport, style: Style) -> String {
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
        push_line(
            &mut out,
            format_args!(
                "  main stack (log): {} B  ({note})  {}",
                with_commas(stack),
                bar(stack, elf_stack, '▒', STACK_COLOR, style)
            ),
        );
        any = true;
    }
    if let Some(peak) = runtime.display_peak {
        push_line(
            &mut out,
            format_args!(
                "  display peak:     {} B of {} B  (headroom at log {} B, in ELF {} B)  {}",
                with_commas(peak.used),
                with_commas(peak.total),
                with_commas(peak.total.saturating_sub(peak.used)),
                with_commas(elf_stack.saturating_sub(peak.used)),
                bar(peak.used, elf_stack, '▒', STACK_COLOR, style)
            ),
        );
        any = true;
    }
    if let Some(peak) = runtime.encode_base {
        push_line(
            &mut out,
            format_args!(
                "  encode base:      {} B of {} B  (above it in ELF {} B)  {}",
                with_commas(peak.used),
                with_commas(peak.total),
                with_commas(elf_stack.saturating_sub(peak.used)),
                bar(peak.used, elf_stack, '▒', STACK_COLOR, style)
            ),
        );
        any = true;
    }
    if let Some(peak) = runtime.core1_peak {
        push_line(
            &mut out,
            format_args!(
                "  core 1 peak:      {} B of {} B  (headroom {} B)  {}",
                with_commas(peak.used),
                with_commas(peak.total),
                with_commas(peak.total.saturating_sub(peak.used)),
                bar(peak.used, peak.total, '▒', STACK_COLOR, style)
            ),
        );
        any = true;
    }
    if let Some((heap, window)) = runtime.psram_heap {
        let free = window.saturating_sub(heap);
        push_line(
            &mut out,
            format_args!(
                "  PSRAM heap:       {} B of {} B window  free {} B ({:.1}%)",
                with_commas(heap),
                with_commas(window),
                with_commas(free),
                percent(free, window)
            ),
        );
        push_line(
            &mut out,
            format_args!(
                "    [{}] used {:.1}% · free {:.1}%",
                composition(
                    &[(heap, '▓', HEAP_COLOR), (free, '·', FREE_COLOR)],
                    window,
                    style
                ),
                percent(heap, window),
                percent(free, window)
            ),
        );
        any = true;
    }
    if runtime.panics > 0 || runtime.stack_overflows > 0 {
        push_line(
            &mut out,
            format_args!(
                "  panics in log:    {} (stack overflow: {})",
                runtime.panics, runtime.stack_overflows
            ),
        );
        any = true;
    }
    if !any {
        push_line(&mut out, format_args!("  (no memory lines found)"));
    }
    out
}
