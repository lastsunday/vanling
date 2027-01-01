+++
title = "Logging Implementation Record"
weight = 82
sort_by = "weight"
[extra]
source_file_hash = "b4b3ebb63600555cdc5b6c153720ac661ab5d4be"
translated_at = "2027-01-01T09:45:41Z"
+++

<!-- doc-audience: ai -->

# Logging Implementation Record

Current constraints and traps of the product firmware's serial log. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** a unit test covers it, **`[measured]`** there is a hardware measurement with a reproduction, **`[as-reported]`** not reproduced, recorded only as a lead.

## Default `info`: zero lines in steady state is normal

`[measured]` The default product build after the change has only 35 lines in 80 s, the last at 6.2 s, then nothing for 73.8 s; with `IOT_LOG_LEVEL=debug` the same build has 137 lines in 40 s. Before the change, of 169 lines 81 were `[DISPLAY]`, 25 `[WIFI]` and 22 `[PLAY]`, all the same sentence repeated per window, and the questions they answer do not change in steady state.

**The test for silence not being a hang is the `[IOT] boot complete` and `[HW] N devices: …` after `[IOT] log level …`**: with those two lines present, a quiet serial port is steady state.

Reproduction: `espflash monitor --non-interactive --port <s3> --chip esp32s3 -a watchdog-reset`, cutting one section before and one after toggling any input.

## Every `[HW]` line comes from the hardware

`[test]` `SelfCheck { name, id, check }` in `hardware.rs`: a driver reports its own name, its own bus address, and answers one self-check on the spot. The board only hands the objects over; it writes neither the names nor the outcome — the old version had all three written by hand, so swapping a driver or miswiring a part changed nothing.

- The second column is `Option<Address>`; the SPI panel, the RMT light and the GPIO button have no address, so the column stays blank.
- `(read)` means one real read from the part (WHO_AM_I, chip id, the GC2145's ID, the ES7210's config register, the touch GESTURE_ID); `(declared)` means there is no readback path and only the board can declare it.
- **A line exists only for a slot the board actually wires**: seven on the S3, two on the C6. The six the C6 lacks do not even get a line — restating `Cargo.toml` is not an observation; a slot that is wired but did not come up (`None`) still keeps a line as `absent (read)`.
- The summary line is counted from the lines themselves, so `N` disagreeing with the split can only mean one line was missed in counting.

## One knob for the level, and one place that holds it

`[test]` The parse of `configured_level` (`chip-esp`); `build_env.rs` holds `IOT_LOG_LEVEL` to being listed in `FORWARDED_ENV` in `scripts/iot-xtensa.sh`.

`IOT_LOG_LEVEL=error|warn|info|debug|trace`, `info` when unset, and **a name it does not recognise falls back to `info` rather than going silent**: a single wrong letter should cost only the telemetry that was meant to be raised. The level is taken with `option_env!`, and `enabled()` reads `log::max_level()` rather than keeping its own copy — two states are two answers that can contradict each other.

**Per-tag filtering was not implemented**: one global knob is enough, and a second dimension adds a second "why is this line missing" to investigate. The tags keep that door open: if it ever needs to be switched off per domain, `enabled()` can dispatch on `metadata.target()`.

`init_logging` is implemented once in `chip-esp` and shared by both chips. The boot line `[IOT] log level INFO (IOT_LOG_LEVEL)` is the only evidence of exactly how quiet this image is.

## Events are `info`, telemetry is `debug`, a crossed bound is `warn`

| Line | Level | Rule |
| --- | --- | --- |
| Boot inventory (`[HW]`, `[CREDS]`, `[HEAP]`, `[CLOCK]`, `[MOTION]`, `[DEMAND]`) | `info` | Exactly once per boot |
| State transitions (page, link phase and address, light, setup mode) | `info`, **only on change** | The same phase repeated is not an event |
| User actions (tap, hold, panel requests) | `info` | Someone is pressing; that must leave a trace |
| Frame cost and stack peak, feed cadence, link heartbeat, scan lists, register dumps | `debug` | Repeats per window; the steady-state answer does not change |
| One single hold ≥ 30 ms, one frame write > 20 ms or duty > 25%, a feed late or under 95% of nominal, a degraded part, a DMA restart | `warn` | Only a crossed threshold is an event |

When one sentence is both telemetry and a fault, `log::log!(level, …)` writes it once and gives it both (`paint.rs` frame cost, `input.rs` executor hold, `playback.rs` feed cadence). **`warn` staying in an `info` build is deliberate**: a warn on the serial port is a reading that should not have happened.

`[measured]` The boot-time `[INPUT] held the executor 1970 ms … worst single hold 600 ms; worst source: motion 598 ms` is real cost (the motion driver waiting for the first sample group); afterwards the worst single hold inside every 5 s window is under 5 ms, so it dropped to `debug`. It keeps its `warn` shape because its first window really did cross the bound.

## A change comparison must cover every write entry point

`[measured]` Page changes used to be compared only in the `Intent::Operation` branch, while **the end of the splash arrives as an `Intent::Business`** (`SplashOver`). The boot-time `Splash → Ambient` therefore never printed, `last_page` stayed at `Splash`, and the first touch reported the page that had been drawn long before: `[00:00:22.745] page is now Ambient`, while the page had already been Ambient at `00:00:02.7`.

The comparison now sits outside the `match`, shared by both entry points. **Quieting is not enough; the change detector itself must cover every write entry point** — otherwise a quiet log keeps a real event with the wrong timestamp, which is harder to find than noise.

## Filtering happens before formatting

`log::debug!` **does not format its arguments** when the level is off; the cost is one atomic read and a branch, so demoted periodic lines barely touch the executor. The constraint: **arguments to a demoted line must be cheap** (`&'static str`, integers, struct fields already in hand) — do not `format!` or read I2C just for that line.

`[measured]` **Removing lines does not save executor time**: before, `1426 ms of 5002 ms`; after, `1417 ms of 5000 ms` — within 0.2%. The USB CDC serial write never entered that account. What was bought is **the reader's time**, not CPU; saving CPU needs the level filter to skip formatting, which only matters for calls that carry something large by value.

## Tags follow "who is speaking"

`[MIC]` → `[AUDIO]`, `[SPEAKER]` → `[PLAY]`, `[TOUCH]` → `[INPUT]`, `[RADIO]` → `[WIFI]`, `[PSRAM]` → `[HEAP]`, `[BACKLIGHT]` → `[DISPLAY]`.

The rule is **one tag per module**, not one per peripheral: the microphone and the speaker are two ends of the same capture/playback path, touch and the button are two ends of one input path, PSRAM is the heap, the backlight is part of the panel, and the radio serves only Wi-Fi.

## System log storage: fixed line ring, whole lines and adjustable flush

`[test]` `log::Log` still formats `[hh:mm:ss.mmm] LEVEL - msg` and writes USB CDC in `chip-esp/src/logging.rs`; at the same time every line goes into a static 8 KiB line ring (`LineRing<8192>` in `ui-core/src/drivers/log_ring.rs`, one line capped at 256 B, dropping the oldest complete line on overflow and counting dropped bytes). The ring does no SD I/O, heap allocation or `log::` calls, so a log sink cannot recurse into logging; early-boot lines emitted before the coordinator runs stay in the ring and are drained by `SystemLogSystem` on core 0 ticks.

`[test]` `SystemLogWriter` drains at most 1 KiB per tick and writes only complete lines to the active file; a partial line across ticks, day changes or segments stays in RAM, so a file never ends mid-line. With a valid local clock (`DeviceState::local_clock()`) it writes `logs/system-YYYYMMDD.log`, without one `logs/system-uptime.log`, switching to the dated file when the clock recovers; dated files segment with suffixes such as `system-YYYYMMDD-01.log`. The buffer flushes at 4 KiB or the configured flush interval, default 30 s (adjustable 5..600 s); complete lines containing ` WARN - ` or ` ERROR - ` flush immediately after writing; other lines may still sit in the buffer between flushes and power loss loses the unflushed part.

`[test]` Retention touches only `logs/system-*.log`: dated files older than 30 days are deleted by default, and above 2 MiB total the oldest non-active files go first; the active file is registered through `FilesHub::protect_writer`, and day/segment rotation calls `unprotect_writer` before moving protection. User files, recordings and an old `logs/sensors.csv` are never deleted. A storage failure keeps the unflushed batch and retries after 60 s; with no card or on C6 no writer is created and the serial port keeps working.

`[test]` Settings live in `LogConfig` inside credential `Store` record v2 (v1 readable, defaults when absent), with an `enabled` switch (default on) plus four numeric fields; clamping flush to 5..600 s, segment to 64 KiB..4 MiB, total to 256 KiB..16 MiB and at least one segment, retention to 1..365 days. To keep `LOG_CONFIG_BYTES = 12` and the record version unchanged, the off flag is the high bit `0x8000` of the serialized flush field; old records have that bit clear and therefore read as enabled. `WebState`'s `sensors` group exposes `log_enabled` and `log_flush_secs`/`log_segment_bytes`/`log_total_bytes`/`log_retention_days`; the `log-config` action requires all four numeric fields and accepts an optional `enabled` (default true), storing through `SystemIntent::SetLogConfig`, and the manifest's `system` actions include `log-config`. iot-ui's `LogSettings` lives in the System panel under `system.groupLogs` (shared by the configuration and compact summary views), with one Mantine `Switch` and four `NumberInput`s (KiB display, total ≥ segment, disabled offline); turning the switch off immediately stops new lines reaching files. The writer reads the latest config every tick, and on change flushes and closes the active file before reopening with the new parameters and rerunning retention; while disabled it drops the carry and drains queued ring lines (up to 16 × 1 KiB) so enabling again starts fresh, existing log files are kept, and later logs begin from new lines only.

`[test, 2027-01-01]` Host tests: 4 `LineRing` cases (empty ring, ordered draining with continuation, overflow drops whole oldest lines and counts the loss, oversized line dropped without corrupting the ring), 13 `SystemLogWriter` cases (interval flush, early 4 KiB flush, uptime fallback/recovery, day change moving protection, a partial line not split across days/files, segment rolling, 30-day expiry, total-cap eviction, failure retention/retry, missing-storage inertness, configured interval, disabling flushes/closes/discards queued lines, WARN/ERROR immediate flush), plus `LogConfig` clamping, `enabled` high-bit encoding and old-record compatibility, credential v2/v1 compatibility, `FilesHub` protected-writer path, Web route (including payloads without `enabled`) and settings persistence tests. `moon run iot:test-nopage` passed 258 tests; `moon run iot-ui:test` passed 62 files / 582 tests (including 4 in `logSettings.spec.tsx`); `moon run iot:lint`, `iot:lint-host`, `iot:lint-smoke`, `iot:check-host`, `iot:check-s3`, `iot:check-c6`, `iot:check-features` and `iot-ui:typecheck` passed.

`[measured, 2027-01-01]` After flashing the latest S3 product firmware (`IOT_PORT=<s3> moon run iot:flash-s3`, app partition 6,202,448/6,291,456 B, 98.59%) and watchdog-reset booting it, serial and `/ws` were readable: `logs/system-20270101.log` (13,118 B, 175 lines) and `logs/system-uptime.log` (1,994 B, 24 lines) were listed and downloaded completely. The dated file already held older content before this flash, so its head still contains a partial line left by earlier firmware; the 55 lines appended by this boot all start with `[hh:mm:ss.mmm] LEVEL - ` and end with a newline, none partial; the pre-clock boot segment in `system-uptime.log` ends on a complete line, and the first line after clock recovery in the dated file starts with the complete `[AUDIO] HPF corner walk…` line, matching the serial capture. Active-log `delete`/`rename` both returned `busy`; the old `logs/sensors.csv` (454,112 B) remained untouched. Power loss between flushes can lose the unflushed buffer; cross-day/segment/30-day/total-cap/no-card/full-card cases were not reproduced on hardware and are covered by the host tests above.

`[measured, 2027-01-01]` The follow-up firmware was flashed onto the S3 as an ELF again (app partition 6,213,808/6,291,456 B, 98.77%): the serial `[WEB] device key` stayed the same across the flash and watchdog resets; `/ws` state published defaults `log_enabled=true`, 30 s flush, 524,288 B segments, 2,097,152 B total and 30-day retention; after sending `log-config` with `enabled=false` a new connection read false and it stayed false after a watchdog reset, while `logs/system-20270101.log` stayed at 31,357 B with no growth for 10 s and the old `logs/sensors.csv` (454,112 B) was untouched; sending `enabled=true` restored true on a new connection. WARN/ERROR immediate flush, the actual timing of the default 30 s flush and the missing-key first-boot write were not triggered on hardware and are covered by host tests.

## `--no-reset` uses a passive read and never touches the chip

`[measured, 2026-12-15]` `iot-tool log --no-reset` used to run `espflash monitor --no-reset`, which still goes through `Using flash stub` and leaves the application stopped: not one more serial line, and `https://<ip>/` and ping both stop answering — it looks like a firmware hang, while the monitor is in fact holding the chip. At the same moment `cat /dev/cu.<port>` disturbs nothing and the network keeps running.

So `--no-reset` now runs `cat <port>` to read the same bytes (`[test]` `a_capture_resets_by_default_and_does_not_ask_espflash_when_it_must_not` asserts this path never reaches espflash), while the resetting path still runs `espflash monitor --after <reset>`. Watching the log while traffic flows needs nothing else.

## Known gaps

- **The last lines before a panic or reset have no storage guarantee**: the RAM line ring is drained only by coordinator ticks, so lines before a panic reaches a tick, or while no card is usable, still go only over USB CDC; seeing the scene before a reset still means catching the serial port. With a card, system log lines already written and flushed remain in `logs/system-*.log`.
- **`HPF_CORNER_WALK` is still `true` in the product build**, contradicting the "off in production builds" in the [audio record](@/records/iot/audio.en.md). At boot it walks 8 corner codes at 3 s each, leaving one line at `info`, but **it changes audio behaviour**; turning it off is an audio decision, not a logging one.
- The panel has no read-back: `[HW] panel present (declared)`'s `declared` is exactly that — the log can show the driver accepted a configuration, not that the pixels are right.
