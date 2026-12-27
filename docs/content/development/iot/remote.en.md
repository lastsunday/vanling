+++
title = "Remote Screen Protocols and Multi-Screen Model"
weight = 25
[extra]
source_file_hash = "206479837a54aaae2e4af4061b6799e6f3e1bee6"
translated_at = "2026-12-27T17:28:48Z"
+++

# Remote Screen Protocols and Multi-Screen Model

A device screen is no longer only "ship the pixels". The test is **who computes the display, what travels, and who owns state and hit testing**. The four forms share one `remote` runtime feature while keeping separate pages, channels, sessions and protocols; they never share one `RemotePage` mode switch. `remote` is enabled by `lckfb-szpi-esp32s3` and host and disabled on the C6; off, there are no remote routes or input arbitration, and a same-signature `RemoteHub` stub takes over.

## Four-form boundaries

| Form | Device feature / page / channel | Who computes the display | What travels | State, layout, hit testing |
| --- | --- | --- | --- | --- |
| 1 Existing WebUI | existing `/ws`, `WebState`, `Service::apply` | browser-native console | semantic facts (page, link, lights, audio, playback, media, `describe`/`manifest`) | device owns state and business; browser sends actions |
| 2 Pixel mirror | `remote` / `RemoteMirrorPage` / `/ws/mirror` | device paints every pixel | first/full JPEG keyframe and small-damage RAW RGB565 patches; negotiable quality and max frame rate; per-view damage baseline and ACK retransmit | device owns everything; browser only scales/renders and returns contacts and button edges |
| 3 Semantic snapshot | `remote` / `RemoteSemanticPage` / `/ws/semantic` | browser draws native controls inside device geometry, no free reflow | versioned semantic snapshot (VSM2, compatible with VSM1); after negotiating `CAP_SEMANTIC_DELTA`, sends `VSMD` node deltas against each view's ACK baseline | device owns state, business, layout and hits; browser sends focus/IME/pointer/semantic operations |
| 4 Scene / distributed | `remote` / `RemoteScenePage` / `/ws/scene` | browser WASM runs the same shared Rust UI framework and renderer as the device; Canvas only presents final pixels | shared snapshot baseline/delta chunks and real image resources (RGB565/RGB888); after negotiating `CAP_SCENE_TILES`, camera resources update only changed ≤32×32 tiles | device owns state, layout and hits; browser only renders and returns input |

Form 1 behaviour, `WebState`, `/ws` frames and the old page state machines stay unchanged. Forms 2/3/4 never read private `WebState` page fields and never see device-internal `PageDescriptor` / `PageSnapshot` concepts (a password draft, say). The optional "hybrid semantic control tree" (form 4 subtree inside form 3) is reserved but off in v1.

## Display policy and output sinks

Logical screen `0` is owned by the projection/raster model; the physical panel is only an output sink that can attach or detach at runtime. Compiled support, runtime discoverability and physical panel presence are three independent facts:

- Compilation capability layers: `iot-ui-core` offers `projection` (model/page declarations/snapshot codec), `raster = ["projection"]` (shared rasteriser and WASM bridge) and `localpage = ["projection","raster"]`; `iot-app` offers `projection`, `raster`, `panel = ["raster"]`, `remote = ["projection"]` and `localpage = ["projection","raster","panel"]`. The `remote-mirror` pixel path also needs `raster`; the C6 does not enable `remote`.
- `DisplayState { policy: Sync|RemoteOnly, panel_present }` is device-authoritative and RAM-only, defaulting to `Sync` and never preserving `RemoteOnly` across reboot. `DisplayIntent::SetPolicy` is the configuration action; `RemoteIdle` (last active remote view disconnected) and `Wake` (physical button only) are not actions and only restore `Sync` from `RemoteOnly`. The web action `{"op":"display","action":"policy","policy":"sync"|"remoteOnly"}` routes through the same intent; `WebState` broadcasts `display: {policy, panelPresent}` (field mask `1 << 18`, manifest `fields=["page","roles","display"]`, `actions=["page","display"]`). The frontend shows the display policy control and panel online state, and remote entries depend on compiled support plus runtime availability, not on `panelPresent`.
- `ScreenRenderer` resolves two output sinks via `DisplayState::outputs(local, remote)`: `PanelSink` independently gates the backlight ceiling, backlight write and flush; `RemoteOutput` owns the capture registry, scene snapshot/pixels and mirror offer, and the painter itself does not know about remote sinks. `RemoteOnly` only disables the panel sink while remote views continue; panel attach/detach does not replace the logical screen, bump `topology_gen` or drop remote views — only logical screen removal or virtual screen resize changes topology. With no panel, an `OffscreenSurface` is allocated on demand and freed when no consumer remains; with no local or remote consumer there is zero repaint, capture and encode.

## Shared UI framework and form-4 rendering

`apps/iot/crates/ui-core` (crate `iot-ui-core`) is the target-independent shared layer: UI types, fonts and glyph masks, image decode, clipping, colour conversion/quantisation and rounding, shared page declarations/registry, snapshot codec and the final pixel renderer. The device compiles the same code natively (no WASM runtime); the browser compiles the same crate to `wasm32-unknown-unknown`, and `sceneWasm.ts` only moves snapshot/resource bytes in and copies back the RGBA pixels produced by the shared renderer. The page only uses `putImageData`; it never uses `fillText`, Canvas drawing/antialiasing or platform floating point to compute canonical pixels.

The `localpage` feature controls compilation of page declarations and rendering: the S3 product and web host enable it, while the page-less C6 build disables it but still compiles shared types and business services. `iot-core` / `iot-app` re-export the original module paths; the shared `Service` trait lives in the non-gated `shared::service`, while `LocalPage` and friends live in the page layer.

Form 4 no longer sends/renders the old TS display list and offers no bitmap fallback for old or insufficient clients: a `CAP_SCENE` or protocol-version mismatch returns an explicit error. The device encodes VSM2 scene baselines/deltas from the same `FrameSnapshot` and sends them in chunks; real image content (such as a camera frame) travels as hash-addressed RGB565/RGB888 resources handled by the shared renderer. Device native, host and WASM outputs are compared byte-for-byte on one fixture to pin fonts, glyphs, clipping, colour quantisation and rasterisation.

## Shared reserved fields, configuration and physical buttons

Ready, input and ACK all carry the same version fields; even a single-screen v1 keeps them (the first `hello` carries only `screen_id`/`key`/`caps`, and `ready` supplies authoritative versions):

- `screen_id`: stable screen ID (`u8`; physical screen is fixed `0`, virtual screens `1..`).
- `topology_gen`: incremented on every topology add/remove/reorder.
- `viewport_gen`: incremented when a screen's visible pixel size, rotation or explicit virtual resize changes.
- `layout_gen`: incremented when that screen's layout is rebuilt (on demand, also follows `viewport_gen`).
- `state_epoch`: projection version of page/business state, incremented on state changes.

New channels never put the device key in a URL and no longer fetch an HTTP ticket. The browser opens `/ws/<form>` directly and authenticates in its first `hello` (`{"t":"hello","screen_id":...,"key":"...","caps":...}`); the device checks it against the current `watch.key()` with the same model as `/ws`, binds the screen/session and returns authoritative generations, session, negotiated capabilities and the physical button list `buttons: [{id,label}]` in `ready` (currently one Boot key on S3/C6). Each window/tab opens its own WebSocket; no SharedWorker is needed, and Window Management API (`getScreenDetails`, user gesture/permission, optional placement enhancement) is not required because manual multi-window stays available. The old `POST /api/v1/screen/ticket` route, ticket store and query ticket were removed, without adding CORS.

Every new binary frame has a 24-byte header:

```
[0] version=1   [1] kind   [2] screen_id   [3] flags
[4..6] seq      [6..8] reserved
[8..12] topology_gen  [12..16] viewport_gen
[16..20] layout_gen   [20..24] state_epoch
```

Text control frames (`ready`/ACK/input/config/error) are JSON objects that must carry the matching version fields; the first `hello` only authenticates and declares capabilities. The device accepts only input matching the screen's current generations; stale input is dropped and answered `err/stale` without closing the connection, and other version/capability errors are explicit. Physical button down/up uses a separate JSON input `{t:"button", generations..., id, seq, phase:"down"|"up"}` sharing the per-view input sequence with pointers; the device validates capability, button list, generations and sequence and claims the controller lease through `RemoteArbiter`. The browser only sends down/up; click/long-press/double-click recognition stays on the device and reuses the same `ButtonRecognizer`, `LONG_PRESS_MS` and `ClickAggregator::default()` as the physical button. Physical buttons preempt remote presses; forced cancellation drops held presses without emitting actions.

Form-2 quality/frame-rate configuration negotiates `CAP_MIRROR_CONFIG = 8`: JSON `config {t:"config", quality, max_fps}` is both request and effective-config reply (quality 20..95, default 65; max FPS 1..30, default 15; the device clamps each field). Legacy clients advertising only `CAP_RAW565|CAP_JPEG` omit both fields and stay unthrottled (effective `max_fps=0`), receive no config messages and cannot be reconfigured. The shared encoder takes the most conservative quality/FPS among configured views, accumulates damage from skipped frames until the next capture slot, and steps keyframe quality down by 10 from the requested quality until it fits the 40 KiB cap.

## Screen and topology

`iot_core::ui::topology` is the one authority (device-owned, read-only to browsers):

- `Screen { id, kind: Physical|Virtual, rect: {x,y,w,h}, width, height, rotation, scale_pct, viewport_gen, layout_gen, active }`.
- `Topology { screens: [Option<Screen>; MAX_SCREENS], topology_gen, state_epoch }` with `add_virtual`/`remove`/`resize_virtual`/`set_rect`, `presentation(id)` and generation queries.
- `Presentation { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch, width, height, footer_rows }` feeds each screen's renderer and projection. The physical screen defaults to `320×240`, `CONTENT_BOTTOM=228`, `FOOTER_ROWS=12`; virtual screens are not fixed to 4:3 or 320×240, and pages read their dynamic viewport/constraints from `Ui::viewport()`.

Invalidation rules:

1. Topology changes (add/remove/reorder, explicit virtual resize) increment `topology_gen`, and the affected screen's `viewport_gen`/`layout_gen`; every session cancels held contacts and drops input from old generations.
2. Affected screens receive a full baseline (full snapshot/semantic/keyframe); deltas stop at the generation boundary.
3. A removed screen's views receive detach (`{"t":"detach","screen_id":...,"reason":"removed"}`) and close; views are never silently rebound to another screen.
4. Local browser window resize or moving to another monitor scales locally (CSS/Canvas) only and never changes device topology.
5. Physical-screen resize is rejected (`err/readonly`); virtual resize is debounced on the device, then explicitly committed with a generation increment.

Multi-screen v1 shares one page state and page stack (one `Ui` projected to each screen's `Presentation`); independent per-screen page stacks are only a reserved trait/field. Cross-virtual-screen span/wall is reserved; physical screens never split across screens.

## Per-screen flow control, multiple views and sharing

- Each screen owns its send state: encoded frame cache, `inflight` (one sequence), `pending` (latest-wins, only the newest waiting frame) and bounded queue depth. A slow client only stalls its own view/screen, never another screen.
- Multiple views of one screen: the device encodes once, caches per screen and fans out on the server to each view's own ACK/send window; each view's outbox is bounded (`MAX_OUTBOX = 8`). Views share a **session-level single controller lease** in v1 (per-screen leases are deferred): pointer/button/focus/IME/semantic messages with valid generations claim the lease for that view; when another view takes over, the previous holder's held remote contacts/buttons are cancelled and remote cancellation is flagged, and detaching the view or removing its screen clears a stale holder. New input carries the latest `seq`; physical input always preempts and cancels held remote contacts.
- Form 2 is `FrameDamage`-driven, with damage and baselines maintained per view. Each view keeps accumulating pending damage while throttled or waiting on its single in-flight ACK; idle views share one encode only when their `(needs_keyframe, pending_damage)` match, and views with no pending damage are skipped. A non-first, non-full frame whose damage rectangles total ≤ `RAW_PATCH_MAX_BYTES` (16 KiB) sends a RAW RGB565 patch (`MRW1` + rect geometry/pixels); the first frame, a full frame, empty damage or larger damage sends a JPEG keyframe: `encode_jpeg565` starts at the effective configured quality and steps down by 10 until the length is ≤ `KEYFRAME_MAX_BYTES` (40 KiB). One in-flight ACK plus latest-wins; budget and queue depth are per screen; capture stops with zero capture cost when no `WANT_MIRROR` demand exists; an encode failure is treated as no frame, queued nowhere and counted nowhere. Legacy clients that did not negotiate `CAP_MIRROR_CONFIG` have effective max FPS 0 (unthrottled).
- Form 4: the device sends shared snapshot baseline/delta chunks (1 KiB) and real image resource chunks (4 KiB), with per-view in-flight state, ACK, resource baseline and timeout retransmit; resources are hash-deduplicated and cached, and reconnect resends the baseline full images and required resources. A full resource chunk is `[hash u32][kind=2 u8][width u16][height u16][index u16][count u16][RGB565…]`. A view that negotiated `CAP_SCENE_TILES = 16`, with an existing same-size resource baseline whose full-image digest changed, receives only tiles whose tick digest changed: kind 4, with `[x u16][y u16][w u16][h u16]` appended to the chunk header and ≤32×32 RGB565 rows as payload; a single tile fits within one 4 KiB resource chunk. Legacy views that did not negotiate the capability keep receiving full kind 2 chunks. Device and WASM build layout and rasterise from the same snapshot; WASM `scene_resource_tile` patches only the matching rectangle; there is no bitmap fallback or second browser drawing path. Resize or generation changes rebuild and resend a full baseline; local view scaling only changes browser presentation size, never device logical geometry or hit testing.
- Form 3 checks `state_epoch`/`viewport_gen`; VSM2 snapshots carry a nested semantic tree, clip rectangles, node kinds (button, switch, checkbox, radio, slider, text input, select, toggle group, segmented, chip, ListTile, custom and more), labels/values, focus/selected/pressed/disabled state and generations; legacy VSM1 still decodes with defaults for new fields. A view that negotiated `CAP_SEMANTIC_DELTA = 64` receives `VSMD` v1 node deltas within the same generation: `VSMD` + `delta_version=1 u16` + `tree_version u16` + `width/height/focus u16` + `screen_id u8` + four generations u32 + `changed_count u16` + `removed_count u16` + changed VSM2 node records + removed node keys `u64`. Deltas are always computed against that view's last ACKed baseline; on generation changes, reconnect or inability to apply, the device falls back to a VSM2 snapshot; clients without the capability or VSM1 clients keep receiving full VSM2 snapshots. The device validates semantic operations `{t:"op", generations..., tag, seq, op:"activate"|"set-value"|"text-commit", value?, text?}`: generations, attached page, monotonic sequence, tag/kind, disabled state, slider bounds, input focus and text length (≤64 bytes), then routes to the page/business. Focus and IME are also explicit messages (IME text ≤ 512 bytes, committed text ≤ 64 bytes). The browser renders the device tree/clipping and native controls, aggregates and deduplicates descendant labels, handles keyboard focus, IME and scroll/zoom, and takes device replies as truth; layout and hit authority remain on the device.

## Browser remote surfaces and device card

`RemoteViewport` gives the three remote pages a shared scroll area, local display size, Fit and Reset controls; settings persist per device+form in localStorage `vanling.remote-viewport.<entryId>.<form>` (width/height clamped to 1..8192, Fit keeps the device's natural aspect ratio, Reset removes the stored value). Canvas/semantic surfaces keep device logical dimensions; only the stage CSS size scales. Pointer coordinates still map through `getBoundingClientRect()` back to device logical dimensions. The touch-scroll toggle stops sending pointers and switches `touch-action` to pan so tall pages are easy to browse on small screens.

Per `resolved.views`, the device card puts mirror/semantic/scene into the ordinary section set (`SectionId` values `mirror`/`semantic`/`scene`), with icons in `.card-section-bar` and labels from the section titles. Clicking matches every other section: it opens a temporary section; long-pressing an icon to pin it puts it in the pinned area with the drag handle, icon, name, collapse, move-up, move-down and unpin controls. The body renders the matching remote page inside `.card-section-body` in `compact` mode (page header/actions/footer hidden, same renderer, channel and button replica). The bespoke preview header, close button and "Open full page" button are gone; switching, collapsing, hiding or unmounting a section unmounts its remote page, closing the channel and releasing held remote buttons.

## Fidelity contract and limits

- Form 2 is pixel-exact (browser only scales); device-encoded keyframes are bounded by the 40 KiB cap and the effective quality/FPS configuration.
- Form 4 device-native, host and WASM outputs are byte-identical on the same fixture; the browser only displays RGBA returned by the shared renderer and never uses Canvas text/paths/antialiasing or platform floating point to produce canonical pixels. Real image resources are decoded/drawn by the shared renderer.
- Form 3 control geometry and state come from the device snapshot; the browser only presents native controls and submits input and never decides hits or business state.
- Not done: splitting one frame's 2D UI pixels across device/browser; moving state/business/layout/hit testing into the browser; render offload for physical mirror; bitmap fallback for legacy clients.

The device adds no navigable `LightPage`/`LocalPage` remote page; each form's own `Remote*Page` only projects the current page onto its channel, leaving old `PageId` ordering and page behaviour untouched.

## v1 and deferred scope

v1: independent four-form channels/pages; `Screen`/`Topology` and generations; dynamic viewport; same-screen multi-view (encode once, fan out, shared lease); multiple virtual screens sharing page state; per-screen flow control and fair scheduling; multi-window with independent WS and first-`hello` authentication; mirror quality/FPS configuration with legacy compatibility; physical-button replica with device-side recognition; shared UI framework/WASM scene rendering with native/device parity verification; VSM2 semantic controls with VSM1 fallback; remote scroll/local sizing and card remote sections; testable on Host, S3 and C6.

Deferred (only seams/fields reserved): independent per-screen page stacks; cross-virtual-screen span/wall; per-screen controller leases; Window Management API auto placement; optional hybrid semantic control tree.
