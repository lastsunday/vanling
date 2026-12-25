+++
title = "Remote Screen Protocols and Multi-Screen Model"
weight = 25
[extra]
source_file_hash = "f31e364cc73c2041ab1bde6d4a3801dcc8e3fd2c"
translated_at = "2026-12-25T09:15:02Z"
+++

# Remote Screen Protocols and Multi-Screen Model

A device screen is no longer only "ship the pixels". The test is **who computes the display, what travels, and who owns state and hit testing**. The four forms are separate features, pages, channels, sessions and protocols; they never share one `RemotePage` mode switch.

## Four-form boundaries

| Form | Device feature / page / channel | Who computes the display | What travels | State, layout, hit testing |
| --- | --- | --- | --- | --- |
| 1 Existing WebUI | existing `/ws`, `WebState`, `Service::apply` | browser-native console | semantic facts (page, link, lights, audio, playback, media, `describe`/`manifest`) | device owns state and business; browser sends actions |
| 2 Pixel mirror | `remote-mirror` / `RemoteMirrorPage` / `/ws/mirror` | device paints every pixel | first/full JPEG keyframe and small-damage RAW RGB565 patches | device owns everything; browser only scales/renders and returns contacts |
| 3 Semantic snapshot | `remote-semantic` / `RemoteSemanticPage` / `/ws/semantic` | browser draws native controls inside device geometry, no free reflow | versioned semantic snapshot plus control geometry/focus | device owns state, business, layout and hits; browser sends focus/IME/pointer |
| 4 Scene / distributed | `remote-scene` / `RemoteScenePage` / `/ws/scene` | browser renders the display list; complex leaves fall back to device bitmaps | stable node IDs, run/glyph refs, resource hashes, deltas and bitmap fallback | device owns state, layout and hits; browser only renders and returns input |

Form 1 behaviour, `WebState`, `/ws` frames and the old page state machines stay unchanged. Forms 2/3/4 never read private `WebState` page fields and never see device-internal `PageDescriptor` / `PageSnapshot` concepts (a password draft, say). The optional "hybrid semantic control tree" (form 4 subtree inside form 3) is reserved but off in v1.

## Shared reserved fields and frame header

Ready, input and ACK all carry the same version fields; even a single-screen v1 keeps them (the first `hello` carries only `screen_id`/`key`/`caps`, and `ready` supplies authoritative versions):

- `screen_id`: stable screen ID (`u8`; physical screen is fixed `0`, virtual screens `1..`).
- `topology_gen`: incremented on every topology add/remove/reorder.
- `viewport_gen`: incremented when a screen's visible pixel size, rotation or explicit virtual resize changes.
- `layout_gen`: incremented when that screen's layout is rebuilt (on demand, also follows `viewport_gen`).
- `state_epoch`: projection version of page/business state, incremented on state changes.

New channels never put the device key in a URL and no longer fetch an HTTP ticket. The browser opens `/ws/<form>` directly and authenticates in its first `hello` (`{"t":"hello","screen_id":...,"key":"...","caps":...}`); the device checks it against the current `watch.key()` with the same model as `/ws`, binds the screen/session and returns authoritative generations and session in `ready`. Each window/tab opens its own WebSocket; no SharedWorker is needed, and Window Management API (`getScreenDetails`, user gesture/permission, optional placement enhancement) is not required because manual multi-window stays available. The old `POST /api/v1/screen/ticket` route, ticket store and query ticket were removed, without adding CORS.

Every new binary frame has a 24-byte header:

```
[0] version=1   [1] kind   [2] screen_id   [3] flags
[4..6] seq      [6..8] reserved
[8..12] topology_gen  [12..16] viewport_gen
[16..20] layout_gen   [20..24] state_epoch
```

Text control frames (`ready`/ACK/input/error) are JSON objects that must carry the matching version fields; the first `hello` only authenticates and declares capabilities. The device accepts only input matching the screen's current generations; stale input is dropped and answered `err/stale`.

## Screen and topology

`iot_core::ui::topology` is the one authority (device-owned, read-only to browsers):

- `Screen { id, kind: Physical|Virtual, rect: {x,y,w,h}, width, height, rotation, scale_pct, viewport_gen, layout_gen, active }`.
- `Topology { screens: [Option<Screen>; MAX_SCREENS], topology_gen, state_epoch }` with `add_virtual`/`remove`/`resize_virtual`/`set_rect`, `presentation(id)` and generation queries.
- `Presentation { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch, width, height, footer_rows }` feeds each screen's renderer and projection. The physical screen defaults to `320×240`, `CONTENT_BOTTOM=228`, `FOOTER_ROWS=12`; virtual screens are not fixed to 4:3 or 320×240, and pages read their dynamic viewport/constraints from `Ui::viewport()`.

Invalidation rules:

1. Topology changes (add/remove/reorder, explicit virtual resize) increment `topology_gen`, and the affected screen's `viewport_gen`/`layout_gen`; every session cancels held contacts and drops input from old generations.
2. Affected screens receive a full baseline (full scene/semantic/keyframe); deltas stop at the generation boundary.
3. A removed screen's views receive detach (`{"t":"detach","screen_id":...,"reason":"removed"}`) and close; views are never silently rebound to another screen.
4. Local browser window resize or moving to another monitor scales locally (CSS/Canvas) only and never changes device topology.
5. Physical-screen resize is rejected (`err/readonly`); virtual resize is debounced on the device, then explicitly committed with a generation increment.

Multi-screen v1 shares one page state and page stack (one `Ui` projected to each screen's `Presentation`); independent per-screen page stacks are only a reserved trait/field. Cross-virtual-screen span/wall is reserved; physical screens never split across screens.

## Per-screen flow control, multiple views and sharing

- Each screen owns its send state: encoded frame cache, `inflight` (one sequence), `pending` (latest-wins, only the newest waiting frame) and bounded queue depth. A slow client only stalls its own view/screen, never another screen.
- Multiple views of one screen: the device encodes once, caches per screen and fans out on the server to each view's own ACK/send window; each view's outbox is bounded (`MAX_OUTBOX = 8`). Views share a **session-level single controller lease** in v1 (per-screen leases are deferred): pointer/focus/IME messages with valid generations claim the lease for that view; when another view takes over, the previous holder's held remote contacts are cancelled and remote cancellation is flagged, and detaching the view or removing its screen clears a stale holder. New input carries the latest `seq`; physical input always preempts and cancels held remote contacts.
- Form 2 is `FrameDamage`-driven. A non-first, non-full frame whose damage rectangles total ≤ `RAW_PATCH_MAX_BYTES` (16 KiB) sends a RAW RGB565 patch (`MRW1` + rect geometry/pixels); the first frame, a full frame, empty damage or larger damage sends a JPEG keyframe: `encode_jpeg565` tries quality 65/55/45/35 in order until the length is ≤ `KEYFRAME_MAX_BYTES` (40 KiB). One in-flight ACK plus latest-wins; budget and queue depth are per screen; capture stops with zero capture cost when no `WANT_MIRROR` demand exists; an encode failure is treated as no frame, queued nowhere and counted nowhere.
- Form 4 derives stable node IDs from declaration paths; delta diff keys on node content hashes, transfers in chunks of `SCENE_CHUNK_NODES = 16` nodes, and caches glyph/image assets by hash (`MAX_SCENE_RESOURCE_BYTES = 512 KiB`, evicting the oldest entries over budget); ACK carries sequence and generation as a roundtrip fence; resource frames carry a 4-byte little-endian hash plus pixel bytes, with per-view in-flight state, ACK and timeout retransmit. Reconnect starts with a full baseline. Resize rebuilds the full scene and layout; local view scaling stays client-side.
- Form 3 checks `state_epoch`/`viewport_gen`; version-1 semantic snapshots (`VSM1`) carry control geometry, focus and generations; focus and IME are explicit messages (IME text ≤ 512 bytes); resize sends a full layout baseline. All input still hits through device `Pointers`/`Services::on_input`; layout/hit authority is never moved to the browser.

## Scene, hybrid fallback and fidelity

`iot_core::ui::scene` defines the scene/display-list projection of the same `Ui`:

- `SceneNode` carries a stable `node_id`, parent, rect/clip, style, content hash and kind: group, text run, vector/display-list node, or bitmap leaf.
- Text keeps runs and glyph references (glyphs are resources hashed by face + char), not bitmap-only; resources (glyph/image/bitmap) are content-hash addressed and cached.
- Hybrid distributed rendering: an unsupported control or a subtree/leaf the device judges expensive may fall back to a **device pre-rasterised bitmap** (bitmap resource + rect). Switching happens on frame boundaries with capability handshake + resource hash + ACK generation and hysteresis, avoiding flapping: more than `SCENE_HEAVY_NODES = 96` nodes for `FALLBACK_HYSTERESIS = 2` consecutive frames switches to device bitmaps and resends a full baseline; returning to the vector class needs `RECOVER_HYSTERESIS = 4` consecutive light frames, then rebuilds the baseline.
- Not done: splitting one frame's 2D UI pixels across device/browser; moving state/business/layout/hit testing into the browser; render offload for physical mirror.

Fidelity contract: form 2 is pixel-exact (browser only scales); form 4 accepts browser renderer antialiasing/glyph differences unless the node is a device bitmap or on a deterministic glyph path. Font/atlas strategy follows measured bytes/CPU; there is no silent system-font fallback.

The device adds no navigable `LightPage`/`LocalPage` remote page; each form's own `Remote*Page` only projects the current page onto its channel, leaving old `PageId` ordering and page behaviour untouched.

## v1 and deferred scope

v1: independent four-form channels/pages; `Screen`/`Topology` and generations; dynamic viewport; same-screen multi-view mirror (encode once, fan out, shared lease); multiple virtual screens sharing page state; per-screen flow control and fair scheduling; multi-window with independent WS and first-`hello` authentication; hybrid bitmap fallback; testable on Host and a screenless S3.

Deferred (only seams/fields reserved): independent per-screen page stacks; cross-virtual-screen span/wall; per-screen controller leases; Window Management API auto placement; optional hybrid semantic control tree.
