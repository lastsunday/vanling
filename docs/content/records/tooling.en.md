+++
title = "Host Tooling Records"
weight = 60
sort_by = "weight"
[extra]
source_file_hash = "2f50b19bbbbfe1546aaac53e28f4ba7706475bf0"
translated_at = "2026-12-15T06:50:51Z"
+++

<!-- doc-audience: ai -->

# Host Tooling Records

The split between `apps/devtool` (generic) and `apps/iot/crates/tool` (IoT-specific), their entry points and command tables live in the [cheatsheet](@/roadmap/cheatsheet.en.md#devtool). **Produced by AI, not reviewed by a human**; see the [parent note](@/records/_index.en.md).

## The stop logic exists twice; change both

`[test]` devtool's `tail`/`run` and iot-tool's `log` each carry their own `Stop`/`Watch`/`emit`: the file commands in `apps/devtool/src/{run,tail}.rs`, the serial port in `apps/iot/crates/tool/src/device.rs`. No shared crate because making iot-tool depend on devtool drags a general-purpose binary into the firmware toolchain, and the reverse is worse. The three stops (see `--until`, quiet `--idle`, deadline) and the case-insensitive substring semantics must stay in step, each pinned by its own tests.

## Exit codes are not decoration

`[test]` `0` satisfied, `1` ran but the condition was positively false, `2` usage, `3` prerequisite (missing command/file/`curl`), `124` timeout. `run` passes a child's code through on a normal exit, so `--until` never matching while the child exits 0 still yields `1` — a script must not read "finished" as "matched".

## `run` needs its own process group

`[test]` macOS has no GNU `timeout`; `run` starts the child with `process_group(0)` and on a deadline calls `killpg` TERM then KILL. A bare `child.kill()` leaves grandchildren holding the port or serial line, and the next build sees the old process.

## Full output always lands on disk

`[test]` The console only echoes `--max-bytes` (64 KiB by default) and reports the truncation; everything goes to `.devtool/run-<pid>.log` or `--out`. Truncating silently turns "no panic seen" into a false negative; `.devtool/` is in `.gitignore`.
