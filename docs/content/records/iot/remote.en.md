+++
title = "Remote Screen Implementation and Measurement Record"
weight = 84
sort_by = "weight"
[extra]
source_file_hash = "55673994bdee19f825d3858ba9998462fc58ffc7"
translated_at = "2026-12-25T14:19:46Z"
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
- `iot-app`: `wire` handshake (key/screen/caps and missing-key rejection)/capability intersection/single in-flight window; `hub` stale-generation rejection, mirror encode-once fan-out, independent ACK windows, bounded outbox, encode-failure fallback, zero encoding without demand, scene/semantic baselines, shared lease transfer/cancel and topology cleanup of screen state; `mirror` keyframe/RAW patch/timeout/stop capture without views; `scene` chunking, ACK retransmit, resize full rebuild, resource-cache eviction, bitmap fallback and hysteresis; `semantic` snapshot roundtrip, focus/IME, stale-generation rejection and reconnect baseline; camera-page remote projection capture/snapshot (`render::screen::painter` tests cover `paint_camera`); `DeviceManager::apply_business` does not advance `state_epoch` for worker reports (only actions/page changes do); `SceneScreen` resends a baseline when only `state_epoch` changes and the scene diff is empty (`an_epoch_change_without_a_scene_delta_resends_a_baseline`).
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

- All 24 pages' host scenes stay below `KEYFRAME_MAX_BYTES = 40 KiB`: the maximum is `10,710 B`, and the semantic snapshot maximum is `5,267 B`; final S3, browser and input measurements also showed no page or chunk above 40 KiB, so chunking, resources, `SCENE_HEAVY_NODES`, bitmap fallback/hysteresis and related threshold constants are unchanged this round.
- The pages above `SCENE_HEAVY_NODES = 96` nodes are `Widgets` (126) and `Data` (101); fallback switching, consecutive hysteresis (2 frames to fall back / 4 frames to recover) and the 512 KiB resource-cache cap are covered by `scene` unit tests and `host-smoke` simulations, and final S3 measurements also sampled these pages (see below).
- The final-firmware comparison of forms 2/3/4 is below: 23-page browser totals are scene `670,947 B`, semantic `49,817 B` and mirror `2,236,269 B`; interactive `tx→response` median latency is scene `74.15 ms`, semantic `81.75 ms` and mirror `266.85 ms`. These numbers come from separate links and this network and are not a cross-network benchmark; no threshold or form contract is changed from them.

## On-S3, browser and RTT measurements

`[measured]` S3 on-board instrumentation: temporary `[BENCH]` serial logging was added to the `lckfb-szpi-esp32s3` product image and sampled while driving eight pages (Menu/Input/Widgets/Data/Attitude/Audio/Network/Http) with scene/mirror/semantic views open; the instrumentation was then removed and the final image rebuilt (final ELFs contain zero `[BENCH]` strings). The instrumented build was commit `0688e201` plus the camera-page projection and `write.rs` epoch fixes, without the later `SceneScreen` epoch-only baseline resend branch; that branch does not change the build/encode path. Context: one S3, Wi-Fi LAN direct, no TLS, no browser concurrency (a Node probe opened the three form views concurrently), date `2026-12-25` (instrumented serial log local time 18:54), log has no panic/watchdog/reset.

- 324 scene snapshot samples: `build_us` median `3,507.5 µs` (min `1,213`, p95 `10,517`, max `10,561`); `scene_update_us` median `2,198.5 µs` (p95 `37,678`, max `76,079`, largest on Data); `scene_proj_us` median `4,427.5 µs`; `sem_proj_us` median `743 µs`; `sem_pub_us` median `500 µs`. Per-page `build_us` medians: Menu `3,497`, Input `1,313`, Widgets `7,996.5`, Data `7,352`, Attitude `10,532`, Audio `8,560`, Network `1,678.5`, Http `2,720 µs`.
- Maximum incremental scene bytes/chunks: Menu `991 B`, Widgets `1,751 B`, Data `1,549 B`, Attitude `1,557 B`, Audio `1,594 B`, Input `42 B`, Network `239 B`, Http `905 B`; every sampled incremental scene update used at most 1 chunk (full baseline chunks are in the host table and browser per-page data). Maximum semantic snapshot bytes: Widgets `5,271 B`, Audio `5,143 B`, Data `4,319 B`, Menu `3,092 B`; all other pages are under 1 KiB.
- Heap: instrumented snapshot `heap_end` minimum `4,306,708 B`, `heap_before` minimum `4,331,236 B`; the lowest intermediate reading was `4,263,072 B` (the `heap_sem` sample on Attitude). This is an instrumented-build sampling lower bound, not the final firmware's global heap-min token; under final browser load the device health API reported `heapMin` `3,801,796 B` (table below).
- 396 mirror instrumentation samples (54 actually emitted a frame, 342 had `frames=0`): emitted `39` keyframes + `15` RAW patches, bytes `7,693–15,903 B`, median `9,910 B`; emitted keyframe `encode_us` (39 samples) median `111,264 µs` (min `110,483`, p95 `113,719`, max `113,880`), RAW (15 samples) median `638 µs` (min `632`, max `684`); all keyframe encode attempts (180 samples, including non-emitted samples) median `112,209 µs`. Continuous camera-page preview keeps producing mirror frames; this is capture-demand preview traffic, not a connection leak.

`[measured]` Browser end-to-end: Chromium `156.0.8078.4`, viewport `1200×900`, dpr `1`, HTTP/WS without TLS, direct `/ws/<form>` with the key in the first `hello` (no HTTP ticket); one fresh Chromium context/tab per form run sequentially (the page app also opens the legacy `/ws` state channel), started at `2026-12-25T12:40:27Z`; S3 ran the final workspace image (HEAD `0688e201` + IoT changes, `git diff -- apps/iot | shasum -a 256` = `6aa72218104ddbd3e6c4c9fd3bb560184c7d57a6cd69d5601400dae6df686846`, flashed `2026-12-25T12:38Z`; after a later host-simulation test-only adjustment, the rebuilt S3/C6 ELF and merged.bin SHA-256 values matched the flashed images). All 23/23 pages received a first frame; totals include each page's baselines, deltas and resource frames.

| Form | Handshake ready / first frame | 23-page total (chunks / bytes) | ACK total / canvas total | 1.5 s background | Post-load heapFree / heapMin |
| --- | ---: | ---: | ---: | ---: | ---: |
| scene | `35.3 / 39.0 ms` | 230 / `670,947 B` | `137.7 / 60.0 ms` | 0 frames | `4,745,880 / 3,801,796 B` |
| mirror | `146.8 / 175.8 ms` | 274 / `2,236,269 B` | `347.4 / 21.4 ms` | 28 frames / `216,076 B` (kind13, interval median `50.1 ms`) | `4,689,072 / 3,801,796 B` |
| semantic | `46.6 / 54.3 ms` | 24 / `49,817 B` | `2.9 / 0.0 ms` | 0 frames | `4,700,508 / 3,801,796 B` |

`wsSessions` was 2 and `crashedBoots` 0 in all three phases. The browser page subset for Camera was scene `1,240 B` / 2 chunks, mirror `25,631 B` / 3 chunks and semantic `771 B` / 1 chunk; a separate camera probe (switching to the camera page over a 4 s window) saw scene 7 frames / `5,357 B` (2 baseline + 5 patch), mirror 9 frames / `80,868 B` (3 keyframe + 6 RAW) and semantic 2 frames / `6,264 B`, all with 0 errors.

`[measured]` Input latency (same Chromium/final S3, after a fresh reset on Menu, real Playwright mouse clicks toggling the language, 12 measured clicks per form; no TLS, direct `/ws/<form>`, 0 stale, 12/12 accepted and changed state):

| Form | down→tx median | tx→response median (min / p95 / max) | down→ACK median | response→rAF median | response→ACK canvas median | Avg chunks / bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| scene | `0.1 ms` | `74.15 ms` (`55.3 / 94.2 / 112.5`) | `74.9 ms` | `9.75 ms` | `0.25 ms` | `1.92 / 2,490.83 B` |
| mirror | `0.2 ms` | `266.85 ms` (`191.2 / 312.3 / 525.7`) | `272.6 ms` | `8.1 ms` | `0.4 ms` | `6.08 / 53,671.25 B` |
| semantic | `0.2 ms` | `81.75 ms` (`51.4 / 95.7 / 1108.5`, one ~1.1 s outlier) | `82.4 ms` | `11.5 ms` | `0.0 ms` | `1.08 / 3,383.67 B` |

Device health during input load: `heapFree` about `5.21–5.26 MB`, `heapMin` `5,186,276 B`, `crashedBoots` 0. The final probes saw no stale rejects; the protocol still rejects stale-generation input rather than silently applying it.

`[measured]` RTT (final firmware, idle S3 on Menu, no TLS, LAN direct with proxy disabled, date `2026-12-25`): ICMP 120 packets at 0.1 s interval, 119 received (`0.8%` loss), min/p50/p90/p95/p99/max/avg `2.596/5.873/14.277/23.102/220.994/402.244/15.779 ms`, stddev `50.989 ms`, with 4 samples >100 ms (`114.8/221.0/326.9/402.2 ms`). Sequential `GET /api/v1/hello` 100 times, new TCP per sample (`Connection: close`), 30 ms interval: min/p50/p90/p95/p99/max/avg `27.555/35.082/51.064/55.338/74.067/77.584/38.845 ms`. TLS was not measured here; these numbers describe this Wi-Fi bench, not a cross-network guarantee.

`[measured]` Known fidelity/layout limitation: at the `1200×900` viewport the scene canvas scales to `878 px` CSS width (backing width 320), and most pages are taller than the viewport (Menu `878×1432`, Audio `878×1558`, Widgets `878×3301`, Input `878×626`); this round records the observation without changing production behavior and without a pixel-level diff against device frames.

## Final gates, images and flashing

`[measured]` Final gates on 2026-12-25: `cargo fmt --check` (repo root and `apps/iot`), root `cargo clippy --workspace -- -D warnings`, and `moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` passed; `moon run --force iot:smoke-host` actually ran and invoked the five remote simulations; direct test runs: `iot-core` 713 + 10 passed, `iot-app` `host,localpage` 1245 passed, `host` (no page) 350 passed; `server-ui:typecheck` and `server-ui:test` (1 passed), `iot-ui:typecheck` and `iot-ui:test` (54 files / 478 passed) passed; `moon run docs:check-translation` passed for 74 pages and `moon run docs:build` for 120 pages; changed source files have no leftover `console.log`.

`[measured]` `moon run iot:image`: S3 app `5,302,192/6,291,456 B` (84.28%), C6 app `3,394,112/6,291,456 B` (53.95%). After reading chips/flash sizes with `espflash board-info`, both boards were flashed with explicit `IOT_PORT`: S3 via `moon run iot:flash-s3`, C6 via `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`; both reported `Flashing has completed!` with the same app size as the image. Reset serial readback after flashing showed no panic on either board: S3 logged `[IOT] boot page is Menu` and `[WATCHDOG] ... this boot is healthy`, with `6,176,948 B` heap free before the page server mounts, display stack peak `22,992/64,176 B` and core 1 stack peak `3,004/8,192 B`; C6 logged `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start`, `Headless`, `160 MHz` and `[WATCHDOG] ... this boot is healthy`, with `148,964 B` heap free before the page server mounts. Both boards associated with the network and reached the page-server mount; these heap readings are at boot, and the S3 runtime `heapMin` under browser load is in the section above.

## Screenless S3 path and unfinished items

- `[measured]` `moon run iot:check-s3` compiles with the product feature `lckfb-szpi-esp32s3` (including `remote-mirror`, `remote-semantic`, `remote-scene` and `localpage`), confirming the scene/semantic/mirror protocol and runtime modules compile for the S3 target; `moon run iot:check-c6` confirms the C6 path with remote features off still compiles. Host simulations need neither a physical screen nor a browser, and `host-smoke` actually runs all five scripts. S3/C6 flashing and boot readback results are in the section above.
- `[measured]` The screenless S3 path and scene backend/protocol were verified on the final image: S3 boot had `6,176,948 B` heap free before mounting the page server, display stack peak `22,992/64,176 B`, core 1 `3,004/8,192 B`; under browser load `heapMin` was `3,801,796 B` with `crashedBoots` 0; host 24 pages, 8 representative S3 pages and browser 23 pages have build/encode/render/input data above. Not measured: TLS (direct HTTP/WS here), a pixel-level comparison between browser rendering and device frames, and S3 per-page capture for all 24 pages (8 representative S3 pages, 23 browser pages). These remain follow-up evidence and do not block v1 compilation, runtime path or protocol verification.
- Deferred items (not implemented in v1): independent per-screen page stacks, cross-virtual-screen span/wall, per-screen controller leases and finer permissions, Window Management API automatic placement, and the optional hybrid semantic control tree. Only protocol/model seams are reserved for them; see the v1 and deferred scope in `docs/content/development/iot/remote.en.md`.
