+++
title = "HTTPS, WebSocket and Live Media Record"
weight = 68
sort_by = "weight"
[extra]
source_file_hash = "662ea2980c0caf453200d646b0f6e48d56e21f1a"
translated_at = "2026-12-15T06:17:14Z"
+++

<!-- doc-audience: ai -->

# HTTPS, WebSocket and live media record

The console now carries the page, the device state and two-way audio/video: TLS on 443, a WebSocket on `/ws`, and four binary media lanes on the same socket. **AI-produced, not reviewed by a human**; see [the parent note](@/records/_index.en.md).

Every claim is tagged: **`[test]`** has a unit test, **`[measured]`** has a hardware measurement with a reproduction, **`[alleged]`** is not reproduced here.

## Why it has to be `https://vanling.local`

`getUserMedia` only exists in a **secure context**. `http://192.168.x.x` is not one, `http://localhost` is, but the device is not on localhost; the page therefore has to be served over HTTPS — upgrading only the WebSocket to `wss` is not enough.

HTTPS fixes the scheme; the browser still checks that **the URL's host matches the certificate SAN**. The station's address comes from DHCP and cannot be baked in at build time; the leaf lists **the current address** on every boot and always keeps `vanling.local`, and the firmware runs an mDNS responder that answers `vanling.local A`. Both `https://<ip>` and `https://vanling.local` open the page directly.

- The setup access point stays plain HTTP (`http://192.168.4.1`): it only hands over credentials, needs no media, and has no secure-context problem.
- Without the anchor the page is the equivalent of self-signed and gets a one-time warning; installing the anchor removes it and keeps the page a secure context. The anchor downloads from `http://<ip>/ca.der`, the only request on port 80 that returns a body.
- Warning text and click paths on phones and desktops were not recorded per browser. `[alleged]`

## Certificates and keys

The device signs for itself: on the first boot that finds no CA scalar in the `creds` record it makes a P-256 CA and stores the 32-byte scalar in `creds` v4; the leaf key is generated per boot and never persisted. Both are signed on the part with `p256` and ECDSA-SHA256. The `apps/iot/crates/app/certs/` directory and every `include_bytes!` are gone.

- The CA and leaf are valid from 2026-01-01 to 2036-01-01. The server signs and does not validate its own chain; the `TimeProvider` is fixed at 2026-01-01 and TLS 1.3 tickets are off, so the fixed clock cannot make ticket ages meaningless.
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
- Port 80 does two things: `GET /ca.der` returns the plaintext DER, everything else is a 301 to `https://<host><path>`. The `Host` header wins; without one it falls back to the current IPv4. The setup access point stays plain HTTP and gets no such listener.
- The S3's `PRODUCT_HEAP_BYTES` went from 512 KiB to 6 MiB (the other 2 MiB of PSRAM stay for media); sixteen busy sockets cost about 1.4 MiB.
- **The drain budget after an answer must outlast one retransmission.** TCP only promises an ordered byte stream, while a TLS record has to arrive whole before anything decrypts, so one lost segment of a 16 KiB record leaves the peer with zero plaintext until it is filled in. smoltcp's RTO starts at 1 s and doubles, and `settle` used to `abort` after 1 s, exactly before the retransmission: `[measured]` the 16,845 B CSS answer took 38 ms to write, `send_queue` then sat still at 5,633 B, the budget expired, the socket was reset, and the client received 0 bytes 15 s later. It is 10 s now, and the leftover count goes to the debug log.
- The station's 24 KiB TX buffer is only the **application-side** ceiling; how many frames can be pushed at the radio in one go is set by `esp-radio`'s `TX_QUEUE` and the driver's internal heap. This board gives the radio 48 KiB of internal heap (15.5 KiB `dram_seg` plus 32 KiB of reclaimed dcache), and six dynamic RX buffers still leave 14.3 KiB (`driver heap 14300 B of 48640 B left after init`). `TX_QUEUE` stays at 4: rc.0's `WIFI_TX_RETRY` (on by default, pinned in `.cargo/config.toml`) keeps a rejected frame queued for the next poll instead of letting it vanish after submission the way beta.1 did. `MAX_BURST_SIZE` went from 3 to 4, the four dynamic RX buffers: it only changes how much the downlink advertises at once, costs no extra heap and leaves the TX queue alone. `[measured, beta.1 era]` about 11 KiB of the CSS's 12-frame burst was acknowledged and the rest came from retransmission, so the bottleneck is loss, not "the burst is too big".
- `[measured, 2026-12-13]` With the drain budget fixed the same CSS arrives whole on the S3 in 6.7–11 s (it was 0 bytes and a reset before) and the 190 KB JS in 31 s (about 6 kB/s), while that link showed 0% ICMP loss but 24–738 ms of RTT. **The same asset takes 0.125 s on the C6** (the 190 KB JS takes 0.83 s, about 230 kB/s); both boards sit on the same access point, channel 11, RSSI −52…−61, so what is left on the S3 is that board's radio, not this write or close path.
- `[measured, 2026-12-14]` The **rc.0 + `codegen-units = 16` product image** took this path all the way: a 1.42 s handshake (P-256 via `rustls-rustcrypto`, half of the whole request on an S3), then the 190,004 B (gzip) JS in 2.57 s total — about 160 kB/s once the handshake is subtracted. The next request on the same connection (a 16,845 B CSS) took 78 ms, about 216 kB/s. The written-out, decompressed file is 631,704 B and byte-identical to `apps/iot-ui/dist`, so TLS, gzip and chunking all held. From the same boot: `/` is 200 (**with `Accept-Encoding: gzip`; without it, 406**, because the firmware carries only the gzip copy), `/ca.der` is 200 and 341 B, and port 80 answers 301 to `https://192.168.1.136/`. At the time of that measurement the C6 tier had no `tls` (`esp32c6-devkitc-1` carried `wifi` only), so it served plain HTTP on 80: `/` was 200 (the gzip-only copy again), `/ca.der` was not a route there and fell back to the SPA (page up 1.2 s after boot, address 5.7 s in). It now carries `tls`; see the C6 section below.

## The WebSocket session

The handshake is done in `ws.rs`: `Sec-WebSocket-Accept = base64(SHA-1(key + GUID))`. `sha1` is the only hash dependency added for it; base64 is about twenty hand-written lines, avoiding another crate. The client's first text frame must be `{"t":"hello","key":"<this boot's key>"}` within five seconds or the socket gets `1008`; on success the server answers `{"t":"ready"}`.

Server messages:

| message | meaning |
| --- | --- |
| `state` | the whole state, twelve top-level groups: page/link/roles/backed/lights/backlight/glow/audio/playback/muted/dropped/health |
| `diff` | only changed, subscribed groups; an empty diff is not sent |
| `sub` | `{"t":"sub","fields":"link,health"}` selects fields, comma or space separated; unknown names are ignored and an empty set returns `err` |
| `op` | reuses the HTTP action dispatch: `{"t":"op","op":"light",...}` |
| `media` | `{"t":"media","audio":bool,"video":bool,"remote":bool,"fps":1..10,"volume":0..100}` |
| `ack` / `err` | echo the client's `id` when present |

- State is compared every 25 ms and sent only when it changed. Both the first `state` and every `sub` resend the whole document, so a client never merges a diff into a stale cache.
- The session is not bounded by `ANSWER_BUDGET` (30 s): that budget covers HTTP writes and the scan stream; a long-lived socket is bounded by write timeouts and socket errors.
- Every way a session ends calls `media::want(0)` so the board stops packing frames nobody reads; a detached UI also stops its microphone and camera and resets its toggles.
- The frame parser rejects fragmentation, unmasked frames and oversized frames; `ping` is echoed as `pong`; a normal close answers `1000`.
- **The write loop counts progress rather than attempts**: a ~20 KiB camera frame needs two TLS records, and before each encrypt rustls hands over whatever the peer already sent (`ReadTraffic`), which is progress too. An earlier fixed budget of four retries declared `Busy` and killed the session as soon as video started (`[TLS] the write stayed blocked ... state read` on the serial log). Reading bytes and producing records now both reset the counter; only eight turns with nothing moved close the connection. A single frame that does not drain within `WRITE_BUDGET` (2 s) counts as a peer that stopped reading and closes the session, because otherwise the HTTP server sharing that task hangs with it. `[measured]` the same scenario no longer drops the session after the fix.

## The state document

`/api/v1/state` and the WS `state`/`diff` messages carry the same `WebState`. On 2026-12-14 it gained three groups: `input` (`down`/`x`/`y`, screen coordinates), `motion` (three axes of mG in `accel`, three axes in 0.1 °/s in `gyro`, plus `valid`) and `level` (A-weighted microphone RMS, in LSB). Each group has its own `FIELD_*` mask and takes part in the diff; on a board with no motion part `motion` is all zero and `valid=false`.

## Media frames

Four binary lanes share the socket; the first byte names the lane:

| lane | direction | payload |
| --- | --- | --- |
| `0x11` | device → browser | 16 kHz μ-law; one frame per 25 ms tick carrying whatever the lane gathered (about 400 B, ≈ 16 kB/s) |
| `0x12` | browser → device | 16 kHz μ-law; the microphone follows its audio callback, files go out every 50 ms, both on the same lane |
| `0x13` | device → browser | `[0x13,w_hi,w_lo,h_hi,h_lo,jpeg]`, `w=160`, `h=120`, baseline colour JPEG (4:2:2, quality 40, 16 KiB per-frame ceiling) |
| `0x14` | browser → device | `[0x14,w,h,packed]`, `w=80`, `h=60`, 4 bits per pixel, high nibble first |

Trade-offs:

- **The device sends 160×120 colour JPEG** (4:2:2, quality 40, 16 KiB per-frame ceiling): chroma is sampled 2:1 horizontally, one chroma block beside two luminance blocks, which brings colour back for roughly a tenth more bytes; 1.3–4.5 kB measured per frame, and `CAMERA_MIN_MS` keeps the stream no faster than one frame per 500 ms (a capture including wake, full readout and encode costs 160–260 ms, with the clock on only while capturing). The page's 10 fps request is clamped to that same 500 ms by `camera_ms()`. Encoding goes into a heap buffer, so the main stack never carries it; while streaming, the local panel does not show the feed (with `WANT_VIDEO && !WANT_REMOTE` it only captures and encodes), and only the browser's own camera (`WANT_REMOTE`) paints every frame. The browser still sends 80×60 at 4 bits and 5/10 fps, ≈ 24 kB/s; audio is 16 KB/s.
- The device microphone already runs at 16 kHz and the wire no longer decimates; `AUDIO_SAMPLES` (128 ms) is only the per-call ceiling.
- Video is newest-frame-first: `Frame` uses an odd/even `seq` to detect tearing, so a slow reader never gets half a picture; a lane more than a buffer behind drops the oldest and counts `dropped`.
- **A video frame never takes the microphone's slot**: each tick sends the mic first, then looks at the send queue — the picture goes out only if the queue is within `SEND_QUEUE_LIMIT` (12 KiB, half the TX buffer) and the room left holds the whole frame plus 64 B of record overhead; otherwise that frame is dropped and `delivered()` lets the capture move on. The queue is read before the tick's mic write, or the mic alone would make it look busy and cost the session every picture. Dropping one frame loses one picture; it never closes the session and never puts HTTP or audio behind it.
- **The device camera is decided by the media lane, not by the current page.** `ScreenRenderer` treats `media::WANT_VIDEO | WANT_REMOTE` as "the camera owns the picture", so turning on video or the browser camera upstream produces frames from any page; when the stream ends (`want(0)`) it forces a repaint of the user's page, putting the camera picture away. The old rule read the current page, which forced a jump to the Camera page and left the last camera frame on screen after leaving it.
- **A parked frame loop is pulled up by `MediaWake`**: after a `media` message the WS task calls `wake_render()`, which fires a `Signal`; the coordinator's `select5` then runs `RenderSet::wake()` on that tick. Without it a still page leaves the renderers `Idle`, and the first frame waits for the next page interaction.
- Call capture is not page-bound: when `media::wanted() & WANT_MIC`, `DemandSystem` forces the AUDIO claim to `Continuous`; otherwise the page's demand would stop capture.
- **Sending follows the 25 ms loop tick instead of a fixed 50 ms period**: a repaint holds the executor for 0.7–0.8 s out of every 2 s (measured), and a fixed timer only makes up the frame it wakes on, so the lane dropped the rest and the wire fell below 16 kB/s (5.9 kB/s measured at 8 kHz). Sending everything the lane gathered each tick lets `MIC_SAMPLES` (192 ms) and `SPEAKER_BYTES` (128 ms) absorb the late ticks.
- For the speaker, `Live` expands μ-law to 48 kHz by interpolating between adjacent 16 kHz samples and clamps to ±23,000 LSB for the small power amp's headroom; it exits after three seconds without bytes, returning the speaker to page cues. On underrun it holds the last sample instead of writing 0: the samples are contiguous, so a jump to 0 is an audible click.

## Sixteen socket futures blow the main stack

`[measured, S3 2026-12-15]` The page server joined 16 `serve_socket` futures straight into the caller's frame: inside the tick that opens the camera stream that frame measured **125,344 B** against a 68 KiB main stack, so the board reset or wedged (no serial line at all, the whole network gone — it reads as a dead board). Boxing each lane into a `[Pin<Box<dyn Future + '_>>; N]` before `join_array` brought the same path down to **14,744 B** (`begin_connect` from 130,784 B to 16,736 B), with `[DISPLAY] stack peak 22416 B of 78720 B`.

The guard adds no state: `hold` calls `note_stack_high_water()` every round, so the network frame joins the same high-water statistic, and going back to the old shape shows up as a six-digit peak in the log.

## The microphone does not record by default

The browser media page starts with `talking` at `false`, and the `media` it sends on mount is `audio:false` — the device microphone is not recording by default from the UI (the device's own Audio page still answers to its own buttons). `WANT_MIC` only gates the push; switching it off sends `AudioIntent::Stop` over WS so the device page stops claiming "recording". A dropped socket runs `stopMicrophone` on the browser side too, so nothing keeps pushing into a lane nobody reads.

## Media self-check (`iot-tool media`)

Defects that used to need ears and eyes now come from a host-side command that prints numbers and fails with a non-zero exit code:

```sh
moon run iot:tool -- media audio --host 192.168.1.136 --key <key> --ca <ca.pem> --secs 4
moon run iot:tool -- media video  ...   # a frame at all; geometry, luma, colour, block seam, colour-over-brightness
moon run iot:tool -- media page   ...   # switch to Menu first, then require frames while state is not the Camera page
```

- It drives `openssl s_client -quiet` with hand-written WS frames, adding no third-party WS dependency; `zune-jpeg` decodes the `0x13` frame independently, so the encoder cannot vouch for itself.
- Audio: the steady rate runs from the first frame to the last, so a slow startup tick is not a slow stream; an inter-frame gap above 192 ms (the lane length) means dropped samples; mean level is reported, not thresholded.
- Video: `160×120`, plus `colour-over-brightness` (the share of neighbouring pixels whose chroma steps while their brightness barely moves) under 4%; mean `colour` and the block seam are printed only — they misjudge a dark scene, while the byte-swapped frames read 9.5–13.7% colour-over-brightness (good frames 0.0%). `page` also reads `"page":{"name":...}` from state and fails if it is still `camera`, because that would not prove decoupling.
- The port is probed with `TcpStream::connect_timeout` first: `s_client` has no connect timeout, and a resetting board used to hang the old implementation.

`[measured, S3 2026-12-15]` `media audio` across several runs: 15.7–16.0 kHz, longest gap 68–139 ms; `media video` on the Menu page: 1.8–2.2 fps, `160×120`, 0% chroma outliers; `media page` switched to Menu first and got 2 frames with `page menu`. C6 has no camera and no microphone, so both checks exit non-zero, which is the correct verdict.

`[measured, S3 2026-12-15]` **standing on the Camera page costs microphone samples**: every preview frame captures and repaints the whole glass, starving the capture lane for 207–562 ms (anything past the 192 ms lane length is dropped). The same board on the Menu page runs the same command at 65–90 ms with no drops. So run `media page` before `media audio`; that is not a loosened verdict but what that path actually measures (see the hazard above for the cost while video streams).

## Volume

`SpeakerOp::SetVolume` reaches the ES8311:

```text
REG_DAC_VOLUME(0x32) = DAC_VOLUME_MIN(0x5B) … DAC_VOLUME_MAX(0xB3)    // 0 → −50 dB, 100 → −6 dB
```

The power-on default stays at 60% (`DAC_VOLUME_60 = 0x97`); the percentage only slides on that −50…−6 dB segment, because the small power amp clips at full scale and the top step stays below unity. `Es8311` caches the percentage and rewrites it after `start()` or a retry, so the START table no longer overwrites it. The page sends `media.volume` on slider commit, not while dragging. What the browser hears from the device microphone has its own local `GainNode`, independent of the device speaker.

`[measured]` The slider was once completely inert: `BoardSpeaker` did not forward `Speaker::set_volume`, so the call fell through to the trait's default `Ok(())`, the log said "accepted", and `REG_DAC_VOLUME` was never written. Forwarding it to `Codec` fixed that; `RecordingCodec` tests pin "the percentage really reaches the codec", and `Silent` still returns `Ok` so a board with no codec does not report an error.

## Browser side

- `MediaSession` uses `AudioContext` + `ScriptProcessorNode` and no audio library; μ-law codecs are hand-written, the ring drops the oldest samples, and playback interpolates with a fractional step at `context.sampleRate` (44.1 kHz is no longer slowed by a rounded ÷3).
- The browser microphone passes a 7 kHz low-pass and then decimates by a fractional step at the real rate, keeping its phase across callbacks; `autoGainControl` is off, so a quiet room is no longer pumped up and clipped.
- Files are `decodeAudioData`d, resampled with `OfflineAudioContext(1, n, 16000)`, and sent on `0x12` every 50 ms as 800-byte frames; the timer stops itself and calls the UI when the file ends.
- The browser camera is drawn into an 80×60 offscreen canvas, the top four bits of luma are packed, and frames go on `0x14` at the UI's 5/10 fps.
- Device pictures are painted into a canvas; the browser scales them with `image-rendering: pixelated`.
- Outside a secure context the media page shows a yellow note that links to `/ca.der`: the firmware serves the anchor as bytes, so a browser does not need the checkout.

## The C6 product tier: the same HTTPS page

`esp32c6-devkitc-1` carries `tls` from 2026-12-14 and walks the same page path as the S3. The C6 has no PSRAM and only internal DRAM, so this tier buys its room with three things:

- **The main stack moves into `dram2_seg`**: `crates/app/linker/esp32c6-main-stack.x` puts `_stack_start`/`_stack_start_cpu0` at the top of `dram2_seg` minus 8 KiB (the ROM boot stack) and pins them with `ASSERT` at `0x4087C610`. Data, `.bss` and the main stack used to fill the `RAM` region exactly; moving the stack frees 56 KiB for the heap array in `.bss`.
- **The heap goes from 128 to 184 KiB** (`DRAM_HEAP_BYTES` and `PRODUCT_HEAP_BYTES` together).
- **TLS and socket buffers split per chip**: the S3 keeps 16 KiB records and 12/24 KiB sockets; the C6 uses 4 KiB outbound, 8 KiB inbound and plaintext, 4/6 KiB sockets and three page sockets. The riscv target gained `--cfg getrandom_backend="custom"` and `main.rs` now selects the RNG backend for `esp32c6` too.

`[measured, 2026-12-14]` C6 boot: `[HEAP] 188416 B at 0x40823470 in internal DRAM, of a 188416-byte window`, `[TLS] the page serves the certificate this part keeps`, and `153808 B of heap free before the page server mounts` after joining; `_stack_end 0x4085A680` to `_stack_start 0x4087C610` gives a 139,152 B main stack (floor 57,344). This image's app partition is `2,414,080/6,291,456 B` (38.37%). `https://192.168.1.158/` returns 200 (274 B, needs `--compressed`), `http://192.168.1.158/ca.der` returns 200 (340 B), `/api/v1/state` with `X-Device-Key` returns the whole document, and `/ws` answers `hello`→`ready`.

Flashing a C6 must pass `--partition-table partitions/esp32c6-devkitc-1.csv`: without it espflash writes the default layout and the board logs ``this board's table has no `creds` partition``, so saved networks are visible but unusable.

**An unresponsive camera sensor can hang the board from the Camera page**: this board's sensor sometimes fails the boot probe (`[HW] camera absent`), and the page retries bring-up every `SENSOR_RETRY_MS` (5 s), each attempt blocking the single-threaded executor for seconds. Measured after switching to the Camera page: HTTP unanswered for over 30 s, recoverable only by reset (that was the 320×240 session). It is not caused by the JPEG change, but a longer session hits it more often.

**Audio starved by the page repaint while video runs is a hazard**: one panel repaint can hold the executor for seconds, `MIC_SAMPLES` holds only 192 ms, and the lane drops what overflows; with 320×240 video on, audio measured only 0.6–3.0 kB/s. At 160×120 with a 3 fps request, audio measured 9.4 kB/s while video was flowing, still short of 16 kB/s; going higher means a larger lane or yielding the CPU during repaint, and either starts with measuring the main-stack headroom.

**The 8 KiB inbound buffer is a hazard**: rustls 0.23 has no RFC 8449 `record_size_limit`, and `max_fragment_size` only limits the outbound side, so a peer can still send a 16 KiB record and break this connection. The requests and WS frames this page sends are small and the measurement did not hit it; measure again before accepting a large POST or another client.

**A new connection occasionally fails outright under video load**: `[measured, 2026-12-14]` in one of four 20 s sessions at 3 fps video plus audio, curl's new connections started returning 000 immediately (0.000 s) after about 7 s, followed by one 8 s timeout; the WS picture and audio were still flowing, and HTTP recovered after a reset. In the other three sessions every batch of 7 probes answered 200. This is the same shape as the previously recorded S3 session-level hang, and it has not been attributed to the video path or the radio side yet.

## Measured on the bench

- `[measured]` TLS 1.3 and verification: `curl --noproxy '*' -o ca.der http://<ip>/ca.der && openssl x509 -inform DER -in ca.der -out ca.pem`, then `curl --noproxy '*' --cacert ca.pem --compressed https://<ip>/` returns 200; without `--compressed` it returns `406 this build carries only gzip`. `/ca.der` returns the runtime CA DER (341 B), matching the SHA-256 the serial log prints. No certificate file lives in the checkout any more; the anchor only comes from the device.
- `[measured]` WS over TLS: 101 with a correct `Sec-WebSocket-Accept`; `hello`→`ready`, a full `state`, `sub`→`ack` with diffs only for the subscribed groups, `op page camera`→`ack` plus a page diff.
- `[measured at 8 kHz]` Device microphone: after `media audio`, `0x11` held ≈ 8 kB/s and a late tick flushed what it gathered (120–1024 B in one frame). Expect twice the bytes at 16 kHz.
- `[measured, 2026-12-14]` Device camera: entering the Camera page with `video` on gives 160×120 JPEG on `0x13`, 1.3–4.5 kB per frame at quality 40; `djpeg` and `identify` read it as 8-bit greyscale baseline before this round. With colour 4:2:2 the same size costs about 1.5–4.5 kB per frame, `identify` reads 8-bit sRGB, and a flat swatch comes back within 10 of its input RGB. With a 3 fps request and the clock on only while capturing, three independent sessions gave 18–19 frames / 16.2–16.7 s = 1.11–1.14 fps and 9.2–9.4 kB/s of audio, while every 7-probe HTTP batch answered 200 (1.9–7.4 s); no frame was dropped by the send gate and no `no descriptor completed` appeared. The earlier 320×240 at quality 60 (19,402–22,196 B/frame) managed only 0.37–1.4 fps and 0.6–3.0 kB/s of audio at the same load, and HTTP stopped answering for about 10 s after the session.
- `[measured, 2026-12-15]` Colour 4:2:2 stream (S3, 5 fps requested): 3243–4628 B per frame (mean 3763 B), `identify` reads 160×120 sRGB TrueColor; 26 frames / 16.76 s = 1.55 fps, 13.6 kB/s of audio, and HTTP answered 200 in 2.2 s after the session; no `no descriptor completed` and no frame dropped by the send gate. The first frame encoded in 37 ms (`[CAM] streaming 160x120 jpegs, first 3698 B in 37 ms`).
- `[measured, 2026-12-15]` Device speaker volume: with `media.volume` at 100/0/100 in turn, the DEBUG serial log shows `[WS] speaker volume 100%` / `0%` / `100%` (no `volume refused`), and the same session logs `[WS] the browser's voice took the speaker`; that `Live` no longer truncates an 800 B frame is pinned by `a_whole_800_byte_wire_frame_is_taken_before_the_next_feed`.
- `[measured]` Volume and `Live`: the serial log shows the write and the browser taking the speaker; the microphone RMS rises from ≈ 80 to ≈ 250 for exactly the length of the stream.
- `[measured]` **Uplink pitch**: a Mac speaker playing 440 Hz comes back at a 438 Hz peak (Goertzel, 1.6 s window). μ-law coding does not shift pitch.
- `[measured, plain HTTP tier]` C6 (no `tls` at the time): `/` 200, `/ws` 101, `hello`→`ready`, `media` accepted; no microphone or camera, so zero media frames, and 2 s of `0x12` frames neither crashed nor spammed the log.
- `[measured at 8 kHz]` Rates: with the microphone alone, 162 frames over 6.84 s = 7.8 kB/s (close to the 8 kB/s ceiling of the time); with the Camera page drawing and video streaming, the microphone fell to ≈ 4.3 kB/s and video to ≈ 2 fps. The session holds; what is lost is captured samples overflowing the 192 ms lane while the WS task gets no time on this board.
- `[measured]` Opening the Camera page no longer tears the media session down, which is what the write-loop fix above buys.
- **Both directions are 16 kHz μ-law** (2026-12-14): the device microphone already runs at 16 kHz; browser playback interpolates by `context.sampleRate / 16 kHz`, and the device's `Live` interpolates 48 kHz/16 kHz = 3. The cue is mixed in through `CUE` and `Mix` adds it sample by sample with saturation instead of cutting the browser voice; a cue that plays alone still reports `Finished` as one source.

### Do not judge pitch through the device's own speaker

While the device plays, the microphone sees the AEC residual: distortion left by echo cancellation plus a fixed ≈ 3.78 kHz spur on this board (alternating samples, which reads as a 220 Hz envelope). A Goertzel over that window reports 220 Hz for a 440 Hz stream, or 880 Hz for the 1760 Hz cue — **which does not mean the speaker is an octave low**. Use an external reference (a Mac playing a sine, captured by the device microphone) or the ear.

## Unverified and known limits

- `[alleged]` `getUserMedia`, `AudioWorklet` and the self-signed warning path in a browser on `https://vanling.local`; every device check this round came from curl and a Node client, so the browser side needs one human click-through.
- `[alleged]` macOS resolving `vanling.local`: `dns-sd`/`ping` return nothing and `dig @224.0.0.251` times out. The mDNS packets have unit tests, but "the resolver accepts it" has no evidence; without it only the IP from the certificate SAN works, and the browser warns.
- `[alleged]` Audibility and timbre of the speaker (ears): RMS and duration only prove sound was produced on schedule, not that it sounds right.
- The mDNS responder **does not probe or resolve conflicts**, and answers nothing beyond A/NSEC; behaviour when `vanling.local` already exists on the link is undefined.
- No IPv6, TLS 1.2 or client certificates; the TLS 1.3 suite set is whatever rustls-rustcrypto implements.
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
