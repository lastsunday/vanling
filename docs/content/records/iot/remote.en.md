+++
title = "Remote Screen Implementation and Measurement Record"
weight = 84
sort_by = "weight"
[extra]
source_file_hash = "f821936c22ac453102ab24f1ca944c8e41d2ad57"
translated_at = "2026-12-27T06:29:18Z"
+++

<!-- doc-audience: ai -->

# Remote Screen Implementation and Measurement Record

Current evidence for the four remote-screen forms, the dynamic-viewport/multi-screen model, same-screen multi-view sharing and host measurements. **AI-produced, not reviewed by a human** — see the [parent note](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** has a unit test, **`[measured]`** has a reproducible measurement with its context, and **`[as-reported]`** is not reproduced and only recorded as a lead.

> The 2026-12-25 Host/S3/browser/RTT figures and old coverage bullets are the previous round's baseline (their display-list/bitmap-fallback paths were removed this round); the 2026-12-26 remote UI enhancements are in the new section of the same name and the new final-gates line below.

## Four forms and isolation boundaries

- Form 1 keeps the existing `/ws`, `WebState`, `Service::apply` and old page state machines unchanged.
- Forms 2/3/4 share one `remote` runtime feature (enabled on S3 and host, disabled on C6); each still has its own page, channel, session, version fields, ACK/queue and pointer state (the manifest module type names `remote-mirror`/`remote-semantic`/`remote-scene` and `/ws/mirror`, `/ws/semantic`, `/ws/scene` stay unchanged); none goes through a shared `RemotePage` mode switch, and none reads private `WebState` page fields.
- The device-authoritative models live in `iot-core::ui::topology`, `ui::scene`, `ui::semantic`, `drivers::capture` and `drivers::input::remote`; runtime composition sits in `crates/app/src/runtime/feature/remote/`, and routing uses independent lanes in `web/route`. C6 does not enable the `remote` feature; no remote `LightPage`/`LocalPage` was added, the physical screen's default `320×240` is unchanged, and virtual screens are not fixed to 4:3.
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

## 2026-12-26 remote UI enhancements

`[test]` Implementation and regression coverage for this round (external TODO 1–7):

- **Shared UI framework and WASM**: new target-independent `apps/iot/crates/ui-core` (crate `iot-ui-core`, `no_std` + `alloc`, workspace `libm` only) owns UI/model/value types, fonts/glyphs, image decode, clipping, colour conversion/quantisation/rounding, shared pages/registry, snapshot codec and the final pixel renderer; `iot-core`/`iot-app` keep re-exports at their old module paths. The `localpage` feature gates page declarations/rendering (the page-less C6 build still compiles shared types and business code; `Service` lives in non-gated `shared::service`), and `rust-toolchain.toml` adds `wasm32-unknown-unknown`. The device compiles the same crate natively; the browser compiles the same crate to WASM, `sceneWasm.ts` only moves snapshot/resource bytes in and copies back RGBA produced by the shared renderer, and Canvas only `putImageData`s — no `fillText`, Canvas paths/antialiasing or platform floating point for canonical pixels. Form 4 deletes the old TS display-list/scene codec and bitmap fallback, negotiates `CAP_SCENE` in protocol v2, returns explicit errors on version/capability mismatch, and marks the channel `error` on non-stale server errors. WASM builds use `opt-level=z`/LTO/one codegen unit/abort/strip, with `IOT_WASM_BUDGET` defaulting to 512 KiB separate from the non-WASM budget; `scene-parity.mjs` compares device-native/host/WASM output bytes on one fixture (`render::tests::scene_parity_fixture_matches_native_render`). Current artifact: `962,911 B` raw / `447,974 B` gzip (level-9 gzip size in `dist/`).
- **Mirror page switching and configuration**: device errors carry the current authoritative generations; stale only rejects input and never closes the connection; the browser updates generations from frames/errors, cancels held presses and unsent input on generation changes, and recovers from stale silently without a sticky connection error. `CAP_MIRROR_CONFIG = 8` negotiates quality/max FPS (quality 20..95 default 65, max FPS 1..30 default 15; requests and `config` replies clamp each field); legacy clients omitting the fields stay unthrottled (effective `max_fps=0`) and cannot configure; the shared encoder takes the most conservative per-view config, accumulates skipped-frame damage into the next capture slot, steps keyframe quality down by 10 from the requested quality until ≤40 KiB, broadcasts only on effective change and still replies to unchanged requests. The browser persists `vanling.remote-mirror-config.<entryId>`, disables controls without the capability, and shows effective config, FPS, frame bytes and total bytes.
- **Physical-button replica**: `ready` advertises `buttons:[{id,label}]` (one Boot key on S3/C6); `{t:"button", generations..., id, seq, phase:"down"|"up"}` shares the per-view input sequence with pointers; the device validates capability, button list, generations and sequence and claims the controller lease. The browser sends only down/up edges; the device reuses `ButtonRecognizer`, `LONG_PRESS_MS` and `ClickAggregator::default()` for click/long-press recognition. Physical input preempts remote presses, forced cancellation drops held presses without emitting actions, and disconnect or generation changes release local held UI without sending a stale up.
- **Local display size and scrolling**: `RemoteViewport` persists `vanling.remote-viewport.<entryId>.<form>` per device+form (width/height clamped 1..8192, device natural size by default, Fit preserves aspect ratio, Reset removes storage); canvas/semantic surfaces keep device logical dimensions and pointer mapping goes through `getBoundingClientRect()` back to device pixels; touch-scroll stops sending pointers and switches `touch-action: pan`.
- **Device-card inline previews** (entry moved into the section bar on 2026-12-27, see the next section): `resolved.views` adds mirror/semantic/scene icons (`data-remote-view`, `aria-expanded`, reusing `nav.<form>` labels); the card expands one preview at a time with an entry to the full page, and switching/collapsing unmounts the preview to close its channel and release held remote buttons; all three remote pages and `RemoteScreenShell` support `compact`, hiding header/actions/footer while keeping buttons and body.
- **Semantic controls VSM2**: `Style` stays 84 B; `Ui` keeps at most 48 `SemanticMark`s in a sparse side table; `SemanticKind`/`SemanticNode` cover group, text, button, switch, checkbox, radio, slider, text input, select, toggle group, segmented, chip, ListTile and custom, with clip, focusable/disabled/focused/selected/pressed/clipped and text/value/number; projection uses stable path keys and aggregates/folds/deduplicates descendant labels. The device validates `{t:"op", generations..., tag, seq, op:"activate"|"set-value"|"text-commit", value?, text?}` for generations, attached page, monotonic sequence, tag/kind, disabled state, slider bounds, input focus and text ≤64 bytes, routing through `Intent::Semantic` → `DeviceManager::apply_intent` → `services.on_semantic`; `InputEvent::Ime` carries the tag. The browser renders the device tree/clipping with native controls, aggregates/deduplicates labels and sets `aria-label`/state attributes, sends keyboard focus/IME/Enter commit, slider/switch/select values and button activation, and takes device snapshots as truth; VSM1 still decodes with defaults, while malformed roles/kinds/trailing bytes are rejected.

`[measured]` 2026-12-26 Host mirror quality/size comparison (from `apps/iot`, host debug, the same `IOT_REMOTE_MEASURE=1 ... remote::simulation::host_measurements_for_records -- --nocapture`; single test thread, one synthetic 320×240 RGB565 `ui_frame`, no TLS/network/browser; error metrics compare the frame decoded back to RGB888):

| Quality | JPEG bytes | Encode time (µs) | PSNR (dB) | Over-threshold pixel ratio |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 4,427 | 24,450 | 31.58 | 0.01707 |
| 35 | 5,142 | 23,669 | 35.59 | 0.00393 |
| 50 | 5,776 | 22,933 | 37.64 | 0.00113 |
| 65 (default) | 6,273 | 23,418 | 39.74 | 0.00047 |
| 80 | 7,335 | 22,891 | 41.24 | 0.00007 |
| 95 | 11,134 | 25,963 | 44.83 | 0.00000 |

The default effective configuration this round is quality 65 and max FPS 15; default-quality single-frame encoding takes 23,418 µs (about 42.7 FPS as a host-debug estimate, not an S3 measurement); the 16×16 RAW patch is 525 B / 38 µs and reconstructs source RGB565 bytes exactly. These are host-debug single-frame microbenchmarks, not S3/browser end-to-end figures. Defaults were chosen from this and the implementation bounds; this round did not rerun the 2026-12-25 S3 browser end-to-end, input-latency or RTT measurements, nor compare new-firmware browser frames pixel-by-pixel against device frames (shared-renderer parity is pinned by the fixture byte test). The old S3/browser/RTT numbers describe the previous image only.

## 2026-12-27 recording stack overflow, scene camera and card entry fixes

`[test]` Fixes and regression coverage this round:

- **Recording reboot (S3 main-stack overflow)**: the crash was the main task stack overflowing downward past `_stack_end` into the adjacent Wi-Fi `.bss`, rebooting the device; in the symbol map `g_pm`/`s_fragment`/`gWpaSm` sit below the stack bottom, and the old failure log `encode base 34680 B` plus the layout put the encode chain about 36.8 KiB further down. The fix moves `Runtime` to the heap (`Box::leak`), raising the main stack to `68,728 B`; it splits `Encvr::start`/`encode_frame` and adds `#[inline(never)]` to `RenderSet::tick`, `Schedule::process_intents`, `Schedule::tick`, `render::wire::wire` and `render::screen::build`. In the latest S3 ELF the main poll frame dropped from `entry a1, 0x75f0` (`30,192 B`) to `0x6df0` (`28,144 B`), then to `0x6ba0` (`27,552 B`) after the extra `inline(never)` markers; `[VOICE] encode base` dropped from `34,680 B` on the old image to `29,600 B`, and is `29,008 B` on the latest image (about `39.7 KiB` free). Remaining risk: margin against the historical encode-chain estimate is about 3 KiB, and no recording soak longer than 30 s was run.
- **Scene frame version 2 and FPS/debug overrides**: `FrameSnapshot` gains `fps`/`debug`, `FRAME_VERSION`/`DELTA_VERSION` become 2, and old versions are explicitly rejected; new `FrameOverrides`/`encode_frame_overrides`/`apply_overrides` carry readout overrides, the native painter supplies real fps/debug/camera overrides, the two WASM branches read fps/debug from the snapshot, and the Camera branch explicitly calls `CameraPage::view_frame`. `[test]` `paint_overrides_round_trip_and_old_versions_are_rejected` passes; the WASM is `963,116 B` and 5 scene fixtures match native/WASM pixels byte-for-byte.
- **Camera-page scene picture**: `AppPainter::paint_camera` publishes `ScenePixels` from the raw `target.frame` before painting the page ink, with overrides carrying fresh `CameraSnapshot`/fps/debug/black ground; `RemoteSink::offer_snapshot_with_pixels` carries the overrides too. Scene resources are tracked by content digest; `SceneView` updates `delivered_resource` only after the last resource chunk ACK, and a newly connected view or changed resource resends the full resource set. `[test]` `camera_scene_snapshot_carries_readout_overrides_and_resends_resources_on_reconnect` and `camera_paint_offers_raw_frame_and_real_readout_before_page_ink` pass.
- **Card remote entries inside the section area**: the three remote icons moved into `DeviceCardSections`' `.card-section-bar`, using `.card-section-icon` sizing, hover and `.active` highlight; they keep `data-remote-view`/`aria-label`/`aria-expanded`/`aria-controls`/`title`. The preview renders below the section bar; hiding all sections (the eye button) also hides the preview and closes its channel, and clicking a remote icon while hidden restores the section area before expanding the preview; the icons do not participate in section long-press pinning or drag reordering. `[test]` the 4 updated `deviceCardRemote.spec.tsx` cases pass (including icon placement, hiding with the section area and restoring from the icon).

`[measured]` 2026-12-27 latest image and on-device retest (S3 product target flashed with explicit `IOT_PORT`, LAN Wi-Fi direct HTTP, no TLS): `moon run iot:image` produced S3 app `5,752,736/6,291,456 B` (91.44%) and C6 app `3,834,976/6,291,456 B` (60.96%). After flashing S3, serial boot logged `[DISPLAY] ... main stack 68728 B` with reset reason `CoreUsbUart`, `0 crashed boot(s) in a row` and no panic. Two recordings triggered through `POST /api/v1/action` in the same boot were `2,880 ms / 9,272 B` and `29,920 ms / 96,176 B`; both `start`/`stop` returned `{"ok":true}` and logged `[REC] stopped recording ...` with no PANIC/reboot; the latest image logs `[VOICE] encode base 29008 B of 68728 B`. Not yet verified: real-device visual/pixel inspection of the browser Camera-page scene picture (needs browser-side work), and a recording soak longer than 30 s.

`[measured]` 2026-12-27 final gates: root `cargo fmt --check && cargo clippy -- -D warnings`, `apps/iot` `cargo fmt --check`, `moon run iot:check-host`, `moon run iot:check-c6`, `moon run iot:check-s3`, `moon run iot-ui:typecheck`, `moon run iot-ui:test` (56 files / 503 passed), `moon run server-ui:typecheck`, and `pnpm --dir apps/iot-ui run test:parity` (WASM `963,116 B`, 5 scenes match) all pass.

## 2026-12-27 remote feature consolidation, code and UI dedupe

- **Feature consolidation**: `remote-mirror`/`remote-semantic`/`remote-scene` merged into one `remote = []` soft feature, enabled by the S3 and host aggregates and disabled on the C6; the pages, channels, sessions and protocols of forms 2/3/4 stay separate, and manifest type names and `/ws/*` paths are unchanged. Non-remote builds use the same-signature `RemoteHub` stub in `runtime/feature/remote/off.rs`, no mounted remote routes from `network/remote_off.rs`, and inert arbitration from `input/remote_off.rs`, so transport/render/input consumers carry no feature `cfg`.
- **Rust and UI cleanup**: deduplicated the remote hub, input arbitration, network routing and painter/render; the UI extracts shared pointer handling (`useRemotePointer`), localStorage JSON helpers (`remoteStorage`), generic chunk assembly, generation keys/window requests and protocol-table/pointer-clamping helpers reused by the three remote pages and `RemoteViewport`/`RemoteButtons`, without changing wire protocols, paths, view names or localStorage keys.
- **Docs**: `development/iot/{features,remote,architecture}` and this record now state the single `remote` feature, the stub-off path and the shared UI helpers.
- **Test isolation**: `remote::capture_test_lock` serializes the hub/painter/simulation mirror tests that touch the global capture demand, so parallel tests cannot observe temporary demand held by another test in `capture::wanted`.

`[measured]` Gates after consolidation: `cargo fmt --check` at the repo root and `apps/iot`, root `cargo clippy --workspace -- -D warnings`, `moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `test` / `test-nopage`, `moon run iot-ui:typecheck` / `test` (56 files / 503 passed) / `build` (wasm `964,212 B` raw / `448,779 B` gzip, 21 gzip files `365,132 B` excluding wasm, first screen `288,321 B` gzip), `moon run server-ui:typecheck`, `moon run docs:check-translation` (74 pages) and `moon run docs:build` (120 pages) all pass. Test counts: `iot:test` `166 + 10 + 790` passed, `iot:test-nopage` 204 passed.

`[measured]` 2026-12-27 flashing and boot readback: after identifying boards by `Chip type` with `espflash board-info` (S3 16 MB, C6 8 MB), both were flashed with explicit `IOT_PORT`: S3 via `moon run iot:flash-s3` (`App/part. size: 5,751,200/6,291,456 bytes, 91.41%`, watchdog reset), C6 via `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling` (`3,835,488/6,291,456 bytes, 60.96%`); both reported `Flashing has completed!`. `moon run iot:tool -- log ... --until "this boot is healthy"` read back no panic: S3 logged `boot page is Menu` and healthy in 3.9 s, C6 logged `boot page is Headless` and healthy in 2.8 s (both `0 crashed boot(s) in a row`).

## Final gates, images and flashing

`[measured]` Final gates on 2026-12-25: `cargo fmt --check` (repo root and `apps/iot`), root `cargo clippy --workspace -- -D warnings`, and `moon run iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` passed; `moon run --force iot:smoke-host` actually ran and invoked the five remote simulations; direct test runs: `iot-core` 713 + 10 passed, `iot-app` `host,localpage` 1245 passed, `host` (no page) 350 passed; `server-ui:typecheck` and `server-ui:test` (1 passed), `iot-ui:typecheck` and `iot-ui:test` (54 files / 478 passed) passed; `moon run docs:check-translation` passed for 74 pages and `moon run docs:build` for 120 pages; changed source files have no leftover `console.log`.

`[measured]` `moon run iot:image`: S3 app `5,302,192/6,291,456 B` (84.28%), C6 app `3,394,112/6,291,456 B` (53.95%). After reading chips/flash sizes with `espflash board-info`, both boards were flashed with explicit `IOT_PORT`: S3 via `moon run iot:flash-s3`, C6 via `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`; both reported `Flashing has completed!` with the same app size as the image. Reset serial readback after flashing showed no panic on either board: S3 logged `[IOT] boot page is Menu` and `[WATCHDOG] ... this boot is healthy`, with `6,176,948 B` heap free before the page server mounts, display stack peak `22,992/64,176 B` and core 1 stack peak `3,004/8,192 B`; C6 logged `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start`, `Headless`, `160 MHz` and `[WATCHDOG] ... this boot is healthy`, with `148,964 B` heap free before the page server mounts. Both boards associated with the network and reached the page-server mount; these heap readings are at boot, and the S3 runtime `heapMin` under browser load is in the section above.

`[measured]` Final gates on 2026-12-26 (final worktree after fixing the main-task stack overflow and clearing the no-page warnings): `cargo fmt --check` (repo root and `apps/iot`), root `cargo clippy --workspace -- -D warnings`, and `moon run --force iot:check-s3` / `check-c6` / `check-host` / `check-host-nopage` / `check-features` / `lint` / `lint-host` / `lint-smoke` / `smoke-host` all passed; direct test runs: `iot:test` `166 + 10 + 787` passed, `iot:test-nopage` 204 passed, `iot:test-tool` all passed (30/2/6/1/1/44/4/1); `iot-ui:typecheck`, `iot-ui:test` (56 files / 501 passed), `iot-ui:build` (21 gzip files, `365,409 B` excluding wasm, first screen `288,283 B`, wasm gzip `447,974 B`), `server-ui:typecheck` and `server-ui:test` (1 passed) passed; `moon run docs:check-translation` and `moon run docs:build` passed. Changed source files have no leftover `console.log`.

`[measured]` 2026-12-26 fix and images: fixed the S3 main-task stack overflow by replacing `Tree::init_in_place`'s `[Node; MAX_NODES]` stack temporary (`Ui::boxed_with_viewport` was `entry a1, 0x5450` = `21,584 B`) with per-node in-place writes, reducing `Ui::boxed_with_viewport` to a `64 B` frame; removed the `FrameSnapshot` stack copies in `AppPainter::paint`/`paint_camera` and `Hub::offer_snapshot_with_pixels` by passing `ground` as a parameter. The old image overflowed the S3 main-task stack and tripped the guard; the final image version is `0.1.0-dev.0.20261226.13d50b1`, with S3 app `5,746,928/6,291,456 B` (91.34%, `merged.bin` 16 MiB) and C6 app `3,841,024/6,291,456 B` (61.05%, `merged.bin` 8 MiB). After read-only board identification with `espflash board-info`, both boards were flashed with explicit `IOT_PORT` (S3 via `moon run iot:flash-s3`, C6 via `moon run iot:tool -- flash c6 --flash-size 8mb --partition-table partitions/esp32c6-devkitc-1.csv target/riscv32imac-unknown-none-elf/release/vanling`); both reported `Flashing has completed!` with app sizes matching the images. Reset serial readback after flashing showed no panic on either board: S3 logged `Normal start`, `boot page is Menu` and `this boot is healthy` (3.8 s), with display stack peak `34,176/61,456 B`, core 1 stack peak `3,196/8,192 B`, and `6,176,624 B` heap free before the page server mounts; C6 logged `Normal start`, `Headless`, `160 MHz` and `this boot is healthy` (2.8 s), with `148,896 B` heap free before the page server mounts. Both boards associated with the saved network and reached the page-server mount; full serial logs are not committed to avoid leaking network identifiers.

## Screenless S3 path and unfinished items

- `[measured]` `moon run iot:check-s3` compiles with the product feature `lckfb-szpi-esp32s3` (including the then-named `remote-mirror`, `remote-semantic`, `remote-scene` and `localpage`; the three remote features were consolidated into one `remote` feature on 2026-12-27), confirming the scene/semantic/mirror protocol and runtime modules compile for the S3 target; `moon run iot:check-c6` confirms the C6 path with the remote feature off still compiles. Host simulations need neither a physical screen nor a browser, and `host-smoke` actually runs all five scripts. S3/C6 flashing and boot readback results are in the section above.
- `[measured]` The screenless S3 path and scene backend/protocol were verified on the final image: S3 boot had `6,176,948 B` heap free before mounting the page server, display stack peak `22,992/64,176 B`, core 1 `3,004/8,192 B`; under browser load `heapMin` was `3,801,796 B` with `crashedBoots` 0; host 24 pages, 8 representative S3 pages and browser 23 pages have build/encode/render/input data above. Not measured: TLS (direct HTTP/WS here), a pixel-level comparison between browser rendering and device frames, and S3 per-page capture for all 24 pages (8 representative S3 pages, 23 browser pages). These remain follow-up evidence and do not block v1 compilation, runtime path or protocol verification.
- `[measured]` The 2026-12-26 final image verified the compile paths, host simulations, healthy boot after flashing both boards and final build artifact sizes (see "Final gates, images and flashing"); the 2026-12-26 image did not rerun browser end-to-end, input latency, RTT, S3 capture for all 24 pages, or a pixel-level comparison between browser rendering and device frames, and TLS was not measured; the 2026-12-25 S3/browser/RTT numbers remain only as the old-image baseline and are not new-image readings.
- Deferred items (not implemented in v1): independent per-screen page stacks, cross-virtual-screen span/wall, per-screen controller leases and finer permissions, Window Management API automatic placement, and the optional hybrid semantic control tree. Only protocol/model seams are reserved for them; see the v1 and deferred scope in `docs/content/development/iot/remote.en.md`.
