+++
title = "Cargo Feature Criteria and Cohesion"
weight = 20
[extra]
source_file_hash = "fd8c8b70bfcb429fede45e4a6cd8f30fd133a070"
translated_at = "2026-12-28T08:39:48Z"
+++

# Cargo Feature Criteria and Cohesion

## Background

`apps/iot` once defined a set of "capability features": `led`/`button` in `iot-core`, and `breath`/`button` in `iot-app`. They were scattered across `drivers/mod.rs`, `state.rs`, `render.rs` (two render loops), `main.rs`, and the bsp as `#[cfg(feature=...)]`, and were ultimately removed entirely.

The removal is not a stopgap: the features failed every introduction criterion. Vanling is a single product on a single board; the capability set each build needs is fully determined by the **board** (the hardware axis), and a second software axis with two real configurations never existed.

`page-model` / `remote` / `raster` are the features that genuinely sit on the software axis: the S3 is the full panel product tier, the C6 is the panel-less, framebuffer-less button-and-lamp tier with remote scene projection, and one service stack has to paint pages, project scenes and hits from the page model without rasterisation or a physical panel, and still run the business alone when no page model is compiled in. They are not chip aliases and change no wiring; they only decide whether the page model, pixel rendering and remote runtime exist.

## Hard features vs soft features

Cargo has no official hard/soft classification, but the ecosystem practice (esp-hal, embassy, bevy, smithy-rs RFC-0015) draws exactly the two categories we mean:

| | Hard feature (hardware axis) | Soft feature (capability/behavior axis) |
|---|---|---|
| Meaning | Selects the target: chip / board / ABI / toolchain | Which optional capabilities/behaviors/dependencies are compiled for the same fixed hardware |
| Semantics | Mutually exclusive, exactly one at a time (set by physical reality) | Additive (union); any combination should be valid |
| Examples | `esp32c6`, `esp32c6-devkitc-1` | `wifi`, a codec, `bt-stack`; esp-radio's `wifi`/`ble`/`csi` |
| Ecosystem reference | esp-hal chip features, embassy per-chip split, cargo #2980 | Cargo Book "Features examples", bevy profiles, pyo3 `std`/`abi3` |

Judgment: **it varies by chip/board/ABI → hard feature; it varies by product tier or size goal on the same hardware → soft feature candidate**.

## Four criteria for introducing a soft feature (require all)

1. **Optional dependency gating** — saves compiling a whole backend/driver stack plus flash and RAM (e.g. TLS, codec, radio stack).
2. **Official SKU tiers** — real variants of the same hardware (lite/free), where consumers must not even see the API.
3. **Significant binary size reduction** — optional large tables/algorithms (e.g. Unicode tables, codec formats) that genuinely cost flash.
4. **Runtime support switches** — std/no_std, `rt`, logging backends, `unstable`/nightly gating.

In particular: if a behavior switch is equivalent to constant folding at opt-level ≥ 2 and only one configuration is ever shipped, do not use a feature (see nullderef, *Why you shouldn't obsess about Rust features*, for a compiler-verified argument). The antipattern list is at the end.

## Six cohesion rules

Cargo features are **additive** (union; enabling one must not disable another) and **global at the library level** (within one dependency graph you cannot have "this instance on, that instance off"). Cohesion therefore means treating every feature as a **cuttable module axis**, not scattered ifdefs:

1. **One feature = one module**: the cfg gates once at the `mod` declaration; all capability code lives in the owning file; off means the file does not exist. A feature touching multiple files is not cohesive — extract that layer into one module.
2. **Zero cfg in consumers**: when off, provide the same API via stubs/no-ops, or inject the capability through a trait at the composition point; any `#[cfg(feature=...)]` at a call site is a cohesion leak.
3. **Single source of truth in Cargo.toml**: declarations, `dep:` names, and composition live in `[features]`; bins/tests use `required-features` to skip the whole unit.
4. **A pyramid, not a flat pile**: leaves = capabilities or `dep:`; collection features only compose leaves; meta features (`full`/default) contain only `["..."]` and never gate code themselves.
5. **The matrix enforces valid combinations**: adding or changing a soft feature must guarantee every subset compiles and its tests pass independently (`cargo hack --feature-powerset` / `cargo fc`); a subset that is meaningless on its own means the feature is not a unit.
6. **Naming and docs carry the role**: capabilities/collections/hardware use distinct naming roots; the feature list and purposes live in one docs page; empty "fake features" are banned (prefer `dep:` or a backing module).

## Antipattern list (the removed items are examples)

- `led = []`, `button = ["led"]`, `breath = []`: empty features, pure cfg switches, no dependency, no backing module (violate 3/6).
- cfg appearing in `drivers/mod.rs`, `state.rs`, `render.rs` (two render loops), `main.rs`, and the bsp at once (violate 1/2).
- The only consumer being a single product on a single board with no two software states (fails the four criteria; see the constant-folding equivalence argument).
- No feature-combination matrix validation (violate 5).

## Current state

`apps/iot` spans two feature axes:

```
iot-core     — no [features]
iot-bsp-esp  — component features (backlight / button / pca9557 / qmi8658 / es7210 / es8311 /
                             ft6336 / gc2145 / ws2812 / st7789 / wifi / screen / audio / audio-out / camera)
               board features (esp32c6-devkitc-1 / lckfb-szpi-esp32s3) = component aggregate
iot-chip-esp — chip features (esp32c6 / esp32s3) + a component feature (radio: the C heap the
               Wi-Fi driver links against, and the scheduler integration it needs, which the
               S3 chip alias carries)
iot-app      — esp32c6 (chip alias) / esp32c6-devkitc-1 (default, aggregates wifi/tls/remote)
               / lckfb-szpi-esp32s3 (aggregates wifi/localpage/tls/remote)
               soft features: page-model (page model/declarations/snapshot codec, no pixel buffer or panel output)
                              raster = page-model + screen rasteriser/offscreen frame target
                              panel = raster + physical panel output sink
                              remote = page-model (scene projection; mirror pixels also need raster)
                              localpage = page-model + raster + panel (full local-stack aggregate)
```

- **Component features are a module axis**: one feature = one component module (gated once at the `mod` declaration in `components/`; off means the file does not exist). Board features only aggregate the components their wiring needs, with no loose dependencies. Empty features (e.g. `button = []`) are legalized by module endorsement (rule 1/6 "module endorsement"); they are not the pure cfg switches removed earlier.
- **A virtual component feature must be self-sufficient**: `screen` / `audio` / `audio-out` are assembled from real components, so each has to name everything it reads rather than leaning on a board aggregate happening to enable it — `screen` once imported `backlight` without depending on it, and compiled only because every board enabled both. `moon run iot:check-features` builds each feature alone to hold that line.
- **Two-axis naming** (rule 6 "distinct roots" in practice): the hardware axis uses chip/board product names as roots (`esp32c6`, `esp32s3`, `esp32c6-devkitc-1`, `lckfb-szpi-esp32s3`); the module axis uses bare component names (`button`, `ft6336`, `pca9557`, `st7789`, `ws2812`, `screen`). Mutually-exclusive vs additive semantics are clear from the name alone; no `cmp-`/`board-`/`chip-` prefix; only consider a prefix after a real collision (e.g. a board name that equals a component name).
- **Board features are the hardware axis**: mutually exclusive, exactly one at a time, set by the physical board; `iot-core` still has zero cfg, with capabilities injected via traits at the composition point (board wiring).
- CI uses a fixed `--no-default-features --features <board>`, building the fully-featured firmware for that board; standalone compilability of the component features is covered by `check-features`.
- **`page-model` / `raster` / `panel` are rendering-pipeline soft features**: `page-model` compiles only the page model, snapshots and service page table (module endorsement `services/localpage.rs`, `shared/{page,surface,snapshot/page}`, `render/engine/projection`), with no pixel buffer or panel output; without `raster`, scene projection uses `SnapshotRenderer` to measure the same `Layout` geometry raster painting uses through `surface::measure_into` whenever remote demand exists and publish it for hits, with zero pixel allocation. `raster` adds rasterisation and the logical screen renderer (`render/screen`, offscreen frame target), and `panel` adds physical panel output wiring; mirror pixels for `remote = ["page-model"]` need `raster`, and builds without `raster` do not expose `remote-mirror`. The logical screen, policy and output sinks are determined by runtime state: with no physical panel or under `RemoteOnly`, pages can still rasterise to an on-demand offscreen target, and with no local/remote consumer there is zero repaint, capture or encode. Physical panel presence (`DeviceState::has_panel()`, from `SurfaceRole::Screen`) and page-model availability (`Services::PAGES`) are separate facts: the landing page, button paging and navigation depend only on `Services::PAGES` and board capabilities, while server auto-resume and network gate actions still key on the physical panel. Gates sit at `mod` declarations (`render/mod.rs`, `render/screen/mod.rs`, `render/wire.rs`, `services/mod.rs`); off sides provide same-signature stubs or empty tables, and `NetworkService` still handles `LinkIntent`. `localpage = ["page-model", "raster", "panel"]` remains the compatibility aggregate for the full local stack: the S3 board aggregate enables it (plus `remote`), while the C6 board aggregate enables only `remote` (projecting scenes through `page-model`) and leaves `raster`/`panel`/`localpage` off. The matrix is pinned by `check-features` and `moon.yml`: `test`/`smoke-host`/`check-host` pass `host,localpage`, `test-nopage`/`check-host-nopage` use `host` (page-model + remote, no raster/panel) for the scene projection path, and `check-features` covers `page-model`, `host`, `host,raster`, `host,panel`, `host,localpage` plus an explicit C6 page-less combination with `remote` off.
- **`remote` is the remote-screen runtime soft feature**: its module endorsement is `runtime/feature/remote/` (`hub`/`wire`/`mirror`/`scene` and `simulation`). The mirror and scene channels keep independent pages, channels, sessions and protocols, but share this one feature and `RemoteHub` composition point instead of several empty features with no independent combination meaning. `remote` depends on `page-model` (scene projection and page model) and mirror pixels depend on `raster`; `lckfb-szpi-esp32s3` and host enable it (S3 also has the full `localpage` stack), `esp32c6-devkitc-1` enables it without `raster`/`panel`/`localpage`, and the manifest emits `remote-scene` but not `remote-mirror`; a build without `remote` is covered by the explicit page-less combination and `check-features`. The gate sits at the `mod` declarations in `remote/mod.rs`, `network/mod.rs` and `input/mod.rs`; off, `remote/off.rs` provides the same-signature `RemoteHub` stub, the network side mounts no remote routes and the input side uses an empty arbitration stub, with no feature `cfg` at consumers. `test`/`check-host`/`test-nopage`/`check-c6` and `check-features` cover both sides of the gate.
