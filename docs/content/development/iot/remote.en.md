+++
title = "Remote Screen Protocols and Multi-Screen Model"
weight = 25
[extra]
source_file_hash = "c422513528373a7026a4768230ed17196de5d0ee"
translated_at = "2026-12-27T06:11:39Z"
+++

# Remote Screen Protocols and Multi-Screen Model

A device screen is no longer only "ship the pixels". The test is **who computes the display, what travels, and who owns state and hit testing**. The four forms share one `remote` runtime feature while keeping separate pages, channels, sessions and protocols; they never share one `RemotePage` mode switch. `remote` is enabled by `lckfb-szpi-esp32s3` and host and disabled on the C6; off, there are no remote routes or input arbitration, and a same-signature `RemoteHub` stub takes over.

## Four-form boundaries

| Form | Device feature / page / channel | Who computes the display | What travels | State, layout, hit testing |
| --- | --- | --- | --- | --- |
| 1 Existing WebUI | existing `/ws`, `WebState`, `Service::apply` | browser-native console | semantic facts (page, link, lights, audio, playback, media, `describe`/`manifest`) | device owns state and business; browser sends actions |
| 2 Pixel mirror | `remote` / `RemoteMirrorPage` / `/ws/mirror` | device paints every pixel | first/full JPEG keyframe and small-damage RAW RGB565 patches; negotiable quality and max frame rate | device owns everything; browser only scales/renders and returns contacts and button edges |
| 3 Semantic snapshot | `remote` / `RemoteSemanticPage` / `/ws/semantic` | browser draws native controls inside device geometry, no free reflow | versioned semantic snapshot (VSM2, compatible with VSM1) plus control geometry/focus/values | device owns state, business, layout and hits; browser sends focus/IME/pointer/semantic operations |
| 4 Scene / distributed | `remote` / `RemoteScenePage` / `/ws/scene` | browser WASM runs the same shared Rust UI framework and renderer as the device; Canvas only presents final pixels | shared snapshot baseline/delta chunks and real image resources (RGB565/RGB888) | device owns state, layout and hits; browser only renders and returns input |

Form 1 behaviour, `WebState`, `/ws` frames and the old page state machines stay unchanged. Forms 2/3/4 never read private `WebState` page fields and never see device-internal `PageDescriptor` / `PageSnapshot` concepts (a password draft, say). The optional "hybrid semantic control tree" (form 4 subtree inside form 3) is reserved but off in v1.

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
- Form 2 is `FrameDamage`-driven. A non-first, non-full frame whose damage rectangles total ≤ `RAW_PATCH_MAX_BYTES` (16 KiB) sends a RAW RGB565 patch (`MRW1` + rect geometry/pixels); the first frame, a full frame, empty damage or larger damage sends a JPEG keyframe: `encode_jpeg565` starts at the effective configured quality and steps down by 10 until the length is ≤ `KEYFRAME_MAX_BYTES` (40 KiB). One in-flight ACK plus latest-wins; budget and queue depth are per screen; capture stops with zero capture cost when no `WANT_MIRROR` demand exists; an encode failure is treated as no frame, queued nowhere and counted nowhere. Legacy clients that did not negotiate `CAP_MIRROR_CONFIG` have effective max FPS 0 (unthrottled).
- Form 4: the device sends shared snapshot baseline/delta chunks (1 KiB) and real image resource chunks (4 KiB), with per-view in-flight state, ACK and timeout retransmit; resources are hash-deduplicated and cached, and reconnect resends the required baseline and resources. Device and WASM build layout and rasterise from the same snapshot; there is no bitmap fallback or second browser drawing path. Resize or generation changes rebuild and resend a full baseline; local view scaling only changes browser presentation size, never device logical geometry or hit testing.
- Form 3 checks `state_epoch`/`viewport_gen`; VSM2 snapshots carry a nested semantic tree, clip rectangles, node kinds (button, switch, checkbox, radio, slider, text input, select, toggle group, segmented, chip, ListTile, custom and more), labels/values, focus/selected/pressed/disabled state and generations; legacy VSM1 still decodes with defaults for new fields. The device validates semantic operations `{t:"op", generations..., tag, seq, op:"activate"|"set-value"|"text-commit", value?, text?}`: generations, attached page, monotonic sequence, tag/kind, disabled state, slider bounds, input focus and text length (≤64 bytes), then routes to the page/business. Focus and IME are also explicit messages (IME text ≤ 512 bytes, committed text ≤ 64 bytes). The browser renders the device tree/clipping and native controls, aggregates and deduplicates descendant labels, handles keyboard focus, IME and scroll/zoom, and takes device replies as truth; layout and hit authority remain on the device.

## Browser remote surfaces and device card

`RemoteViewport` gives the three remote pages a shared scroll area, local display size, Fit and Reset controls; settings persist per device+form in localStorage `vanling.remote-viewport.<entryId>.<form>` (width/height clamped to 1..8192, Fit keeps the device's natural aspect ratio, Reset removes the stored value). Canvas/semantic surfaces keep device logical dimensions; only the stage CSS size scales. Pointer coordinates still map through `getBoundingClientRect()` back to device logical dimensions. The touch-scroll toggle stops sending pointers and switches `touch-action` to pan so tall pages are easy to browse on small screens.

Under `device-card-head`, `resolved.views` adds three mirror/semantic/scene icon buttons (`data-remote-view`, `aria-expanded`, reusing `nav.<form>` labels). Clicking expands the matching preview inside the card, one at a time; switching/collapsing unmounts the preview to close its channel and release held remote buttons, alongside an entry to open the full page. The three remote pages and `RemoteScreenShell` accept `compact`, hiding page header/actions/footer while keeping the same renderer, channel and button replica as the full page.

## Fidelity contract and limits

- Form 2 is pixel-exact (browser only scales); device-encoded keyframes are bounded by the 40 KiB cap and the effective quality/FPS configuration.
- Form 4 device-native, host and WASM outputs are byte-identical on the same fixture; the browser only displays RGBA returned by the shared renderer and never uses Canvas text/paths/antialiasing or platform floating point to produce canonical pixels. Real image resources are decoded/drawn by the shared renderer.
- Form 3 control geometry and state come from the device snapshot; the browser only presents native controls and submits input and never decides hits or business state.
- Not done: splitting one frame's 2D UI pixels across device/browser; moving state/business/layout/hit testing into the browser; render offload for physical mirror; bitmap fallback for legacy clients.

The device adds no navigable `LightPage`/`LocalPage` remote page; each form's own `Remote*Page` only projects the current page onto its channel, leaving old `PageId` ordering and page behaviour untouched.

## v1 and deferred scope

v1: independent four-form channels/pages; `Screen`/`Topology` and generations; dynamic viewport; same-screen multi-view (encode once, fan out, shared lease); multiple virtual screens sharing page state; per-screen flow control and fair scheduling; multi-window with independent WS and first-`hello` authentication; mirror quality/FPS configuration with legacy compatibility; physical-button replica with device-side recognition; shared UI framework/WASM scene rendering with native/device parity verification; VSM2 semantic controls with VSM1 fallback; remote scroll/local sizing and card inline previews; testable on Host, S3 and C6.

Deferred (only seams/fields reserved): independent per-screen page stacks; cross-virtual-screen span/wall; per-screen controller leases; Window Management API auto placement; optional hybrid semantic control tree.
