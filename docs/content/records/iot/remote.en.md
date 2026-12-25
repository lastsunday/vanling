+++
title = "Remote Screen Implementation and Measurement Record"
weight = 84
sort_by = "weight"
[extra]
source_file_hash = "0ee5e8b2ead11cb0389ebb28dc64fc2dc1b8a8fc"
translated_at = "2026-12-25T09:14:20Z"
+++

<!-- doc-audience: ai -->

# Remote Screen Implementation and Measurement Record

Current evidence for the four remote-screen forms, the dynamic-viewport/multi-screen model, same-screen multi-view sharing and host measurements. **AI-produced, not reviewed by a human** — see the [parent note](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** has a unit test, **`[measured]`** has a reproducible measurement with its context, and **`[as-reported]`** is not reproduced and only recorded as a lead.

## Four forms and isolation boundaries

- Form 1 keeps the existing `/ws`, `WebState`, `Service::apply` and old page state machines unchanged.
- Forms 2/3/4 are independent features: `remote-mirror` / `RemoteMirrorPage` / `/ws/mirror`, `remote-semantic` / `RemoteSemanticPage` / `/ws/semantic`, and `remote-scene` / `RemoteScenePage` / `/ws/scene`. Each has its own page, channel, session, version fields, ACK/queue and pointer state; none goes through a shared `RemotePage` mode switch, and none reads private `WebState` page fields.
- The device-authoritative models live in `iot-core::ui::topology`, `ui::scene`, `ui::semantic`, `drivers::capture` and `drivers::input::remote`; runtime composition sits in `crates/app/src/runtime/feature/remote/`, and routing uses independent lanes in `web/route`. C6 does not enable these remote features; no remote `LightPage`/`LocalPage` was added, the physical screen's default `320×240` is unchanged, and virtual screens are not fixed to 4:3.
- Multiple views of one screen share a **session-level single controller lease** (`Hub::controller_lease`): the latest pointer, focus or IME view with a valid generation takes the lease; when another view takes over, the previous holder's held remote contacts are cancelled, and view detach or screen removal clears a stale holder. Physical input still takes priority and preempts remote contacts. Per-screen leases, independent per-screen page stacks, cross-screen span/wall, automatic window placement and the optional hybrid semantic control tree are deferred beyond v1 and only have reserved seams/protocol fields.
- Remote-channel authentication follows the form-1 model but runs inside each new channel: the browser opens `/ws/mirror`, `/ws/semantic` or `/ws/scene` directly, sends `screen_id`/`key`/`caps` in the first `hello`, and the device validates with the current `watch.key()`, then returns authoritative generations, negotiated `caps` and `session` in `ready`. The device key never appears in a URL; the `POST /api/v1/screen/ticket` route, ticket store and query ticket were removed, without adding CORS.

## Verification coverage and gates

`[test]` The key new/covered IoT Rust cases include:

- `iot-core`: topology add/remove/reorder, physical-screen resize rejection and generation increments; per-screen `FrameDamage` and `capture::wanted` demand; `RemoteArbiter` remote contact offset, physical preemption, generation invalidation, stale-input drop and per-view detach; scene stable node IDs, delta diff, resource-hash deduplication and wire patch roundtrip; semantic snapshot codec.
- `iot-app`: `wire` handshake (key/screen/caps and missing-key rejection)/capability intersection/single in-flight window; `hub` stale-generation rejection, mirror encode-once fan-out, independent ACK windows, bounded outbox, encode-failure fallback, zero encoding without demand, scene/semantic baselines, shared lease transfer/cancel and topology cleanup of screen state; `mirror` keyframe/RAW patch/timeout/stop capture without views; `scene` chunking, ACK retransmit, resize full rebuild, resource-cache eviction, bitmap fallback and hysteresis; `semantic` snapshot roundtrip, focus/IME, stale-generation rejection and reconnect baseline.
- `web/route`: `POST /api/v1/screen/ticket` is gone (401 without a key, 404 with a valid key), and the remote manifest modules have empty `actions` (no ticket action).
- The five runnable scripts in `remote::simulation` are called by `host-smoke` at startup (`run_host_simulations`): scene chunking/cache/resize/capability negotiation, heavy-page fallback and hysteresis, mirror ACK/retransmit/failure/capture stop without demand, semantic focus/IME/hit/reconnect/preemption, and topology removed-screen detach; the same scripts also run individually as `#[test]` cases.
- Frontend `iot-ui`: `remoteProtocol`, `remoteChannel`, `remoteClient` and `remotePages` cover the four-form protocol codec, key `hello`/window URLs, RAW patch/JPEG/semantic/scene decoding and page interactions; `remoteChannel` tests confirm no HTTP `fetch`, a direct `/ws/<form>` connection carrying the key in `hello`, and use of the device's returned generations after `ready`. `moon run iot-ui:typecheck`, `moon run iot-ui:test`, `moon run server-ui:typecheck` and `moon run server-ui:test` all pass, with no leftover `console.log`.

`[measured]` Final gates and flashing results are in the next section; build and target checks include `moon run iot:check-s3`, `moon run iot:check-c6`, `moon run iot:check-host`, `moon run iot:check-host-nopage`, `moon run iot:check-features`, `moon run iot:smoke-host`, `moon run iot:test`, `moon run iot:test-nopage`, `moon run iot:lint`, `moon run iot:lint-host`, `moon run iot:lint-smoke`, plus Rust `cargo fmt --check`.

## Host measurements

`[measured]` Measurement command (from `apps/iot`, host debug):

```sh
IOT_REMOTE_MEASURE=1 cargo test -p iot-app --lib \
  --no-default-features --features host,localpage \
  remote::simulation::host_measurements_for_records -- --nocapture
```

Measurement context: x86_64 host, `rustc 1.100.1 (20ddd0175 2026-11-25)`, HEAD `dc5f4b397e705f8edcc5cb4bd65e59f30cf8b516`, date `2026-12-25T08:26:45Z`; single test thread, single view, no TLS, no real network, no browser rendering and no RTT sampling. These are one debug-build host-side microbenchmark, not S3 target runtime figures, and cannot be compared directly with historical camera JPEG readings.

| Page | Nodes | scene bytes | Chunks | build µs | encode µs | semantic bytes | semantic encode µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Menu | 76 | 5123 | 5 | 752 | 109 | 3092 | 63 |
| Input | 1 | 42 | 1 | 51 | 3 | 69 | 2 |
| Attitude | 6 | 485 | 1 | 137 | 12 | 274 | 10 |
| Audio | 16 | 1231 | 1 | 214 | 31 | 685 | 13 |
| Speaker | 39 | 2514 | 3 | 291 | 68 | 1584 | 26 |
| Camera | 18 | 1192 | 2 | 271 | 24 | 745 | 13 |
| Network | 5 | 239 | 1 | 59 | 5 | 221 | 8 |
| Http | 24 | 1344 | 2 | 162 | 26 | 968 | 16 |
| Server | 45 | 2690 | 3 | 308 | 51 | 1803 | 30 |
| Splash | 5 | 496 | 1 | 61 | 11 | 242 | 5 |
| Env | 3 | 186 | 1 | 25 | 5 | 148 | 3 |
| System | 28 | 2825 | 2 | 261 | 54 | 1225 | 23 |
| Text | 31 | 6644 | 2 | 842 | 139 | 1907 | 22 |
| Widgets | 126 | 10710 | 8 | 1023 | 203 | 5267 | 82 |
| Advanced | 71 | 7025 | 5 | 584 | 134 | 3051 | 49 |
| Feedback | 25 | 2913 | 2 | 299 | 56 | 1131 | 17 |
| Extended | 56 | 6093 | 4 | 517 | 108 | 2457 | 33 |
| Chart | 42 | 4512 | 3 | 304 | 79 | 1831 | 26 |
| Data | 101 | 9855 | 7 | 980 | 176 | 4319 | 62 |
| Planner | 32 | 3373 | 2 | 281 | 59 | 1407 | 20 |
| Records | 16 | 1931 | 1 | 163 | 34 | 737 | 11 |
| List | 4 | 252 | 1 | 36 | 5 | 187 | 4 |
| Scroll | 31 | 3459 | 2 | 287 | 186 | 1376 | 20 |
| Lighting | 60 | 4724 | 4 | 315 | 83 | 2493 | 36 |

Totals: 24 pages sum to `79,858` B, average `3,327` B, maximum `10,710` B (`Widgets`, 126 nodes / 8 chunks); build total `8,223 µs`, chunk encode total `1,661 µs`; semantic maximum `5,267` B and semantic encode maximum `82 µs`. `build_us` includes headless surface build, scene projection and semantic projection; `encode_us` is chunked scene patch encoding; `semantic_us` is semantic snapshot encoding.

The same run gives the form-2 comparison baseline and input path:

| Item | Result | Note |
| --- | --- | --- |
| 320×240 full-screen JPEG keyframe | `22,087` B / `23,391 µs` | current `encode_jpeg565` keyframe path; under the 40 KiB cap |
| 16×16 RAW RGB565 patch | `525` B / `21 µs` | small-damage path |
| 1000 input-path iterations | `533,064 µs` total, `533.064 µs/input` | `Hub::pointer` validation + `next_remote` dequeue + `RemoteArbiter::accept`, not end-to-end UI render latency |

## Decisions from the measurements

- All 24 pages' host scenes stay below `KEYFRAME_MAX_BYTES = 40 KiB`: the maximum is `10,710 B`, and the semantic snapshot maximum is `5,267 B`; no chunk, resource or threshold constant was changed this round for byte counts.
- The pages above `SCENE_HEAVY_NODES = 96` nodes are `Widgets` (126) and `Data` (101); fallback switching, consecutive hysteresis (2 frames to fall back / 4 frames to recover) and the 512 KiB resource-cache cap are covered by `scene` unit tests and `host-smoke` simulations.
- The form-2 full-screen JPEG baseline is larger in bytes than any page's scene, but this measurement only covers host-side encoding/projection microbenchmarks; **browser render time, on-S3 runtime time, real RTT distribution and end-to-end input latency are all unmeasured**, so no end-to-end winner is claimed and no threshold is adjusted from this.

## Final gates, images and flashing

`[measured]` Final gates on 2026-12-25: `cargo fmt --check` (repo root and `apps/iot`), root `cargo clippy --workspace -- -D warnings`, and `moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` passed; `moon run --force iot:smoke-host` actually ran and invoked the five remote simulations; direct test runs: `iot-core` 713 + 10 passed, `iot-app` `host,localpage` 1243 passed, `host` (no page) 349 passed; `server-ui:typecheck` and `server-ui:test` (1 passed), `iot-ui:typecheck` and `iot-ui:test` (54 files / 478 passed) passed; `moon run docs:check-translation` passed for 74 pages and `moon run docs:build` for 120 pages; changed source files have no leftover `console.log`.

`[measured]` `moon run iot:image`: S3 app `5,299,600/6,291,456 B` (84.23%), C6 app `3,391,136/6,291,456 B` (53.90%). After reading chips/flash sizes with `espflash board-info`, both boards were flashed with explicit `IOT_PORT`: S3 via `moon run iot:flash-s3`, C6 via `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`; both reported `Flashing has completed!` with the same app size as the image. Reset serial readback after flashing showed no panic on either board: S3 logged `[IOT] boot page is Menu` and `[WATCHDOG] ... this boot is healthy`, with `6,176,948 B` heap free before the page server mounts, display stack peak `22,960/64,208 B` and core 1 stack peak `3,004/8,192 B`; C6 logged `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start`, `Headless`, `160 MHz` and `[WATCHDOG] ... this boot is healthy`, with `148,964 B` heap free before the page server mounts. Both boards associated with the network and reached the page-server mount; these heap readings are at boot, not a peak under remote-scene load.

## Screenless S3 path and unfinished items

- `[measured]` `moon run iot:check-s3` compiles with the product feature `lckfb-szpi-esp32s3` (including `remote-mirror`, `remote-semantic`, `remote-scene` and `localpage`), confirming the scene/semantic/mirror protocol and runtime modules compile for the S3 target; `moon run iot:check-c6` confirms the C6 path with remote features off still compiles. Host simulations need neither a physical screen nor a browser, and `host-smoke` actually runs all five scripts. S3/C6 flashing and boot readback results are in the section above.
- `[unmeasured]` Browser Canvas/DOM render time for scenes, pixel comparison of browser-rendering fidelity differences, measured on-S3 scene build/serialize time and heap peak, RTT distribution over TLS/Wi-Fi, and end-to-end input latency on the real device. These need an end-to-end environment with a browser and a board; this round does not substitute host microbenchmarks for them and does not mark them as passing.
- Deferred items (not implemented in v1): independent per-screen page stacks, cross-virtual-screen span/wall, per-screen controller leases and finer permissions, Window Management API automatic placement, and the optional hybrid semantic control tree. Only protocol/model seams are reserved for them; see the v1 and deferred scope in `docs/content/development/iot/remote.en.md`.
