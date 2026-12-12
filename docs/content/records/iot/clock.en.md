+++
title = "Changing the CPU clock at runtime"
description = "esp-hal's docs state the frequencies are frozen; bypassing that and writing the registers really does move this board between 80/160/240, measured 1 : 2.00 : 2.95. A switch costs 1–50 µs, the tick is unaffected, and both cores agree."
weight = 72
sort_by = "weight"

[extra]
source_file_hash = "aef047954c726e5c9520d950d2cc6c9f0c8405f7"
translated_at = "2026-12-12T06:36:14Z"
+++

<!-- doc-audience: ai -->

# Changing the CPU clock at runtime: yes, but off the documented path

The current conclusions and traps from `clock-probe`. **This document records only figures measured on the board**; what is not measured is marked explicitly.

## esp-hal does not provide this capability

esp-hal 1.2.2's **Frozen Clock Frequencies** section states that frequencies are frozen once applied and cannot be changed. The runtime surface is only `cpu_clock()` / `xtal_clock()` (read), `RtcClock`, `PhyClockGuard` (prevents a clock from being turned off), `ModemClockController`, `init_radio_clocks` — **not one of them can change the CPU frequency**.

The only supported-API route is switching to `esp-idf-hal` (which wraps `esp_pm_configure` / `esp_pm_lock_*`); that is the `std` + FreeRTOS ecosystem, incompatible with this repository's `no_std` + embassy + bare metal, and the cost is a rewrite.

## What the off-path route can do

`set_cpu_clock` writes three public peripherals plus one ROM call, copying the reachable subset of esp-hal's `configure_cpu_clk_impl`:

| Register | Content |
| --- | --- |
| `SYSTEM.cpu_per_conf.cpuperiod_sel` | **2 bits**, the only field that actually changes |
| `SYSTEM.cpu_per_conf.pll_freq_sel` | constant `1` (PLL_480 always) |
| `SYSTEM.sysclk_conf.soc_clk_sel` | constant `1` (PLL source) |
| `LPWR.date.ldo_slave` | `0x7 >> (mhz / 80)` → `0x3` at 80, `0x1` at 160, `0x0` at 240 |
| `ets_update_cpu_frequency_rom(mhz)` | ROM tick calibration |

**No PLL reconfiguration, no flash cache flush, no waiting for lock.** All three presets' `pll_clk` is `PllClkConfig::_480`, and only the divider differs — the old comment saying "the 160/240 presets change the PLL off 480 and thereby break USB Serial/JTAG" **misread the source**, and a 240 MHz console that stays intact refutes it too.

**What is skipped**: on a frequency change esp-hal also writes the digital/RTC bias through `regi2c` and does PVT calibration; those are `pub(crate)` or private `fn`s and unreachable from outside. **Why it is still safe**: esp-hal writes that frequency's PVT bias on the way **up** to 240 and lowers it to save power on the way **down**; the probe **only ever goes down**, and a bias too high at a lower frequency is the conservative direction.

## Measured: the frequency really changes

One work unit (`#[inline(never)]` + `black_box`, 256×64 integer operations):

| Preset | Elapsed | Relative |
| --- | ---: | ---: |
| `_80MHz` | **1731 µs** | 1.00× |
| `_160MHz` | **864 µs** | 2.00× |
| `_240MHz` | **587 µs** | 2.95× |

`esp_hal::clock::cpu_clock()` still reports 240 MHz at all three — it reads the configuration tree, not the hardware, so the probe uses "the ratio of the same work at the three presets" as its evidence.

## Measured: the boot frequency does not affect the result

esp-hal has two bias sets (about dbias 28 at 240, about 27 below it), so booting at 80 MHz and climbing to 240 is under-driven; the failure mode is a reset, not damage. **The probe boots at 80 MHz and the whole run matches a 240 MHz boot bit for bit** (1730/864/582 µs; switching to 80/160/240 takes 48/56, 2/3, 1/2 µs; 128 consecutive switches at 1–2 µs each), with no under-drive and no reset.

**The boundary**: the probe runs about 0.24 s. That proves "it does not fail", not "it is optimal" or long-run reliable.

## Measured: switch cost and peripherals

| Switch to | Mean | Worst |
| --- | ---: | ---: |
| `_80MHz` | **50 µs** | 58 µs |
| `_160MHz` | **2 µs** | 3 µs |
| `_240MHz` | **1 µs** | 2 µs |

The first is dearer because the register page is touched for the first time; 128 consecutive switches hold at 1–2 µs with **no accumulated drift**. The literature's "whole-chip DVFS can take 6 ms, with decision intervals ≥20 ms" is a figure for voltage scaling on large chips; this board is a two-bit register write, three orders of magnitude apart.

Across a switch `Instant` advances 43–47 µs, and the work unit measured immediately afterwards is correct. Clock domains:

| Peripheral | Clock domain | After a CPU-only switch |
| --- | --- | --- |
| embassy tick (SYSTIMER) | XTAL/2 | unaffected |
| I2S / I2C / SPI / TimerGroup | APB | APB unmoved |
| USB Serial/JTAG | separate domain | unaffected (240 MHz measured) |

**No peripheral on the S3 hangs off the CPU clock.**

## Measured: no observable difference on the second core

`ets_update_cpu_frequency_rom` only acts on the current core, so core 1's ROM calibration is stale after a core 0 switch. The same work measured on each core: **core 0 585 µs / core 1 566 µs, a ratio of 1.03×**; 585 sits right on the 240 MHz single-core figure. **The stale ROM calibration produces no observable difference on this board** — but that is "one workload, one board", and code that depends on `ets_delay_us` being exact cannot assume both cores are right on the strength of it.

## Wired into the product

`ClockGovernor::apply` sits beside `demand::propose` in `render_loop`, resolving once per frame and writing the register only when the result changes. The decision is an `iot-core` type; the mapping and the register write are the chip's. The `speed=` term in `IOT_DEMAND` lets the whole chain be changed with only a build-time variable:

```sh
IOT_DEMAND="display=continuous,audio=continuous,speed=slow"
```

`[measured]` Product firmware: `[CLOCK] a page asked for Slow, but motion is running and needs Fast` + `running at _80MHz` — **an explicit setting is not arbitrated away, and the device it undercuts is named.**

The page wants to read "how fast is it running now": `ClockSink::mhz(speed)` defaults to `0` (when the sink cannot say), and `iot-chip-esp`'s `Clock` reports the reached preset through `clock_mhz()`; when `apply` returns `Some(applied)`, `GovernorSystem` writes `applied.running` through the sink into `DeviceManager::note_clock` → `DeviceState.clock_mhz` (only on a change), which `WebState.health.clock` publishes to `state`. The number on the page is therefore the one the registers got, and the C6's "asked Fast, got Normal" shows the reached preset rather than the request.

The cost is in the same run: `@240` gives 49–50 repaints per 2 s / 48% / worst render 4 ms; `@80` gives 19–27 / 24% / 10 ms. **Downclocking does not manufacture idle; it spreads the same work over more wall clock** — and every frame has a deadline.

## The table really makes a choice for the first time

| Devices running | Clock |
| --- | --- |
| motion + audio + display (the default boot shape) | **240 MHz** |
| **motion alone** | **80 MHz** |

All three paths were verified: `Auto` fully loaded gives 240, `Auto` with only motion gives 80, and an explicit `speed=slow` forces 80 with a warn. Where each row comes from:

| device | worst @240 | ×3 | row |
| --- | ---: | ---: | --- |
| Interaction (touch poll) | 3 ms | 9 ms | Slow |
| Motion | 3 ms | 9 ms | **Slow** |
| Audio (AEC tick) | 13.3 ms | 40 ms | Fast |
| Camera (capture poll) | 8 ms | 24 ms | Fast |
| Display (render) | 4 ms | 12 ms | Fast |

- **Motion is 3 ms at both 240 and 80**: its cost is almost entirely I2C wait and does not scale with the clock, making it the only row downclocking does not affect.
- **Display is charged the 4 ms render, not the 16 ms panel write**: the 16 ms is wall time and does not change with frequency. Before chunking it really was a busy wait (the Audio page's 44 frames × 18.6 ms went into `[DISPLAY] held`), it simply does not scale; after chunking `longest chunk` is 1–2 ms, and after the move the whole span is off core 0.
- The per-source worst cases were already there: `input.rs` reports `worst source: button 0 ms, touch 1-3 ms, motion 3 ms, capture 5-8 ms` every window.

## The table cannot answer the whole loop's worst case

Per-source worst cases do not add up to one loop's worst case: `@240`'s slowest single source (capture poll) is 5–8 ms, while **the whole loop's worst is 10–13 ms**. More than one source comes due in a loop, so **rows that each qualify on their own need not qualify together**.

**The whole loop's worst case is the binding constraint**, because the 30 ms bound is stated over a single hold: `@80` with every device on has a slowest single source of 20–21 ms and a **whole-loop worst of 25–26 ms** — 83% used, and any extra work busts the bound.

One correction in passing: 13 ms @240 to 26 ms @80 is **2.0×**, not 3× — a portion does not scale with the clock. The table's "×3" is conservative and leans towards allowing slow. **Not measured**: which sources actually stack in one loop and by how much (`input.rs` reports only the whole loop's worst, with no per-source timestamps).

## The table follows the chip

Every row is a **worst hold measured on this board** (wall clock); the same deadline is a longer hold on a slower core, so **the numbers cannot live in a layer that cannot see the chip**. `speed_for` is a trait, implemented per chip:

| Layer | Content |
| --- | --- |
| `iot-core::demand` | `Speed` / `SpeedRequest` / `SpeedTable` / `ClockSink` / `resolve_speed` / `speed_shortfall` / `ClockGovernor` — mechanism, no numbers |
| `iot-chip-esp` | one `Table` per chip, `Speed → CpuClock`, the `Clock` that implements `ClockSink` |
| `iot-app` | two log lines in `render_loop`, **no longer knows `CpuClock` exists** |

**The table comes off the sink** (`ClockSink::Table`, an associated type): a row says how long a device holds **on that chip**, so pairing one chip's table with another chip's `set_speed` computes a deadline for a chip that is not running. The associated type turns that pairing into a compile error.

`Governor` lives in core, the same shape as `RenderController`: stateful, `&mut self`, acts only on change, effect injected, returns "did anything move". `&mut self` buys three things back: the tests split (a static would pack four assertions into one sequential walk), two `run()`s do not tread on each other, and core need not pull in `log` (`apply` returns a structured `Applied`). A clock switch costs a few microseconds per frame (0.25% of 20 ms); **the genuinely expensive thing is one serial line per frame** (2634 µs at 80 MHz), and the dedup is to save the log.

The two parts differ: S3 80/160/**240**, C6 80/**160** (that is its top). **Not one row of the C6's table has been measured**, and it is deliberately all `Fast` — **an unmeasured worst case on a chip is not a small one**. Handing the C6 the S3's three rows was wrong.

`set_speed` returns **the speed actually reached**, not the one asked for: S3 `Fast → Fast`, C6 `Fast → Normal`, and `Clock` compares the two and reports "asked Fast, this part reached Normal" — no panic, no silence, no lie. **The `set_cpu_clock` off-path caveat does not hold on the C6**: esp-hal has no runtime clock-change interface on the C6, so `set_speed` merely accepts the request without moving the clock; that is written in a comment rather than hidden.

This path does not need the board to test: `ClockGovernor::apply` takes its sink injected from the bin, and the host side passes a recording sink and asserts "is what was asked what it reached". The C6's downgrade is pinned on the host as `Some(Normal)`.

## An existing defect in the way

The release build of `vanling` previously did not compile, and `check-s3` could not see it (`cargo check` runs no codegen), while `build-s3` / `image-s3` are `runInCI: false`. The symptom is the Xtensa backend aborting: `Cannot select: i32 = XtensaISD::PCREL_WRAPPER TargetConstantPool`, in `Board::new`, on `DMA_CH2::INFO`, a symbol holding interrupt handler pointers.

Ruled out: not introduced here (a `git stash` reproduces it too), not LTO (it fails with it off), not inlining depth itself. What works is putting `#[inline(never)]` on `new_dvp`, keeping the DVP construction out of `Board::new`; the cost is one optimisation opportunity on a one-shot bring-up, unmeasured.

## Not measured, and deliberately not done

- **Power**: the probe never lowers the bias, so it cannot measure a real saving. A deliberate trade.
- **APB frequency**: explicitly not done; it would move I2S/I2C/SPI/TimerGroup and USB Serial/JTAG, and the failure mode is a bricked board.
- **Light sleep**: esp-hal 1.2.2 has no such API.
- **Continued validity across esp-hal upgrades**: depends on `configure_cpu_clk_impl`'s current shape.
- **Long-run reliability**: the whole run is about 0.24 s.

## Four pits the probe itself fell into

1. **LTO deleted the work loop**: all three presets reported 21/20/21 µs, which was the cost of two clock reads. Fixed with `#[inline(never)]` + `black_box`.
2. **The second-core read was ordered backwards**: it read core 1 inside `measure()`, while the handshake came after, and got `u64::MAX`. Changed to: switching done → signal → read locally → wait for the peer.
3. **The log went inside the timed function**: the `log::info!` in `switch()` was wrapped by `cost()`, so a switch at 80 MHz read as 2634 µs against a real 48 µs. The log moved to the callers.
4. **Both cores measured at once and slowed each other down**: signalling before reading locally put core 1's startup on the same memory as `local_reading()`, so both readings landed in the 160 MHz range (861/830 µs) while the chip was at 240. Reading locally first gives 585/566 µs.

③ and ④ share a feature: **both produced numbers that looked normal**, with nothing failing; what caught them was "the ratio is wrong" and "the absolute values landed in the wrong band".

## Related

- [The AEC's CPU budget](@/records/iot/aec.en.md) — 240 MHz is forced from the AEC side: at 80 MHz the delay search alone busts the 30 ms bound.
