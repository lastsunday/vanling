+++
title = "HTTPS, WebSocket and Live Media Record"
weight = 68
sort_by = "weight"
[extra]
source_file_hash = "14e77cfdca03692dc3f3e4cf9bdacf08d62d395b"
translated_at = "2026-12-20T10:02:35Z"
+++

<!-- doc-audience: ai -->

# HTTPS, WebSocket and live media record

The console now carries the page, the device state and two-way audio/video: TLS on 443, the state and voice on `/ws`, and the camera on `/ws/video` — two WebSockets, each on its own connection. **AI-produced, not reviewed by a human**; see [the parent note](@/records/_index.en.md).

Every claim is tagged: **`[test]`** has a unit test, **`[measured]`** has a hardware measurement with a reproduction, **`[alleged]`** is not reproduced here.

## Why it has to be `https://vanling.local`

`getUserMedia` only exists in a **secure context**. `http://192.168.x.x` is not one, `http://localhost` is, but the device is not on localhost; the page therefore has to be served over HTTPS — upgrading only the WebSocket to `wss` is not enough.

HTTPS fixes the scheme; the browser still checks that **the URL's host matches the certificate SAN**. The station's address comes from DHCP and cannot be baked in at build time; the leaf lists **the current address** on every boot and always keeps `vanling.local`, and the firmware runs an mDNS responder that answers `vanling.local A`. Both `https://<ip>` and `https://vanling.local` open the page directly.

- The setup access point stays plain HTTP (`http://192.168.4.1`): it only hands over credentials, needs no media, and has no secure-context problem.
- Without the anchor the page is the equivalent of self-signed and gets a one-time warning; installing the anchor removes it and keeps the page a secure context. The anchor can be downloaded from `http://<ip>/ca.der` when HTTP is on (redirect mode still serves plaintext `/ca.der`); with port 80 off, trust the anchor out of band or fetch it from `https://<ip>/ca.der`.
- Warning text and click paths on phones and desktops were not recorded per browser. `[alleged]`

## Certificates and keys

The device signs for itself: on the first boot that finds no CA scalar in the `creds` record it makes a P-256 CA and stores the 32-byte scalar in `creds` (single version 1); the leaf key is generated per boot and never persisted. Both are signed on the part with `p256` and ECDSA-SHA256. The `apps/iot/crates/app/certs/` directory and every `include_bytes!` are gone.

- The CA and leaf are valid from 2026-01-01 to 2036-01-01. The server signs and does not validate its own chain; the `TimeProvider` is fixed at 2026-01-01. The frozen clock only makes a resumed session's `freshness` false (that gates 0-RTT, which is off); resumption itself still works.
- The leaf key is P-256 too. `[measured]` an Ed25519 leaf (CA still P-256) was tried: Chrome headless and an openssl that offers only `ECDSA+SHA256` cannot complete the handshake (`PeerIncompatible(NoSignatureSchemesInCommon)` in the device log), because browsers leave `ed25519` out of `signature_algorithms`. A P-256 signature costs about 70 ms more than Ed25519 (ClientHello pass 196–203 ms against 129 ms), but losing browsers is not worth it; the `ed25519-dalek` dependency is gone. The certificate says `EC (prime256v1)` and is still signed by the P-256 CA.
- The leaf SAN carries `vanling.local`, the current DHCP address, `192.168.4.1`, `127.0.0.1`, and up to four extra DNS names set on the page (48 bytes each in `creds`, validated as hostnames).
- When the address changes (another network, a renewed lease) the leaf is re-signed under the same CA, so an installed anchor keeps working. `LinkWatch` caches the `ServerConfig` and rebuilds when the address or the names move.
- The anchor's DER is assembled in memory; `http://<ip>/ca.der` and `https://<ip>/ca.der` serve the same bytes. The page shows the SHA-256 fingerprint and can edit the names or regenerate the CA (the old anchor stops matching at once).
- **The CA private key sits in plaintext in the flash record**: whoever can read flash can impersonate this device but no other. Acceptable for a LAN console; a product would need a secure element or encrypted storage.
- The `rustls-rustcrypto` README says **"USE THIS AT YOUR OWN RISK! DO NOT USE THIS IN PRODUCTION"**: only some suites are implemented and neither rustls nor RustCrypto is FIPS-certified. It was chosen because it is pure Rust with no C toolchain and compiles for xtensa directly.

Dependencies: `rustls 0.23` with default features off, `custom-provider` and `hashbrown` on; the provider comes from `rustls-rustcrypto`. `getrandom` uses a custom backend: `__getrandom_v03_custom` in `main.rs` reads the chip RNG, and the `xtensa-esp32s3` rustflags carry `--cfg getrandom_backend="custom"`; without it the entropy source does not link. `p256` and `sha2` were already in `rustls-rustcrypto`'s tree; naming them directly is what lets the core call them.

## TLS through the unbuffered API only

`tls.rs` wraps an `embassy_net::TcpSocket` as a `TlsStream` and drives the state machine on every read and write:

- The `discard` count returned by `process_tls_records` must be removed from the **front of `incoming` before the next call**; skipping it re-parses records forever.
- Bytes produced by `EncodeTlsData` must be flushed, and `TransmitTlsData` must be followed by `done()`, or the handshake stalls.
- Writing goes through `WriteTraffic::encrypt(fragment, room)`, which returns the ciphertext length; fragments are cut at `MAX_FRAGMENT = 16 KiB`, matching the server's `max_fragment_size`. 16 KiB is the protocol's record ceiling and lets one record fit `OUT_BYTES = 16 KiB + 512 B`, so a full record is flushed once.
- The three buffers are heap `Vec`s: `IN_BYTES` and `PLAIN_BYTES` are **16 KiB + 256 B**, `OUT_BYTES` is 16 KiB + 512 B. The 16 KiB came out of measurement: the browser coalesces several WebSocket messages into one TLS record and sends them back to back, and a 3 KiB `incoming` overflowed as soon as audio and video were both on, dropping the session. `fill()` reports `Oversize` when `incoming` fills rather than silently truncating.
- `read` blocks on the socket in `Idle` and returns `Ok(0)` when the peer closes. `write` returns `bytes.len()` so callers keep the HTTP "write it all" convention.

## Throughput and concurrency

- The station runs 16 page sockets (`STA_PAGE_SOCKETS`, S3 only; the C6's heap does not hold sixteen, and sixteen make it reboot in a loop with `memory allocation of 5840 bytes failed` while mounting the page server) with 12 KiB RX and 24 KiB TX, so a TLS record is no longer cut by a 4 KiB buffer; every socket buffer is heap-allocated and does not sit in the main stack's static pool. The C6's sockets and record buffers use a smaller set of their own, see below.
- `set_nagle_enabled(false)`: answers leave as fast as they are encrypted rather than waiting for a full segment.
- Handshake and first request are timed separately: 10 s for the handshake, 3 s for the request. The first read also drives the TLS handshake, so only it gets the long budget.
- Station ports follow the persisted `WebConfig`, with at most two services: HTTP+HTTPS+redirect runs the full page on 443 and only a lightweight redirector on 80 (`GET /ca.der` returns the plaintext DER, everything else is a 301 to `https://<host><path>`, `Host` wins and falls back to the current IPv4); HTTP+HTTPS without redirect serves the full page on both; HTTP-only runs only the 80 page; HTTPS-only runs only the 443 page and does not listen on 80. No-TLS builds force HTTP-only (`effective_web()`). The setup access point stays plain HTTP and gets none of these listeners.
- The S3's `PRODUCT_HEAP_BYTES` went from 512 KiB to 6 MiB (the other 2 MiB of PSRAM stay for media); sixteen busy sockets cost about 1.4 MiB.
- **The drain budget after an answer must outlast one retransmission.** TCP only promises an ordered byte stream, while a TLS record has to arrive whole before anything decrypts, so one lost segment of a 16 KiB record leaves the peer with zero plaintext until it is filled in. smoltcp's RTO starts at 1 s and doubles, and `settle` used to `abort` after 1 s, exactly before the retransmission: `[measured]` the 16,845 B CSS answer took 38 ms to write, `send_queue` then sat still at 5,633 B, the budget expired, the socket was reset, and the client received 0 bytes 15 s later. It is 10 s now, and the leftover count goes to the debug log.
- The station's 24 KiB TX buffer is only the **application-side** ceiling; how many frames can be pushed at the radio in one go is set by `esp-radio`'s `TX_QUEUE` and the driver's internal heap. This board gives the radio 48 KiB of internal heap (15.5 KiB `dram_seg` plus 32 KiB of reclaimed dcache), and six dynamic RX buffers still leave 14.3 KiB (`driver heap 14300 B of 48640 B left after init`). `TX_QUEUE` stays at 4: rc.0's `WIFI_TX_RETRY` (on by default, pinned in `.cargo/config.toml`) keeps a rejected frame queued for the next poll instead of letting it vanish after submission the way beta.1 did. `MAX_BURST_SIZE` went from 3 to 4, the four dynamic RX buffers: it only changes how much the downlink advertises at once, costs no extra heap and leaves the TX queue alone. `[measured, beta.1 era]` about 11 KiB of the CSS's 12-frame burst was acknowledged and the rest came from retransmission, so the bottleneck is loss, not "the burst is too big".
- `[measured, 2026-12-13]` With the drain budget fixed the same CSS arrives whole on the S3 in 6.7–11 s (it was 0 bytes and a reset before) and the 190 KB JS in 31 s (about 6 kB/s), while that link showed 0% ICMP loss but 24–738 ms of RTT. **The same asset takes 0.125 s on the C6** (the 190 KB JS takes 0.83 s, about 230 kB/s); both boards sit on the same access point, channel 11, RSSI −52…−61, so what is left on the S3 is that board's radio, not this write or close path.
- `[measured, 2026-12-14]` The **rc.0 + `codegen-units = 16` product image** took this path all the way: a 1.42 s handshake (P-256 via `rustls-rustcrypto`, half of the whole request on an S3), then the 190,004 B (gzip) JS in 2.57 s total — about 160 kB/s once the handshake is subtracted. The next request on the same connection (a 16,845 B CSS) took 78 ms, about 216 kB/s. The written-out, decompressed file is 631,704 B and byte-identical to `apps/iot-ui/dist`, so TLS, gzip and chunking all held. From the same boot: `/` is 200 (**with `Accept-Encoding: gzip`; without it, 406**, because the firmware carries only the gzip copy), `/ca.der` is 200 and 341 B, and port 80 answers 301 to `https://192.168.1.136/`. At the time of that measurement the C6 tier had no `tls` (`esp32c6-devkitc-1` carried `wifi` only), so it served plain HTTP on 80: `/` was 200 (the gzip-only copy again), `/ca.der` was not a route there and fell back to the SPA (page up 1.2 s after boot, address 5.7 s in). It now carries `tls`; see the C6 section below.

## The WebSocket session

The handshake is done in `ws.rs`: `Sec-WebSocket-Accept = base64(SHA-1(key + GUID))`. `sha1` is the only hash dependency added for it; base64 is about twenty hand-written lines, avoiding another crate. The client's first text frame must be `{"t":"hello","key":"<this boot's key>"}` within five seconds or the socket gets `1008`; on success the server answers `{"t":"ready"}`. `/ws` and `/ws/video` each handshake and authenticate on their own; `/ws` accepts only `hello/state/sub/op/media (audio)/speaker/describe/manifest`, `/ws/video` only `hello/media (camera)`, and any other `t` gets `err not this lane`.

Server messages:

| message | meaning |
| --- | --- |
| `state` | the whole state: page/link/roles/backed/lights/backlight/glow/audio/playback/volume/muted/dropped/health/input/motion (with `tilt`)/level |
| `diff` | top-level `d` carries only changed, subscribed top-level fields; an empty diff is not sent; the client may shallow-merge it onto the previous state |
| `sub` | `{"t":"sub","fields":"link,health"}` selects fields as a **field-name list** (comma or space separated, not a numeric bitmask); unknown names are ignored, an empty or wholly unknown set returns `err`, and the next message is a full `state` |
| `describe` | `{"t":"describe","id"}` → device identity `{name,mac,setup,fw,chip,heap,heapTotal}` plus `manifest` (below) |
| `manifest` | `{"t":"manifest","id"}` answers `manifest` alone without `device` |
| `op` | reuses the HTTP action dispatch: `{"t":"op","op":"light",...}` |
| `media` | `/ws`: `{"t":"media","audio":bool,"volume":0..100}`, the two fields are independent and only present fields apply (a `volume`-only message leaves the microphone demand alone); `/ws/video`: `{"t":"media","video":bool,"remote":bool,"fps":1..10}` |
| `ack` / `err` | echo the client's `id` when present |

- State is compared every 25 ms and sent only when it changed. Both the first `state` and every `sub` resend the whole document, so a client never merges a diff into a stale cache. A control tick relays microphone packets before comparing state, and `diff` waits at least 100 ms (`DIFF_INTERVAL`); one tick's audio burst is capped at 20 ms (`AUDIO_BURST_BUDGET`) and one frame's write at 250 ms (`AUDIO_WRITE_BUDGET`), dropping the rest of the burst on timeout so audio cannot starve state and reads on a jittery link.
- `sub` narrows only `diff`: `full_message` ignores the mask and always writes every field, while `diff_message` writes only the top-level fields in the mask into `"d":{...}`. A `sub` sets `pager.mask = fields_mask(fields)` and `pager.last = None`, so the next message is necessarily full. Empty diffs are not sent. The console subscribes per view (across tabs it unions the requested fields, and leaving a page restores all fields), shallow-merging each `diff.d` into the current state; `sub` remains a protocol capability and no subscription behaves like `FIELD_ALL`.
- One message goes out in one whole-frame `Stream::write`: `frame_in_place` writes the header in front of the body; small control frames are merged on the stack, state and audio reuse a heap buffer with `FRAME_HEAD`, and video frames reserve 4 bytes before the body. Only an oversized control frame (such as a large ping echo) falls back to two writes; one TLS record carries one message instead of one record each for header and body.
- A write ends as `Sent / TimedOut / Lost`: a `diff` timeout leaves `last` unchanged and retries after 100 ms; an audio timeout drops the rest of that burst without ending the session; an I/O error closes it.
- The session is not bounded by `ANSWER_BUDGET` (30 s): that budget covers HTTP writes and the scan stream; a long-lived socket is bounded by write timeouts and socket errors.
- Every way a session ends releases only its own lane's bits: `/ws` gives back `WANT_MIC`, `/ws/video` gives back `WANT_VIDEO | WANT_REMOTE`; closing the camera lane also calls `delivered()` once so the next session does not inherit the previous one's "not yet delivered". A detached UI also stops its microphone and camera and resets its toggles.
- The frame parser rejects fragmentation, unmasked frames and oversized frames; `ping` is echoed as `pong`; a normal close answers `1000`.
- **The write loop counts progress rather than attempts**: a ~20 KiB camera frame needs two TLS records, and before each encrypt rustls hands over whatever the peer already sent (`ReadTraffic`), which is progress too. An earlier fixed budget of four retries declared `Busy` and killed the session as soon as video started (`[TLS] the write stayed blocked ... state read` on the serial log). Reading bytes and producing records now both reset the counter; only eight turns with nothing moved close the connection. A single frame that does not drain within `WRITE_BUDGET` (2 s) is `TimedOut`: the video lane treats that as a peer that stopped reading and closes, while the control lane keeps `last` unchanged for a `diff` and drops that burst of audio; an I/O error still closes the session, because otherwise the HTTP server sharing that task hangs with it. `[measured]` the same scenario no longer drops the session after the fix.

## The module manifest (`describe` / `manifest`)

The console does not hard-code pages by product name: after auth `/ws` takes `{"t":"describe","id":N}` and answers with the same identity info as `/api/v1/hello` (`name`/`mac`/`setup`/`fw`/`chip`/`heap`/`heapTotal`) plus the compile-time manifest; `{"t":"manifest","id":N}` answers the manifest alone. Its `api` is the semantic id `"/api/v1/manifest"` (**not an HTTP route**), `version: 1`, and each `modules[]` entry is `{type,instance:0,version:"1.0",fields,groups,actions[,assets]}`, generated from `WebState.roles`/`backed` and board features: `system`, `network`, `display`, `lights`, `motion`, `audio`, `playback`, `camera` (`system` carries `assets:["/ca.der"]`, `camera` carries `assets:["/ws/video"]`); before a state is published (`state: None`) it falls back to `network`/`display`/`lights` from `cfg!(feature=…)`. Runtime hardware-probed hot-plugging is out of scope this round.

- The message has its own `MANIFEST_MSG_BYTES = 1536` buffer and reuses the WS session's scratch; overflow refuses rather than truncating, answering `{"t":"err","id":…,"msg":"the manifest did not fit"}`.
- `[test]` `the_manifest_follows_the_board_capabilities_and_keeps_assets_optional` (modules from `roles`/`backed`, `assets` only on the camera), `the_manifest_refuses_a_buffer_that_cannot_hold_it`, `describe_carries_identity_and_the_manifest_and_manifest_alone_does_not` and `describe_reports_a_short_buffer_instead_of_truncating` pin the output and the bound.
- The client (`apps/iot-ui/src/manifest.ts`) maps known modules onto views and subscribes `fields` per view through `sub`; a version or `api` mismatch degrades every module to the generic `GenericModule` panel, an unknown type degrades only itself with unknown field names filtered out, and before `describe` arrives the same list is synthesised from `roles`/`backed`.
- `[measured, 2026-12-18]` After flashing both boards, a direct `/ws` probe from the host (both boards need their device CA explicitly, or the C6 is misread as a 1006): the S3 `describe` returned 8 modules (`system`/`network`/`display`/`lights`/`motion`/`audio`/`playback`/`camera`) with `system:["/ca.der"]` and `camera:["/ws/video"]`; a standalone `manifest` returned the same 8 modules with `api:"/api/v1/manifest"`, `version:1`. The C6 (no screen, no motion/audio/camera hardware) returned only `system`/`network`/`lights` from both `describe` and `manifest`, with only `system` carrying an asset. On both boards `sub {"fields":"health"}` answered `ack`, the next `state` was still full, and every sampled `diff.d` after it carried only `health` (2 samples on the S3, 6 on the C6); on the S3, `motion.tilt` was populated after `sub {"fields":"motion"}` and 6–10 s idle produced no non-empty `diff` (consistent with the send gate firing only on actual field changes), while the C6's `motion` was all zero with `valid:false`. Both booted without a panic; heap before the page server mounted was 6,182,748 B on the S3 and 150,832 B on the C6.

## The state document

`/api/v1/state` and the WS `state`/`diff` messages carry the same `WebState`. On 2026-12-14 it gained three groups: `input` (`down`/`x`/`y`, screen coordinates), `motion` (three axes of mG in `accel`, three axes in 0.1 °/s in `gyro`, plus `valid`) and `level` (A-weighted microphone RMS, in LSB). Each group has its own `FIELD_*` mask and takes part in the diff; on a board with no motion part `motion` is all zero and `valid=false`. On 2026-12-17 it gained `volume` (0–100, the last speaker level the device accepted; 0 on a board with no speaker), with mask `FIELD_VOLUME = 1 << 15` and `FIELD_ALL = u16::MAX`. On 2026-12-18 `motion` gained `tilt:[roll,pitch,yaw]` (0.1°, promoted from `MotionSample.tilt_deg_x10` to `WebState.motion_tilt`), taking part in the diff and `FIELD_MOTION`; yaw is a relative integrated value and drifts without a magnetometer (the console labels it as such).

## Media frames

Four binary lanes ride two WebSockets; the first byte names the lane:

| lane | direction | payload |
| --- | --- | --- |
| `0x11` | device → browser | one 20 ms mono Opus packet on `/ws` (16 kHz, 24 kbit/s, CELT-only), one binary message per packet |
| `0x12` | browser → device | one 20 ms Opus packet on `/ws`; the browser encodes every 20 ms, and live voice is one packet per message |
| `0x13` | device → browser | `[0x13,w_hi,w_lo,h_hi,h_lo,jpeg]` on `/ws/video`, `w=320`, `h=240`, baseline colour JPEG (4:2:2, quality 65, 40 KiB per-frame ceiling) |
| `0x14` | browser → device | `[0x14,w_hi,w_lo,h_hi,h_lo,pixels]` on `/ws/video`, `w=160`, `h=120`, RGB565, high byte first; the device upscales 2× nearest-neighbour to the panel |
| `0x15` | browser → device | file playback batch on `/ws`, `[0x15,count u8,(len u16 BE,opus)...]`, `count` 1–50, whole frame including the lane byte ≤7 KiB, each packet non-empty and ≤1,276 B; file Opus at 48 kbit/s |

Trade-offs:

- **The device sends 320×240 colour JPEG** (4:2:2, quality 65, 40 KiB per-frame ceiling, `CAMERA_STEP = 1`): chroma is sampled 2:1 horizontally, one chroma block beside two luminance blocks, which brings colour back for roughly a tenth more bytes; `CAMERA_MIN_MS` keeps the stream no faster than one frame per 350 ms (a capture including wake, ~200 ms of full readout and ~89 ms of encode, with the clock on only while capturing), and `camera_ms()` clamps any faster request to that same 350 ms. Encoding goes into a heap buffer, so the main stack never carries it; while streaming, the local panel does not show the feed (with `WANT_VIDEO && !WANT_REMOTE` it only captures and encodes), `WANT_VIDEO | WANT_REMOTE` captures on the time-driven beat and overlays the browser picture, while `WANT_REMOTE` alone takes `CameraPaint::RemoteOnly`, leaves the sensor untouched, paints one frame only when the browser frame generation changes and parks (see `camera.md`). The browser sends 160×120 RGB565, 38,400 B per frame: this TLS read path measures about 200 kB/s, so 320×240 (153,600 B) saturates it at 1 fps and piles sockets up, while 160×120 fits two a second; the device upscales 2× nearest-neighbour to the 320×240 panel. Audio is still 16 KB/s.
- **Audio is Opus, with one set of settings on both ends**: 16 kHz mono, 24 kbit/s for live voice and 48 kbit/s for file playback, complexity 0, VBR, DTX and FEC off; the device uses `opus1`'s `Application::RestrictedCelt`, the browser uses WebCodecs `AudioEncoder`/`AudioDecoder`, and the host tool also uses `opus1` (`opus-pure` is only the second implementation in the bidirectional interop test), so no side transcodes the same packet. `[measured, S3 at 240 MHz]` CELT-only encodes a frame in 5.7 ms (5.9 ms max) where VoIP/SILK takes 12.2 ms — which is what lets the encoder stay in the coordinator tick. A packet averages 61 B.
- Video is newest-frame-first: `Frame` uses an odd/even `seq` to detect tearing, so a slow reader never gets half a picture; a lane more than a buffer behind drops the oldest and counts `dropped`.
- **Pictures no longer compete with samples for one queue**: the camera has its own `/ws/video`, and a 25–40 KB JPEG splits into a dozen TLS records on its own socket; the microphone's 25 ms frames on `/ws` are no longer pushed behind them. The old `SEND_QUEUE_LIMIT`/`backlog_ok` pair patched two latency classes onto one socket and is gone; each lane is bounded only by its own `WRITE_BUDGET` (2 s), so a picture that will not drain closes the video lane alone and leaves HTTP and audio untouched. The video lane still sends only the newest generation, so a slow reader never gets half a frame.
- **The device camera is decided by the media lane, not by the current page.** `ScreenRenderer` treats `media::WANT_VIDEO | WANT_REMOTE` as "the camera owns the picture", so turning on video or the browser camera upstream produces frames from any page; when the stream ends (`/ws/video` releases its bits) it forces a repaint of the user's page, putting the camera picture away. The old rule read the current page, which forced a jump to the Camera page and left the last camera frame on screen after leaving it.
- **Browser-only (`WANT_REMOTE`) no longer repaints every tick**: the old implementation had no `WANT_VIDEO`, took the `advance` preview path, and the cached frame returned `Fresh` every 20 ms, so continuous full-screen repaints starved the executor and network; `CameraPaint::RemoteOnly` now reads the sensor's stored snapshot without resume/advance, the renderer paints one frame only when the browser picture generation changes and returns `Drive::Idle`, and `serve()` calls `wake_render()` after releasing its bits so the user's page is drawn back — see `@/records/iot/camera.md`. `[measured, S3 2026-12-18]` During `13` browser-only frames over `13.54 s`, an independent Node HTTPS probe polling `/api/v1/state` every 500 ms got `30/30` 200s (median 310 ms, max 1,915 ms).
- **A parked frame loop is pulled up by `MediaWake`**: after a `media` message the WS task calls `wake_render()`, which fires a `Signal`; the coordinator's `select5` then runs `RenderSet::wake()` on that tick. Without it a still page leaves the renderers `Idle`, and the first frame waits for the next page interaction.
- Call capture is not page-bound: when `media::wanted() & WANT_MIC`, `DemandSystem` forces the AUDIO claim to `Continuous`; otherwise the page's demand would stop capture.
- **Encoding follows the 25 ms coordinator tick, not the WS session**: the session future already sits 36,684 B down the main stack (TLS record buffers plus session state), and the Opus encode chain on top overflows it (the board raised `Stack overflow detected`). `VoiceSystem` now owns the encoder in the coordinator: each tick it encodes the microphone lane into a heap-backed 16-slot outgoing packet ring (320 ms) that every control session reads; each control session opens live + file channels from the master mixer's 8-channel pool when it authenticates, each with a 32,768-sample (2.048 s, about 64 KB) zero-filled heap PCM ring; the 32 / 128-slot packet lanes (640 ms / 2.56 s) and Opus decoders are zero-filled onto the heap only when that lane's first packet arrives, and `VoiceSystem` decodes into those channels in a bounded round-robin (at most 10 packets per tick, alternating each session's live/file lanes) after checking that the PCM ring can hold a whole frame, leaving the packet queued otherwise; a full ring makes `MixHandle::push` refuse and count. Sessions only move finished packets and never touch the codec. `VoiceHub` and `VoiceSystem` are built and injected by the composition root (nothing under `runtime/` declares module-level `static`; `module_boundaries` pins that); a board that never opens a voice lane or has no speaker (C6) pays none of that heap. `[measured]` the encode base is 20,036 B against a 69,960 B stack, and 295-1,005 frames over 6-20 s run without an overflow and with a longest gap of 93-130 ms. A late tick encodes at most ten frames (200 ms) and drops older whole frames; `AUDIO_SAMPLES` (512 ms) is sized against one 320×240 encode of about 380 ms. Browser file playback prefills 100 packets (2 s), then every 200 ms tops up to "estimated played + 2 s" in `0x15` batches of at most 50 packets and a whole frame of at most 7 KiB; more than 2 s behind, it flushes the device and re-anchors the origin. The control WS RX is raised to 8 KiB with a masked-frame headroom assertion.
- The speaker path is the `core::drivers::mixer` master mixer: each stream expands decoded 16 kHz PCM to 48 kHz with integer 3× interpolation and a Q16 gain with 10 ms fades; channels and one-shot source slots sum in saturating i32 and clamp to ±23,000 LSB for the small power amp's headroom. A short underrun holds the last sample, and after three seconds without input the channel fades out over the ramp and releases instead of stepping to 0 (a click); page cues enter 4 source slots and stack with every stream without cutting it. The channel pool is fixed at 8, and `fill` runs in the feed interrupt with integer arithmetic only, no allocation, no logging and no long lock.

## Sixteen socket futures blow the main stack

`[measured, S3 2026-12-15]` The page server joined 16 `serve_socket` futures straight into the caller's frame: inside the tick that opens the camera stream that frame measured **125,344 B** against a 68 KiB main stack, so the board reset or wedged (no serial line at all, the whole network gone — it reads as a dead board). Boxing each lane into a `[Pin<Box<dyn Future + '_>>; N]` before `join_array` brought the same path down to **14,744 B** (`begin_connect` from 130,784 B to 16,736 B), with `[DISPLAY] stack peak 22416 B of 78720 B`.

The guard adds no state: `hold` calls `note_stack_high_water()` every round, so the network frame joins the same high-water statistic, and going back to the old shape shows up as a six-digit peak in the log.

`[measured, S3 2026-12-16]` **The voice codec does not live in the session either**: the encoder once started inside the WS session, whose base was 36,684 B, and the first encode tripped `esp-rtos`'s canary. Moving it to the coordinator's `VoiceSystem` brought the same board's base down to 34,844 B (65,824 B stack) and `media audio` ran 491 frames over 10 s with no overflow. The large frames on the encode chain are `OpusEncoder::encode` 8.8 KB, `encode_frame` 5.8 KB and `CeltEncoder::encode` 6.0 KB; `opus1`'s `xtensa` branch (`heap` feature) keeps the 32 KB CELT mode table on the heap, and the `.bss` that frees is what raises the main stack from its 57,344 B floor to 65,824 B.

`[measured, S3/C6 2026-12-17]` After switching to the fork's `xtensa` branch, both boards were rebuilt and flashed: S3 booted with a 69,936 B main stack, `media audio` read 110,720 samples over 10.16 s = 15,691 Hz (346 frames, longest gap 266 ms, mean level 1,309 LSB), and `media file` read 98,640 samples over 6.18 s = 15,966 Hz (8 batches, dropped 0, flushes 0); C6 booted with `[PLAY] no speaker wired` and 150,984 B of heap before the page server mounted, allocating no codec and raising no panic. The host tool's bidirectional interop test with `opus-pure` passes.

`[measured, S3 2026-12-16]` **The speaker-side sample buffer moved to the heap too**: once that round's shared speaker lane `SPEAKER_SAMPLES` grew to 4,096 (256 ms) the main stack fell back into the radio's `.bss` and the board panicked. Hiding the `Lane` itself behind an `AtomicPtr`, allocated on first use, puts the main stack back at 69,960 B — 8,208 B above the crashing build — and every WiFi `.bss` symbol (`g_pm` included) shifted down, clear of the stack. The fix is a thinner `.bss`, not smaller audio buffers; Round 14 replaced it with per-channel PCM rings allocated on the heap on demand.

## File playback: `0x15` batches, 2 s prefill, per-session channels

`[measured, S3 2026-12-16]` Browser file playback moved from one packet per `0x12` message to `0x15`: one binary message carries at most 50 packets and a whole frame including the lane byte of at most 7 KiB, and the sender session validates the whole batch (`file_batch`: malformed, truncated, zero-count, oversized or trailing-byte batches are dropped whole) before pushing into that session's lazily allocated 128-slot file packet lane; `0x12` remains one packet per message into a 32-slot live packet lane. A board without a speaker returns without opening channels or allocating packet lanes. The browser prefills 100 packets (2 s, in two batches of 50), then every 200 ms tops up to "estimated played + 2 s"; pause, seek, resume and stop send `{"t":"speaker"}`, and the device flushes only the sender session's file channel (clearing its PCM channel and resetting its file decoder and cursor) and wakes the renderer, leaving other sessions and cues untouched; `{"t":"speaker","query":true}` returns the mixer's consumed input-sample count `samples`, the refusal count `dropped`, the flush count `flushes` and the device time `ms` (the tool's `speaker_taken` reads `samples`). Progress is the wall-clock playback estimate rather than packets sent; more than 2 s behind, the browser flushes and re-anchors first. After authentication each control WS session opens live + file channels from the 8-channel pool, each with a 32,768-sample (2.048 s, about 64 KiB) PCM ring zero-filled onto the heap when the channel opens (`alloc_zeroed`); packet lanes and decoders are zero-filled onto the heap only when their first packet arrives.

- **A lazy allocation through a stack temporary corrupted the allocator**: the earlier shared packet ring was first written as `Box::new(Lane::new(...))`, so the 123,276 B `Lane` landed on the worker stack before moving to the heap and the log read `memory allocation of 123276 bytes failed` before reset. Packet lanes and `StreamRing` now go straight through `alloc_zeroed` (calling `handle_alloc_error` only on failure) with no same-sized stack temporary; S3 booted cleanly that round: `[STACK] core 1 peak 2908 B of 8192 B` with 6,178,728 B of heap before the page server mounted; C6 had 151,016 B before mount (`[PLAY] no speaker wired`, so no channels or rings). `StreamChannel`'s scratch is trimmed to `MIX_FRAME.div_ceil(3) = 80` input samples, shrinking the stack peak when constructing `MixerState`.
- **Batch probe** (that round's shared-lane model): a Node WSS client connected to `/ws`, sent 5 batches of 10 packets (10 ms TOC packets), then queried the `speaker` sample count every 200 ms: 0 → 7,520 → 8,000 → 8,000 → 8,000, exactly 50 × 160 samples, with no panic.
- **Browser file playback** (that round's shared-lane model): headless Chrome opened the Media page at `https://<ip>/`, picked a 6.0 s 16 kHz WAV and clicked Play on device; the progress slider read 3→7→10→13→20→23→27→30% within about 2 s and the `speaker` sample count rose monotonically from 8,000 to 112,320 (15.3–15.7 kHz cumulative over the first 6.3 s against a 16 kHz nominal rate), then stayed flat for about 4 s, with no panic in the capture window.
- The Wi-Fi link still had jitter and loss that round, so the wall-clock sample rate is only an order-of-magnitude reading; whether it sounds smooth or right has not been confirmed by ear.

## The microphone does not record by default

The browser media page starts with `talking` at `false`, and the `media` it sends on mount is `audio:false` — the device microphone is not recording by default from the UI (the device's own Audio page still answers to its own buttons). `WANT_MIC` only gates the push; switching it off sends `AudioIntent::Stop` over WS so the device page stops claiming "recording". A dropped socket runs `stopMicrophone` on the browser side too, so nothing keeps pushing into a lane nobody reads.

## Media self-check (`iot-tool media`)

Defects that used to need ears and eyes now come from a host-side command that prints numbers and fails with a non-zero exit code:

```sh
moon run iot:tool -- media audio --host 192.168.1.136 --key <key> --ca <ca.pem> --secs 4
moon run iot:tool -- media video  ...   # a frame at all; geometry, luma, colour, block seam, colour-over-brightness
moon run iot:tool -- media page   ...   # switch to Menu first, then require frames while state is not the Camera page
moon run iot:tool -- media remote ...   # the browser's direction: 38,400 B RGB565 per beat; the lane must stay open
```

- It drives `openssl s_client -quiet` with hand-written WS frames, adding no third-party WS dependency; `zune-jpeg` decodes the `0x13` frame independently, so the encoder cannot vouch for itself.
- Audio: the steady rate runs from the first frame to the last, so a slow startup tick is not a slow stream; an inter-frame gap above 512 ms (the lane length) means dropped samples; mean level is reported, not thresholded.
- Video: `320×240`, plus `colour-over-brightness` (the share of neighbouring pixels whose chroma steps while their brightness barely moves) under 4%; mean `colour` and the block seam are printed only — they misjudge a dark scene, while the byte-swapped frames read 9.5–13.7% colour-over-brightness (good frames 0.0%). `page` also reads `"page":{"name":...}` from state and fails if it is still `camera`, because that would not prove decoupling.
- The probe follows the lanes: `audio`/`tone` connect to `/ws`, `video`/`page` open their own `/ws/video`; both handshake and `hello` for themselves.
- The port is probed with `TcpStream::connect_timeout` first: `s_client` has no connect timeout, and a resetting board used to hang the old implementation.
- **The uplink verdict trusts only a close frame**: the device answers a close with `0x08`, while a broken pipe without one is the tool's own `s_client` leaving — it sends a silent `close_notify` whenever one stdin read returns 16 KiB (12,000 B goes through, 16,384 B never does). A picture is therefore written in 4 KiB traces 15 ms apart, the first one waits 600 ms for the sensor to start, and the error text names `s_client` rather than the lane. `--fps` is clamped to `UPLINK_FPS_MAX` (2), matching the page.

`[measured, S3 2026-12-16, Opus]` `media audio`: 15,860-16,050 Hz, 295-1,005 frames over 6-20 s, longest gap 93-130 ms (one run in the same batch showed 1,329 ms with no log to read, so it counts as not reproduced); `media video --fps 3`: 2.78 fps, 320×240 colour JPEG, 0% chroma outliers (`--fps 2`, the page's default, gives 1.98 fps); `media page` still gets frames after switching to Menu, `page menu`, 4.45 fps; `media remote --fps 2`: 10-16 frames over 5-8 s, 2.00 fps, 375-600 KiB up, lane still open on 5 runs in a row (the same image later broke twice, the pipe dying first at frames 7 and 9 with no close frame and no panic, as the `s_client` limit above predicts); `media tone`: 15,864 Hz = 0.99× real time. C6 has no camera and no microphone, so both checks exit non-zero, which is the correct verdict.

`[measured, S3 2026-12-15]` **standing on the Camera page costs microphone samples**: every preview frame captures and repaints the whole glass, starving the capture lane for 207–562 ms (the lane held only 192 ms at the time, so anything past it was dropped). The same board on the Menu page runs the same command at 65–90 ms with no drops. So run `media page` before `media audio`; that is not a loosened verdict but what that path actually measures (see the hazard above for the cost while video streams).

## Volume

`SpeakerOp::SetVolume` reaches the ES8311:

```text
REG_DAC_VOLUME(0x32) = DAC_VOLUME_MIN(0x5B) … DAC_VOLUME_MAX(0xB3)    // 0 → −50 dB, 100 → −6 dB
```

The power-on default stays at 60% (`DAC_VOLUME_60 = 0x97`); the percentage only slides on that −50…−6 dB segment, because the small power amp clips at full scale and the top step stays below unity. `Es8311` caches the percentage and rewrites it after `start()` or a retry, so the START table no longer overwrites it. The page sends `media.volume` on slider commit, not while dragging. What the browser hears from the device microphone has its own local `GainNode`, independent of the device speaker. `playback::Output` remembers the level the speaker accepted and `WebSystem` publishes it as `WebState.volume`, so the slider follows the device; a `volume`-only `media` message never touches `WANT_MIC`/`AudioIntent` (`control_media` unit test), and entering or switching pages sends neither a default volume nor `audio:false`.

`[measured]` The slider was once completely inert: `BoardSpeaker` did not forward `Speaker::set_volume`, so the call fell through to the trait's default `Ok(())`, the log said "accepted", and `REG_DAC_VOLUME` was never written. Forwarding it to `Codec` fixed that; `RecordingCodec` tests pin "the percentage really reaches the codec", and `Silent` still returns `Ok` so a board with no codec does not report an error.

## Browser side

- Codecs are WebCodecs: `AudioEncoder` (`opus`, 16 kHz mono, 24 kbit/s live and 48 kbit/s file) and `AudioDecoder` (48 kHz output), with no audio library; capture and playback still use `ScriptProcessorNode`, and the ring drops the oldest samples.
- The browser microphone cuts 20 ms (320-sample) packets for the encoder; `autoGainControl` is off, so a quiet room is no longer pumped up and clipped. A browser without WebCodecs disables the call on the media page and says why instead of sending μ-law.
- Files are `decodeAudioData`d and encoded into continuous 20 ms 48 kbit/s Opus packets; after a 2 s prefill they are topped up every 200 ms in `0x15` batches of at most 50 packets and a whole frame of at most 7 KiB, more than 2 s behind they flush and re-anchor first, and the state clears and UI callback fires only once the estimated playback position reaches the end; pause/seek/resume/stop send `speaker` to flush first. The progress bar shows `mm:ss / mm:ss` (`h:mm:ss` from an hour up) and previews the target time while dragging, formatted by `formatClock` from `FileStatus.sent/total × 20 ms`.
- Remote console views all sit on one `DeviceSession` per device: switching views only changes the subscribed fields (`sub` field-name list), without reopening the socket or losing the browser ring-buffer history; `MediaController` stays resident per device and forwards both `/ws` and `/ws/video` binary callbacks into `MediaSession.handleBinary` (unsubscribing on dispose), leaving the Media view only unbinds canvas/preview, and only an explicit stop, device removal, disconnect, `pagehide` or dispose sends `media:{audio:false}` and `closeVideo`.
- The browser camera is drawn into a 160×120 offscreen canvas, packed as the panel's RGB565 (high byte first), and frames go on `0x14` at the UI's 1–2 fps; the device upscales 2× nearest-neighbour. The limit is the measured TLS uplink, not the panel resolution.
- The uplink does not use JPEG (deliberately out of scope this round): `0x14` is raw RGB565, and 38,400 B per frame at 2 fps is 75 kB/s of the roughly 200 kB/s the uplink measured; JPEG would buy bandwidth the path does not yet need, at the cost of a decoder and another lane on the device.
- Device pictures are painted into a 320×240 canvas and shown 1:1 (`image-rendering: auto`).
- Outside a secure context the media page shows a yellow note that links to `/ca.der`: the firmware serves the anchor as bytes, so a browser does not need the checkout.

## The C6 product tier: the same HTTPS page

`esp32c6-devkitc-1` carries `tls` from 2026-12-14 and walks the same page path as the S3. The C6 has no PSRAM and only internal DRAM, so this tier buys its room with three things:

- **The main stack moves into `dram2_seg`**: `crates/app/linker/esp32c6-main-stack.x` puts `_stack_start`/`_stack_start_cpu0` at the top of `dram2_seg` minus 8 KiB (the ROM boot stack) and pins them with `ASSERT` at `0x4087C610`. Data, `.bss` and the main stack used to fill the `RAM` region exactly; moving the stack frees 56 KiB for the heap array in `.bss`.
- **The heap goes from 128 to 184 KiB** (`DRAM_HEAP_BYTES` and `PRODUCT_HEAP_BYTES` together).
- **TLS and socket buffers split per chip**: the S3 keeps 16 KiB records and 12/24 KiB sockets; the C6 uses 4 KiB outbound, 8 KiB inbound and plaintext, 4/6 KiB sockets and three page sockets. The riscv target gained `--cfg getrandom_backend="custom"` and `main.rs` now selects the RNG backend for `esp32c6` too.

`[measured, 2026-12-16]` C6 boot: `[HEAP] 188416 B at 0x40823470 in internal DRAM, of a 188416-byte window`, `[TLS] the page serves the certificate this part keeps`, and `153800 B of heap free before the page server mounts` after joining (the two voice rings are only registered when a mic or a speaker exists, which returns 33 KB); `_stack_end 0x4085A680` to `_stack_start 0x4087C610` gives a 139,152 B main stack (floor 57,344). `https://192.168.1.158/` returns 200 (274 B gzip, 1.33 s), `http://192.168.1.158/ca.der` returns 200 (340 B), `/api/v1/state` with `X-Device-Key` returns the whole document, `/ws` answers `hello`→`ready`, and `openssl s_client` reports `Verify return code: 0` (TLS1.3 / AES-256-GCM). **A host `https_proxy` makes `curl` report `error 35`**: that is the proxy, not the board, so device-side `curl` always takes `--noproxy '*'`.

Flashing a C6 must pass `--partition-table partitions/esp32c6-devkitc-1.csv`: without it espflash writes the default layout and the board logs ``this board's table has no `creds` partition``, so saved networks are visible but unusable.

**An unresponsive camera sensor can hang the board from the Camera page**: this board's sensor sometimes fails the boot probe (`[HW] camera absent`), and the page retries bring-up every `SENSOR_RETRY_MS` (5 s), each attempt blocking the single-threaded executor for seconds. Measured after switching to the Camera page: HTTP unanswered for over 30 s, recoverable only by reset (that was the 320×240 session). It is not caused by the JPEG change, but a longer session hits it more often.

**Audio starved by the page repaint while video runs is still a hazard**: one panel repaint can hold the executor for seconds; `MIC_SAMPLES`/`AUDIO_SAMPLES` are now both 512 ms, which rides out one 320×240 encode of about 380 ms. In the old single-socket era, with 320×240 video on, audio measured only 0.6–3.0 kB/s (9.4 kB/s at 160×120), which mixed repaint starvation with picture queueing; after the lane split and the 512 ms lane the same resolution measures 15.6 kHz (below), and a longer repaint still drops — going further means yielding the CPU during repaint.

**The 8 KiB inbound buffer is a hazard**: rustls 0.23 has no RFC 8449 `record_size_limit`, and `max_fragment_size` only limits the outbound side, so a peer can still send a 16 KiB record and break this connection. The requests and WS frames this page sends are small and the measurement did not hit it; measure again before accepting a large POST or another client.

**A new connection occasionally fails outright under video load**: `[measured, 2026-12-14]` in one of four 20 s sessions at 3 fps video plus audio, curl's new connections started returning 000 immediately (0.000 s) after about 7 s, followed by one 8 s timeout; the WS picture and audio were still flowing, and HTTP recovered after a reset. In the other three sessions every batch of 7 probes answered 200. This is the same shape as the previously recorded S3 session-level hang, and it has not been attributed to the video path or the radio side yet.

## Measured on the bench

- `[measured]` TLS 1.3 and verification: `curl --noproxy '*' -o ca.der http://<ip>/ca.der && openssl x509 -inform DER -in ca.der -out ca.pem`, then `curl --noproxy '*' --cacert ca.pem --compressed https://<ip>/` returns 200; without `--compressed` it returns `406 this build carries only gzip`. `/ca.der` returns the runtime CA DER (341 B), matching the SHA-256 the serial log prints. No certificate file lives in the checkout any more; the anchor only comes from the device.
- `[measured]` WS over TLS: 101 with a correct `Sec-WebSocket-Accept`; `hello`→`ready`, a full `state`, `sub`→`ack` with diffs only for the subscribed groups, `op page camera`→`ack` plus a page diff.
- `[measured, 2026-12-16]` Device microphone: after `media audio`, `0x11` carries 20 ms packets averaging 61 B; 491 frames over 10 s at 15,795 Hz, and a late tick catches up with at most ten packets.
- `[measured, 2026-12-14]` Device camera: entering the Camera page with `video` on gives 160×120 JPEG on `0x13`, 1.3–4.5 kB per frame at quality 40; `djpeg` and `identify` read it as 8-bit greyscale baseline before this round. With colour 4:2:2 the same size costs about 1.5–4.5 kB per frame, `identify` reads 8-bit sRGB, and a flat swatch comes back within 10 of its input RGB. With a 3 fps request and the clock on only while capturing, three independent sessions gave 18–19 frames / 16.2–16.7 s = 1.11–1.14 fps and 9.2–9.4 kB/s of audio, while every 7-probe HTTP batch answered 200 (1.9–7.4 s); no frame was dropped by the send gate and no `no descriptor completed` appeared. The earlier 320×240 at quality 60 (19,402–22,196 B/frame) managed only 0.37–1.4 fps and 0.6–3.0 kB/s of audio at the same load, and HTTP stopped answering for about 10 s after the session.
- `[measured, 2026-12-15]` Colour 4:2:2 stream (S3, 5 fps requested): 3243–4628 B per frame (mean 3763 B), `identify` reads 160×120 sRGB TrueColor; 26 frames / 16.76 s = 1.55 fps, 13.6 kB/s of audio, and HTTP answered 200 in 2.2 s after the session; no `no descriptor completed` and no frame dropped by the send gate. The first frame encoded in 37 ms (`[CAM] streaming 160x120 jpegs, first 3698 B in 37 ms`).
- `[measured, 2026-12-15, two lanes]` 320×240 colour 4:2:2 (quality 40, Menu page, static scene): 4,214–4,357 B per frame, `identify` reads 320×240 sRGB; `media video` on `/ws/video` gives 1.1–1.8 fps with 0% chroma outliers. With that video flowing, `media audio` on `/ws` measured 15.6, 15.8, 15.8 and 16.1 kHz across four runs (the old single socket managed 0.6–3.0 kB/s at the same resolution) with a longest gap of 303–714 ms; the microphone alone runs at 16.0 kHz with a 180 ms longest gap. The 512 ms `AUDIO_SAMPLES` covers one ~380 ms encode; a stall near 700 ms occasionally still loses a little, and the browser's 2 s ring absorbs it.
- `[measured, 2026-12-16]` Browser uplink: `media remote --fps 2` sends one whole 160×120 RGB565 frame (38,400 B payload, 38,419 B on the wire) per beat; 10-16 frames over 5-8 s at 2.00 fps, and the lane is still open afterwards on 5 runs in a row. A Node WebSocket client (undici, the same TLS 1.3 path as a browser) reproduced it first: three pictures, each logged as `[WS] the browser's 38400 B picture reached the lane`, and the session stayed up for 7.4 s. Frames whose header does not match the geometry are dropped rather than blitted.
- `[measured, 2026-12-16]` File playback on `0x15` batches (≤10 packets/message): the Node probe consumed all 50 packets as 8,000 samples; the browser 6 s WAV prefilled 1 s and topped up every 200 ms, progress went 3→30%, the `speaker` sample count rose at 15.3–15.7 kHz to 112,320 and then plateaued, no panic (that round's shared-lane model).
- `[measured, 2026-12-15]` Device speaker volume: with `media.volume` at 100/0/100 in turn, the DEBUG serial log shows `[WS] speaker volume 100%` / `0%` / `100%` (no `volume refused`).
- `[measured]` Volume and browser voice channels: the serial log shows the volume write, and while playing the microphone RMS rises from ≈ 80 to ≈ 250 for exactly the length of the stream.
- `[measured, μ-law era]` **Uplink pitch**: a Mac speaker playing 440 Hz came back at a 438 Hz peak (Goertzel, 1.6 s window). The Opus round did not re-measure pitch, only rate and level.
- `[measured, plain HTTP tier]` C6 (no `tls` at the time): `/` 200, `/ws` 101, `hello`→`ready`, `media` accepted; no microphone or camera, so zero media frames, and 2 s of `0x12` frames neither crashed nor spammed the log.
- `[measured at 8 kHz]` Rates: with the microphone alone, 162 frames over 6.84 s = 7.8 kB/s (close to the 8 kB/s ceiling of the time); with the Camera page drawing and video streaming, the microphone fell to ≈ 4.3 kB/s and video to ≈ 2 fps. The session holds; what is lost is captured samples overflowing the 192 ms lane (as it stood then) while the WS task gets no time on this board.
- `[measured]` Opening the Camera page no longer tears the media session down, which is what the write-loop fix above buys.
- **Both directions are 16 kHz Opus** (2026-12-16): the browser decodes to 48 kHz for `AudioContext`, and the device's master mixer interpolates 48 kHz/16 kHz = 3 with integers. `playback::start` puts a cue into one of the 4 one-shot source slots and the mixer adds it sample by sample with saturation to every stream instead of cutting the browser voice; a cue that plays alone still reports `Finished` as one source. Each control session has independent live/file channels, and `{"t":"speaker"}` flushes only the sender session's file channel.

### Do not judge pitch through the device's own speaker

While the device plays, the microphone sees the AEC residual: distortion left by echo cancellation plus a fixed ≈ 3.78 kHz spur on this board (alternating samples, which reads as a 220 Hz envelope). A Goertzel over that window reports 220 Hz for a 440 Hz stream, or 880 Hz for the 1760 Hz cue — **which does not mean the speaker is an octave low**. Use an external reference (a Mac playing a sine, captured by the device microphone) or the ear.

## One handshake costs 1.2 s: SHA-384 runs at 82 ms per 3 KiB on this core

`[measured, S3 2026-12-16]` The symptom: `media audio --secs 8` at 13,732–13,825 Hz with a single 1,222–1,305 ms dropout, position varying, and exactly one TLS handshake inside the dropout window; 32 s idle still logs four handshakes (6.0–9.3 s apart); on the host one handshake takes 1.48–2.98 s.

The hypotheses were measured in order; the first two were falsified:

| Hypothesis | Change | Result |
| --- | --- | --- |
| the leaf signature is the cost | Ed25519 leaf (CA stays P-256) | host handshake 1.43–1.77 s, unchanged — falsified; browsers and ECDSA-only clients also fail outright with `NoSignatureSchemesInCommon`, so the leaf went back to P-256 |
| the curve is the cost | keep X25519 only | warm single handshake 963 → 167 ms; still ~600 ms once resumed — not all of it |
| the suite hash | keep `*_SHA256` only | the main term, see below |

`[measured]` CCOUNT inside the device splits one handshake into two `process_tls_records` passes: ClientHello **142 M cycles (593 ms)**, client Finished 35 M (145 ms), and even an 8-byte close_notify costs 21 M (90 ms) — the magnitude does not follow the data size. Every primitive is far cheaper: X25519 `complete()` 20 ms, P-256 62 ms, P-384 253 ms; Ed25519 sign 33 ms; AES-256-GCM seal/open of 1.6 KiB 2–3 ms each; `getrandom` 96 B under 1 ms.

`[measured]` Hash throughput on the same core: SHA-256 3 KiB **1 ms**, SHA-384 3 KiB **82 ms** (two rounds, both 82), about 6,400 cycles per byte. `rustls-rustcrypto` lists the `*_SHA384` suites first, so Node/OpenSSL lands on `TLS_AES_256_GCM_SHA384`; a handshake hashes several KiB of transcript and HKDF through SHA-384, and that is the whole bill.

The fix is four places: three in `tls.rs::config`, one in `LinkWatch`:

- `provider.cipher_suites` keeps only `TLS13_AES_128_GCM_SHA256` and `TLS13_CHACHA20_POLY1305_SHA256` (RFC 8446 requires every client to implement AES-128-GCM).
- `provider.kx_groups` keeps only X25519: Node picks P-384 by default and its `complete()` costs 253 ms; with only X25519 offered it takes a HelloRetryRequest, still cheaper than P-384.
- TLS 1.3 resumption is on: a stateful `session_storage` of 64 slots (`iot_core::web::session::Sessions`) plus `send_tls13_tickets = 6`. Six tickets is how many sockets a browser opens to one origin at once; the slots must hold the current load's six connections, the six fresh tickets each of them issues, and the previous load's connections still tearing down — at 16 slots concurrent resumes evict each other (measured 3/6 resumed with six in parallel), at 64 slots 6/6.
- The `ServerConfig` is built as soon as the address arrives (`LinkWatch::note_address` calls `secure()`): the P-256 leaf key and its CA signature cost 363 ms, and without the warm-up that lands on the first page load after boot (first connection 1.04 s → 0.43 s).

`[measured, final build: device [TLS] pass probe plus host tls.connect]` (P-256 leaf):

| Case | Before | Final |
| --- | --- | --- |
| fresh handshake (host `tls.connect`) | 1.42–2.98 s | 248–382 ms |
| resumed handshake (same client reconnects) | — (tickets were off) | 88–111 ms |
| ClientHello pass on the device | 142 M cycles / 593 ms | 196–203 ms (129 ms with the Ed25519 leaf) |
| client Finished pass on the device | 35 M / 145 ms | 11 ms |
| the page's six parallel sockets resuming | — | 6/6 reused |

`[measured]` Audio windows (final build, `media audio --secs 8–9`): idle 15,893–16,132 Hz / 88–89 ms; one fresh handshake mid-stream 15,905–15,971 Hz / 285–397 ms; one resumed handshake 16,117–16,154 Hz / 152–215 ms; a simulated page load (one fresh plus six parallel resumed) 15,635 Hz / 324 ms; a reconnect every 1.4 s 16,077 Hz / 252 ms (9.5–11.5 kHz / 619–770 ms before). In the same round `media video --fps 2` measured 1.82 fps, `media remote --fps 2` 2.00 fps, and `media tone` 1.02x after a reset. A fresh handshake's P-256 signature is about 200 ms, inside the 512 ms capture lane; among a dozen or so P-256 leaf runs one 1,450 ms gap appeared whose device handshake was only 367 ms, and it is unattributed.

## Same-socket head-of-line closure (2026-12-16)

`[measured, final S3 + C6 build, changes uncommitted]` Four fixes share one control socket: audio before the state diff, `diff` paced at 100 ms, one contiguous write per WebSocket message (one TLS record), and the Media page subscribing to `roles,backed,audio,playback` only (full `state` remains complete; that local subscription was removed on 2026-12-17, see below). `DeviceStream.subscribe` remembers the subscription and resends it after `hello` on every reconnect; leaving the Media page restores all fields. `frame_in_place`, `fields_mask`, and subscription/reconnect have unit tests. Both S3 and C6 were rebuilt and flashed and boot with no panic or TLS session errors: S3 `[STACK] core 1 peak 2908 B of 8192 B` with 6,178,724 B heap before the page server; C6 has 151,016 B heap before the page server.

Readings from the same round (the link was jittery: 40-packet ping max RTT 117 ms, an earlier run had 105–220 ms slow replies):

- `media audio --secs 8` three runs: 15,392 / 15,680 / 16,028 Hz with longest gaps 364 / 379 / 344 ms (under the 512 ms lane); one further run after a failed tone read 2,105 ms and exited non-zero.
- `media video --fps 2` 1.66–2.14 fps; `media page` 3.45–3.53 fps; `media remote --fps 2` 20 frames / 10.01 s = 2.00 fps, 750 KiB up, lane still open.
- `media tone` after reset 0.80–1.00x: 1.00x (16,069 Hz) on a quiet link; low readings during jitter are the speaker ring running dry while the host sends on a 20 ms cadence across a WiFi stall. The user confirmed audio and picture normal in the browser.

## Page lifecycle, device-owned volume and state delivery (2026-12-17)

`[measured, final S3 + C6 build, changes uncommitted]` S3 and C6 were rebuilt and reflashed with their own partition tables; both boot without a panic: S3 has 6,178,720 B heap before the page server and core 1 stack peak 2,908 B of 8,192 B; C6 logs `[PLAY] no speaker wired`, has 151,012 B heap before the page server, and `/api/v1/state` reports `volume=0` with playback absent from `backed`.

- Browser (headless Chrome opening the console with a wrapper recording `WebSocket.send`): booting and switching between Media and System sends only `hello`, with no `media`/`sub`/`speaker` commands, so entering Media no longer resets the volume or sends `audio:false`. Playing a 6.0 s WAV shows `0:01 / 0:06`; switching to System for 1.8 s and back shows `0:04 / 0:06`, so playback continues; 8 `diff` messages (`health`, `motion`) arrived meanwhile. Stop sends only `{"t":"speaker"}` to flush and the clock returns to `0:00 / 0:06`.
- Node WSS `/ws` (S3): a volume-only `volume=43` produced `{"volume":43}` after 111 ms with no `audio` in the diff; a reconnect's full `state` still carried the level the device last accepted, confirming volume is device-owned. With the microphone on, 25 `0x11` frames arrived in one 0.5 s window and 11 in the next; a volume-only `volume=47` sent in between produced its diff after 74 ms, merged with `level` in the same frame. While `0x15` file batches streamed, `volume=52` produced its diff after 63 ms and the per-second `health` diffs still arrived. The link was still jittery in this run; single-shot latencies are not a stable baseline.
- Audibility and timbre still need a human ear, as noted below.

## Unverified and known limits

- `[alleged]` `getUserMedia`, `AudioWorklet` and the self-signed warning path in a browser on `https://vanling.local`; every device check this round came from curl and a Node client, so the browser side needs one human click-through.
- `[alleged]` macOS resolving `vanling.local`: `dns-sd`/`ping` return nothing and `dig @224.0.0.251` times out. The mDNS packets have unit tests, but "the resolver accepts it" has no evidence; without it only the IP from the certificate SAN works, and the browser warns.
- `[alleged]` The real colour of the browser camera on the device panel (eyes): the whole frame is accepted on `/ws/video` and the lane stays open, and `blit_rgb565` has unit tests, but "the red/blue split looks right on the glass" needs a human.
- `[alleged]` Audibility and timbre of the speaker (ears): RMS and duration only prove sound was produced on schedule, not that it sounds right.
- The mDNS responder **does not probe or resolve conflicts**, and answers nothing beyond A/NSEC; behaviour when `vanling.local` already exists on the link is undefined.
- No IPv6, TLS 1.2 or client certificates; the TLS 1.3 suites are only AES-128-GCM-SHA256 and ChaCha20-Poly1305-SHA256, and the only key exchange is X25519 (see above).
- The firmware only carries the gzipped SPA; throughput still needs `curl --compressed`.

## Reproduction

```sh
# Browser: fetch the anchor from the device, then visit the name or the address
curl --noproxy '*' -o ca.der http://192.168.1.136/ca.der
open ca.der                                    # macOS Keychain: System → Always Trust
open https://vanling.local

# TLS, static content and the anchor
curl --noproxy '*' --cacert ca.der --compressed \
  -o /dev/null -w '%{http_code}\n' https://vanling.local/
curl --noproxy '*' --cacert ca.der \
  https://192.168.1.136/ca.der | cmp - ca.der

# C6: iot:flash passes --monitor, and espflash exits with
# "Failed to initialize input reader" in a non-interactive shell, so call it directly
cd apps/iot && espflash flash --chip esp32c6 --flash-size 8mb \
  --partition-table partitions/esp32c6-devkitc-1.csv -a hard-reset \
  --port "$IOT_PORT" target/riscv32imac-unknown-none-elf/release/vanling
```

Probing WS and media needs nothing more than Node 24's `tls.connect` with hand-written frames (the system Python 3.9 ships LibreSSL, which has no TLS 1.3). The device `key` is per device and survives reboots (the S3 and C6 differ); the serial log prints `[WEB] device key`.
