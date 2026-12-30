+++
title = "RAM Accounting"
weight = 35
sort_by = "weight"
[extra]
source_file_hash = "1da72c8b0f8aef05533ac5c385b52719586114d4"
translated_at = "2026-12-30T10:06:34Z"
+++

# RAM Accounting

`iot-tool elf ram` splits internal RAM use into static sections, main stack and chip reservations, and can check a change against a baseline or a captured log. It only reads the ELF, `nm` and a host-side log; the device does not have to be attached.

## Static accounting

```sh
moon run iot:tool -- elf ram
moon run iot:tool -- elf ram --elf target/riscv32imac-unknown-none-elf/release/vanling
moon run iot:tool -- elf ram --top 20
```

The default image is the S3 product build. The chip is inferred from the ELF `e_machine` (Xtensa → S3, RISC-V → C6), or set with `--chip s3|c6`; an explicit chip must match the ELF architecture.

The internal DRAM window runs from `_stack_end_cpu0` to `_stack_start_cpu0` plus the chip profile's ROM boot stack:

- The start address, ROM stack (8 KiB), data cache (32 KiB, outside the linkable window) and PSRAM window come from the chip profile; S3 also has 32 KiB reclaimed DRAM, C6 does not.
- The main stack span is `_stack_start_cpu0 - _stack_end_cpu0`; the floor comes from `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM` in `apps/iot/.cargo/config.toml`, and the report shows the headroom above it.
- All `SHF_ALLOC` ELF sections inside `[start, _stack_end_cpu0)` are summed as static use; the gap between that sum and the bottom of the window is listed as alignment.
- `nm` symbols count when they sit inside the static span with non-zero size. Internal heap symbols registered in the profile (C6's `iot_chip_esp::heap::esp32c6::DRAM_HEAP`) are listed separately as internal heap; the rest are sorted by size as the largest fixed static symbols.

The report draws coloured bars for the window composition, each section and the largest symbols, and lists `available RAM` separately:

- `window free` is the unoccupied bytes in the linkable window; the window is exactly fixed static + internal heap + main stack + ROM stack, so it is usually 0 and the line spells out that sum.
- `stack above floor` is the main stack above its floor; it can only be reclaimed by lowering the floor, not allocated as runtime heap.
- `PSRAM free` exists in the ELF only as the window size; the `--log` `[HEAP]` line supplies runtime used and free bytes and draws the split.
- `--color auto|always|never` controls ANSI colour (by default only on a terminal without `NO_COLOR`); bar width comes from `COLUMNS`, clamped to 20–60 columns.

Chip profile constants correspond one-to-one with linker scripts and the esp-hal memory layout; add a profile before adding a chip:

- `apps/iot/crates/app/linker/esp32s3-main-stack.x` / `esp32c6-main-stack.x`
- `apps/iot/crates/chip-esp/src/heap/esp32c6.rs`
- `apps/iot/crates/chip-esp/src/chips/`

## Baseline and thresholds

```sh
moon run iot:tool -- elf ram --baseline old.elf --check
moon run iot:tool -- elf ram diff old.elf new.elf --top 20
moon run iot:tool -- elf ram --min-stack 65536
```

- `--baseline <old.elf>` appends a diff against the old image after the current report: fixed static, internal heap, main stack, stack floor, plus changed sections and symbol growth/shrink ordered by delta. `elf ram diff <old> <new>` prints that same diff directly; both images must belong to the same chip.
- `--min-stack <bytes>` exits non-zero when the main stack span falls below the byte count; `--check` uses the manifest stack floor as the threshold, and `--check <bytes>` is equivalent to an explicit threshold.
- With `--log`, `--check` also fails when the log contains a stack overflow.

## Runtime logs

```sh
moon run iot:tool -- log s3 --out /tmp/boot.log
moon run iot:tool -- elf ram --log /tmp/boot.log
```

`--log <file>` extracts runtime data from a device log and compares it with the ELF:

- `[DISPLAY] main stack <bytes>`, `[DISPLAY] stack peak <used> B of <total> B` and `[STACK] core 1 peak ...` keep the highest peak; the main-stack line is compared with the ELF main stack span, and the display peak reports headroom under both the logged total and the current ELF.
- `[VOICE] encode base <used> B of <total> B` gives main-stack height at the encode entry point and how many bytes remain above it in the current ELF.
- `[HEAP] <bytes> B ... in PSRAM, of a <window>-byte window` records the runtime PSRAM heap; the ELF only carries the window size.
- Lines containing `panicked at` and `Stack overflow detected` are counted separately.

## Limits

The ELF only reflects internal RAM statically linked into the image. Runtime malloc/heap allocations, task stack high-water marks and actual PSRAM heap use come from device logs or `/api/v1/state` `health` fields; they cannot be derived from the ELF. C6's `DRAM_HEAP` is a reserved array in the ELF, so the report lists its reservation, not what is free. An exact internal-RAM peak needs a device stack high-water measurement; PSRAM cannot hold task stacks or DMA descriptors and is not accessible while flash/cache are off.
