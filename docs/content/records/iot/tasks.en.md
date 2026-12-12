+++
title = "Check tasks and caching record"
weight = 80
sort_by = "weight"
[extra]
source_file_hash = "7d416e8ae82664810b4830874a152ed30af9799c"
translated_at = "2026-12-12T10:59:15Z"
+++

<!-- doc-audience: ai -->

# Check tasks and caching record

`apps/iot`'s verification loop: what goes into `moon`'s cache key, and which tasks must name the script explicitly. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** a unit test covers it, **`[measured]`** there is a measured figure with a reproduction, **`[as-reported]`** not reproduced, recorded only as a lead.

## moon's cache key

`[measured]` `.moon/cache/hashes/<hash>.json` is the key itself, item by item listing `command`/`script`, `args`, `env`, `inputEnv`, `outputs`, `toolchains`, `version`, and `inputs` — **one sha1 per file**.

- **With no `inputs`, the default is "every file under this project"**: `check-host`'s default key holds 121 entries, including `.gitignore`, `assets/*.mid`, `partitions/*.csv`, `linker/*.x`, plus `.moon/workspace.yml` and `.moon/toolchains.yml`. `apps/iot/moon.yml` is **not** among them (the command text lives in the `script` entry, so editing a command still invalidates).
- **Declaring `inputs` replaces that default, it does not add to it**; naming only the script drops every project file from the key.
- Relative paths resolve from the project root, and `..` is not legal; **a path starting with `/` resolves from the repository root**.

`moon.yml`'s `fileGroups.build-inputs` = `'**/*'` + `'/scripts/iot-xtensa.sh'`.

### The blind spot: tasks that compile through a repository-root script

`check-s3` / `check-features` / the seven `probe-*-s3` tasks all go through `scripts/iot-xtensa.sh`, and it lives outside the project ⇒ not in the default hash ⇒ **editing the dispatcher script does not invalidate the cache**: moon replays the old verdict, or leaves on disk a probe ELF that the dispatcher no longer describes as a valid `outputs`.

`[measured]` Verified with `check-host` as the target: the baseline key was `0973f854`; after appending one comment line to the script the task really ran and the key became `577401ca`; after restoring a byte-identical file the key went back to `0973f854` and hit the cache. ⇒ The script's content really is in the key, and the key is content-addressed.

So those tasks now name `@group(build-inputs)` explicitly in `inputs` (`check-features` also adds its own script). `check-c6` does not go through the dispatcher, but its `inputs` are the same list as `check`'s, so it references the same group.

## `check-features` and `check-c6`

`[measured]` The `check-features` matrix has 15 subsets (6 on the host + 9 bare-metal): with nothing changed a re-run is **0.09 s** (replay, output marked `cached`); with source changed the full price is **2m20s**; with only the script changed it is **35 s**. A single S3 subset with warm artifacts is **2.48 s**, **14.84 s** on the first run — that ~15 s is real compiling. Starting one `docker run` costs 0.45 s, so the two minutes buys cargo's work, and the cache only saves "run it again although nothing changed".

`check-c6` is now a host command (`--bin vanling --bin wifi-probe`): `riscv32imac-unknown-none-elf` has prebuilt `core`/`alloc` (in `rust-toolchain.toml`'s `targets`), so it needs neither the esp fork nor `-Z build-std`; the C6 firmware is produced on host stable anyway; `[measured]` container 1m12s → host 1.46 s (warm artifacts). Running `check` right after `check-c6` is 0.19 s, since the two share artifacts. **The S3 still goes through the container**: Xtensa has no prebuilt rust-std.

## Rejected: merging the 8 `docker run`s into 1

The reason was "each has a fixed cost", and **measurement refuted it**: starting one costs 0.45 s (the 5.4 s reading was a cold container/cold VM) ⇒ merging saves at most 3.5 s, at the price of adding a batch protocol to `iot-xtensa.sh` (command lines over stdin, failure attribution, offline retry). Not worth it.

## The guard that stays: the C6 subset still goes through the dispatcher

In `iot-xtensa.sh`, `ESP_HAL_CONFIG_DATA_CACHE_SIZE` is S3-only, and exporting it unconditionally breaks C6 builds (esp-config treats an option inactive for the chip as unknown and fails outright). That gating used to be held by CI's `check-c6`; after moving to the host, **only `check-features`' C6 subset still hands a non-S3 target to the dispatcher**, so that subset is deliberately left unchanged — it is the only witness of this gating in CI.

## Open, and the machine side

- **Splitting `check-s3` into product/probe tasks**: the gain is unmeasured, and it would shake the anti-rot line "all five bins are compiled on every `check-s3`" (see the "Probes" section of the [directory index](@/records/iot/_index.en.md)).
- **`smoke-host` has caching on** (15 s → 0.084 s replay): its output is a log, and a replay carries the `cached` marker; use `moon run --force` to actually run it. **A tap must not borrow a button**: `HostBoard` used its second button as the Speaker-page tap; once a click meant "turn the page on every page" (`a_button_click_turns_every_page_that_has_one`), the page could never see a tap; the board now carries a synthetic touch source (down → release through `TouchGestures`), the same path as the real panel.
- Eight S3 subsets in parallel would need their own target directories (cargo locks one directory), which does not fit on disk — that is the machine-side reason the matrix cannot go faster.
