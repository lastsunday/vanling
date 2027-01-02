+++
title = "IoT Implementation Records"
weight = 10
sort_by = "weight"
[extra]
source_file_hash = "003bda23697693a565515db65fc103c7ecff4ffa"
translated_at = "2027-01-02T08:49:18Z"
+++

<!-- doc-audience: ai -->

# IoT Implementation Records

The current constraints, pitfalls and rejected approaches of Vanling's own ESP32 firmware (`apps/iot`). **AI-produced, not human-reviewed** — see the [parent note](@/records/_index.en.md). The system description lives in [development docs / IoT firmware](@/development/iot/_index.en.md).

## Findings, quick

Conclusions first; numbers stay only when the number is the conclusion. Basis tags follow the body text: `[test]` has a unit test, `[measured]` has a hardware measurement, `[as-reported]` is not reproduced.

### Camera (GC2145 + ST7789)

| Finding | Conclusion |
| --- | --- |
| How the field of view is computed | **output width ÷ array width, independent of any register value**; measured ratio 5 at 320×240 reads the full 1600×1200 array; the current firmware outputs 160×120 at ratio 10 (arithmetically still full view, pending hardware validation) |
| bins and frame rate | Two faces of one switch: this repository writes `0x00` (full view; 4.5 fps under the old `0xfa = 0x10`, about 10 fps after `0xfa = 0x00`); `0x01` gives a higher frame rate but a narrower view |
| ratio steps | Measured ratio 5 reads the whole array; ratio 1 yields no frame, 3 is undersampled; ratio 10 is pending hardware validation |
| Scalar mode `0xfd` | Doubles frame rate but gives a narrower view; it is not written, leaving the power-on table at `0x00`, only read back to confirm it is off |
| `0xfa` divider | The power-on table's last write changed from `0x10` to `0x00`, taking the full screen 5.0→10.5 fps with view and pixels unchanged; `0xfa[7:4]` is divide_by |
| Ring descriptor chain | **Withdrawn; the linear chain stays**: the peripheral stops before completing one lap |
| The linear chain drops bytes | One dropped byte shifts every later line by one line (moving banding), so the ring must be a whole frame (currently 160×120×2 = 38,400 B) |
| PSRAM ring | **Always writes garbage**: esp-hal cannot express `internal SRAM only` |
| Camera ring / panel buffer | **Separated**: `FRAME_ARENA` 38,400 B (160×120 ring) + `PANEL_STRIP_A/B` 15,360 B each (two 320×24 strips, 10 bands/frame), 69,120 B total, 84,480 B less than the old shared 153,600 B arena; double-strip ping-pong with planned damage-driven frames, no `scroll_blit`, remote aggregates damage; Widgets measured 50 fps (held 48%, worst render 11–13 ms) |
| Media resource tiers | Each camera direction has `low`/`medium`/`high`/`unlimited` tiers that grant per-second JPEG-byte and executor-work-millisecond budgets without promising an actual fps; `Unlimited` sets no software budget, and S3/default calibration is device 5,000/60, 10,000/120, 18,000/200 and uplink 4,000/50, 8,000/100, 16,000/200 |
| Pixel clock | Fixed at 24 MHz (RGB565 needs 2 PCLKs per pixel); at 20 MHz the PLL will not lock, the picture is structurally correct but entirely noise, and every register reads back normally |
| Entering/leaving the Camera page repeatedly | The chain is rebuilt each time and blocks once built; render side 8% → 29–36% |
| The blank window on entry | ~192 ms at the old divider; the new gap after `0xfa = 0x00` has not been measured separately, and a `CAMERA WAIT` transition frame mitigates it |
| Panel read-back | **The panel has no MISO**, so every register reads `0x00` and verification is visual only |
| Frame-buffer owner | `FrameOwner` with three variants makes the fourth combination unrepresentable (two flags once deadlocked permanently) |
| Streaming footer leak | It once happened because the panel and camera shared an internal-DRAM frame buffer: writing the bottom 12 rows while DMA was active shipped them in the JPEG; now the two use separate storage, `paint_footer` only writes the panel strip, and `CapturePass` still calls it only on a gated `Gated` pass |
| Panel double buffering | **Rejected**: a PSRAM staging copy buys +16% frame rate, the core goes 40% → 84%, and the Wi-Fi association window contains a 674 ms frame |
| Breath repaints | **Decoupled**: the lamp's breath, not the page, was repainting the whole panel; steady pages 40% → 0–1% |

### Audio (ES7210 + ZTS6216)

| Finding | Conclusion |
| --- | --- |
| May the capture path be throttled | **No**: only `sample()` drains the ring, so batching to 30 s fills it and halts I2S |
| How `Off` is implemented | The chain must be actively parked on the consumer side, not merely left unpoll'ed |
| Silence detection | Must read as "no change", or the whole diff chain spins |
| A device's marginal cost | A difference is "what this device adds in this scenario", so it cannot be cited as a fixed cost |
| What throttling achieves | Does not save the device total; it moves the executor from one place to another |
| Scaling the poll side | Scaled by the cadence in force is what matches measurement |
| Quantisation noise | Feeds a **65 dBA phantom floor**; the dBA table needs converting against the raw table |
| SPL calibration | `0 dBFS = 102 dB SPL` is this microphone's figure |

### Motion (QMI8658A)

| Finding | Conclusion |
| --- | --- |
| Tap engine | **Unusable**, so tap detection moved core-side; the capability set does not declare `TAP` |
| Tap threshold | Uses the **raw magnitude**, not a de-gravitated estimate |
| The aLPF filter | **Measured irrelevant, switched off**; turning it back on must re-calibrate the threshold at the same time |
| No-Motion | A **level, not an event**; only the 0→1 edge is published |
| Shake criterion | Compares vector residual and counts **zero crossings**, not time above a threshold |

### I²C sensors

| Finding | Conclusion |
| --- | --- |
| Bus | Shared product 100 kHz bus (the whole bus slows when `sensors` is enabled); PCF8591 is only guaranteed in standard mode |
| PCF8591 read | The first single-byte read is the previous result; wait 1 ms and read again |
| DS3231 OSF | A set OSF only reports degraded and does not block reads; date still needs setting and clearing the flag |
| DHT12 | 5-byte frame checksum, temperature sign is byte 2 bit 7, reads must be ≥2 s apart |
| Bench scan | 100 kHz scan finds `0x48`/`0x5C`/`0x68`/`0x77`; all four PCF8591 inputs read `132`, no known source attached |

### Input and touch

| Finding | Conclusion |
| --- | --- |
| Page cycle | Correct on hardware; **`[DISPLAY]`'s 2 s window cannot show page order**, so reading it as "pages are jumping around" is wrong |
| The four polled sources | Only capture may be switched off; the interaction path is off-limits by design |
| The interaction floor | A theoretical lower bound unrelated to demand, not tuning headroom |
| I2C rate | 100 → 400 kHz; the input side's hold is halved |
| Touch coordinates | Must pass through one transpose + mirror; `IDENTITY` has always been wrong |
| A press right after a lift | Not the same finger: a missed sample uses a smaller re-acquire radius, and the page clears the latch on Release |

### Echo cancellation

| Finding | Conclusion |
| --- | --- |
| A public recording to validate against | **None.** Espressif recordings, AEC-Challenge and G.168 are all unusable |
| ERLE | **Not** that dataset's metric |
| G.168 | Right direction, but the transcription cannot be verified |
| Acceptance reference | **The offline optimum on the same path** (solving least squares on the spot) |
| The 15 dB bar | **It is about the path, not the algorithm** |
| A generated path | Must have a direct reflection, or the delay search cannot lock on |
| The freeze | Stops continued damage, not the onset |
| CPU | **Measure the clock first**: at the time the whole board ran at 80 MHz, not 240 |
| Block adaptation | Coefficients updated once every four samples; it passes |
| Frequency-domain MDF | Measured, then deleted: the transform alone is 1.8× over budget |
| The second core | Digits identical; the bottleneck is shared by both cores |
| IRAM | Not that either; fetch is not the bottleneck |
| What remains | The memory system itself |
| The delay search | Can break the 30 ms bound alone; thinning the grid is rejected |
| 240 MHz | Runs, with the console fine throughout |
| The data cache | Out of reach; esp-hal has no API |
| The FPU | Off on this target; floats run in software emulation |
| Cost | 3,040 B RAM (on the board) |

### Hardware constraints

| Finding | Conclusion |
| --- | --- |
| Power management | **No PM yet, so no clock-source lock is the right call**; but the order cannot be reversed |
| light-sleep | Peripherals are clock-gated and raise no interrupt, so drivers relying on peripheral interrupts must hold `NO_LIGHT_SLEEP` |
| Shared MCLK | The transmit unit drives the pin and capture is forced subordinate; the direction is not interchangeable |
| Main task stack | Changes with the camera entering the product; read the linked ELF symbols, and the floor is pinned by `ENSURE_MAIN_STACK_MINIMUM` |
| esp-hal stack-overflow watchpoint | Fires spuriously and cannot be used as an overflow criterion |
| Freeze / crash reboot | The RWDT is armed twice (boot, runtime); the boot after the fifth consecutive crash reset enters safe mode and still serves read-only Wi-Fi diagnostics |
| The data cache | The default 64 KiB ⇒ the reclaimed region is empty; cutting to 32 KiB buys back 32 KiB |

### Network (Wi-Fi)

| Finding | Conclusion |
| --- | --- |
| Is there a TCP/IP stack in this generation | **No lwIP/esp-netif**; what replaces it is `esp-radio` (L2) + `embassy-net` (smoltcp) |
| What "connected" means | **Only an address counts**; association ≠ connected |
| The three stages' budgets | Scan/association/DHCP are three separate budgets; merging them into "connecting" hides which is slow |
| The trap in the connection defaults | A fast scan takes the first match ⇒ a strong same-name AP that fails authentication once is replaced by a weak one |
| **The DRAM budget** | `dram_seg` can give only 12,344 B more; the driver heap is 8 KiB + 32 KiB reclaimed |
| **PHY calibration restore** | It is `todo!()` on the S3, but measurement says this path is never reached; the `phy_init` partition is **kept**, and the driver writes calibration there on first boot |
| Partition table | espflash's default 1 MB factory is not enough; both boards' factory is **6 MB** |

### HTTPS, WebSocket and media

| Finding | Conclusion |
| --- | --- |
| Why `vanling.local` | `getUserMedia` needs a secure context; a certificate cannot name a DHCP address, so the page uses a name and the firmware answers A over mDNS |
| Media lanes | `0x11`–`0x15` ride two WebSockets; device video is 320×240 colour baseline JPEG (default quality 80, 30..100, 256 KiB ceiling, optional 160×120/256×192 and grayscale), browser upstream is 320×240 JPEG (256 KiB ceiling, decoded and scaled to the 320×240 panel by the device), and each direction has its own `low`/`medium`/`high`/`unlimited` resource tier (charged against per-second JPEG-byte and executor-work-millisecond budgets, promising no fps), audio is 16 kHz Opus (live at 24 kbit/s, a 20 ms packet ≈ 61 B ≈ 3 kB/s), file playback uses `0x15` batches (48 kbit/s file audio, ≤200 packets and whole frame <32 KiB, 33 KiB S3 control RX), and each control connection has independent live/file mixer channels where cues and streams finish independently |
| Speaker observability | `{"t":"speaker","query":true}` returns `rejected_batches` (whole file batches refused) and `pcm_underruns`/`pcm_underrun_ms` (mid-stream PCM gaps that resumed, excluding tail release and flush-discarded gaps) beside `samples`/`dropped`/`flushes` |
| When the device camera frames | **Decided by `WANT_VIDEO`/`WANT_REMOTE`, not by the page**; ending the stream repaints the user's page, and audio is never page-bound either; `iot-tool media page` measured frames on the Menu page |
| Certificate key | One key for every build, LAN-only; upstream `rustls-rustcrypto` says it is not for production |

### Logging

| Finding | Conclusion |
| --- | --- |
| Default level | `info` keeps **events only**; a steady state may print nothing for a long time, and silence is not a hang |
| One knob | `IOT_LOG_LEVEL`; a name it does not recognise falls back to `info` rather than going silent |
| Periodic telemetry | Frame cost, stack level, feed cadence, link heartbeat and scan lists are all `debug`; `[PLAY] cadence` carries the window's `PCM underruns` (count and ms) and promotes to `warn` on late gaps, new underruns or cadence below 95% |
| What removing lines bought | **Not CPU, but the reader's time** |
| Tags | **One tag per module**, not one per peripheral |
| System log storage | Fixed 8 KiB line ring → `logs/system-YYYYMMDD.log` (`system-uptime.log` without a clock), whole lines, default 512 KiB segments, 30 s (adjustable 5..600) or 4 KiB flush, immediate flush for complete WARN/ERROR lines, 30-day/2 MiB retention (configurable); touches only `logs/system-*.log`, active file guarded by `FilesHub::protect_writer`; `LogConfig` has an `enabled` switch (default on, off flag in the high flush bit, old records compatible), stored in creds v2 and adjusted via WebState/manifest/System panel UI; disabling flushes/closes the active file, drains the ring and keeps old logs; original phase 4/5 S3 hardware storage and `/ws` download verified; follow-up S3 ELF hardware confirmed default 30 s and switch persistence (off file unchanged for 10 s, survives reset) plus existing-key retention, WARN/ERROR immediate flush and missing-key auto-store not hardware-triggered |

### Storage (TF card)

| Finding | Conclusion |
| --- | --- |
| Raw read | SDMMC 1-bit 20 MHz multi-block 2.07 MB/s near the line limit; single block 452 µs on exFAT, 470 µs on FAT32 |
| Filesystem backend | `exfat-embedded` 0.2.0 supports exFAT and FAT32 with long names; host tests run the same semantics, and the bench card verified FAT32 then exFAT on hardware (after the one-shot destructive `sdcard-format-probe`) |
| File read/write | `Storage` opens/closes per call: FAT32 append 24.6 KB/s, readback 119 KB/s; exFAT append 165.5 KB/s, readback 489.7 KB/s (format, partition and capacity all changed — not a single-variable comparison); TF recording 4 KB batching appended 16.8 KB in 59.9 ms |
| Small ops and space | FAT32 mkdir ~280 ms, small-file ~309 ms, first `space` 1.92 s; exFAT 145/174 ms, 64 ms; append to long files per writer, no file per event |
| TF recording | Fixed 8-slot VLR1 containers `recordings/recording-0..7.vlr`; falls back to flash when unavailable; full slots/card refuse writes without deleting old takes; no migration of flash recordings; probe wrote 200 frames in 60 ms, frame reads 641 ms, payload read 54 ms |
| File management | Device `FilesHub` over `/ws` JSON `files` verbs + binary lanes `0x18`/`0x19` (2 KiB chunks, 8 KiB window, globally ≤1 upload + 1 download), `.part` staging and explicit `overwrite`, active-recording/upload/log-writer guards and hidden-dotfile rejection; on-device `PageId::Files` (only `backed.files`, Devices menu right after System) uses `FilesService`/`FilesSystem` on coordinator ticks for list/delete/mkdir/rename/recording playback with no SD in rendering and a three-row touch layout (44 px rows/buttons, 56×44 Rename/Delete); iot-ui file page covers list/grid, multi-select, drag/drop upload, `.vlr` original and `.opus` converted downloads, preview, browser-side ZIP archiving (recording conversion option, paginated recursion, progress/cancel, ZIP32 limits) and optimistic updates, with the system-log switch and four settings moved to the System panel; host/UI tests pass, original phase 4/5 S3 hardware `/ws` end-to-end measured (list/mkdir/upload/overwrite/zero-byte/download/rename/recursive delete); follow-up S3 hardware verified log switch and state over `/ws`, touch page, source `.vlr`/ZIP downloads and log-settings UI not hardware-walked |
| System logs | `file_log`'s `AppendFile` stays while `CsvLog`/sensor CSV are removed; chip fixed 8 KiB line ring drains on coordinator ticks to `logs/system-YYYYMMDD.log` (`system-uptime.log` without clock), whole lines, default 512 KiB segments, 30 s/4 KiB flush, immediate WARN/ERROR flush and 30-day/2 MiB retention (configurable), active file guarded by `FilesHub::protect_writer`; `LogConfig.enabled` switch defaults on, uses the high bit in creds v2 for old-record compatibility, closes the active file and drains the ring on disable while keeping existing logs; settings via WebState/manifest and the System panel Switch + four NumberInputs; original phase 4/5 S3 bench card listed and downloaded 13,118 B / 175-line dated log and 1,994 B / 24-line uptime log, active delete/rename returned `busy`, old `sensors.csv` kept; no-card/full-card/cross-day/30-day and immediate flush covered by host tests; follow-up S3 hardware confirmed `log-config` off persists across reset with the log file unchanged for 10 s, default 30 s, and re-enabling restores true |

## Probes

Each probe is a standalone bin that wires one layer of the framework straight to real hardware. Consult this before touching a driver — the question "which probe answers this" should end at this layer.

The product firmware **cannot produce** the inputs a probe can: all five pages and four devices are `Continuous`, so on the product you can never reach any cell of the (configuration × cadence) matrix but the default one.

| Probe | What it answers |
| --- | --- |
| `demand-probe` | What each cell of the motion device's configuration × cadence costs |
| `camera-probe` | Whether the camera gets a frame, the panel writes it out pixel by pixel, and whether the picture was substituted |
| `audio-probe` | The transmit path's steady state with the runtime to itself |
| `multicore-s3` | Whether starting the second core survives the main stack sitting beneath it |
| `aec-probe` | What one audio tick of the linear canceller costs, at L = 16/32/64/128 |
| `clock-probe` | What a runtime CPU clock switch costs, what stays true afterwards, and what core 1 makes of it |
| `wifi-probe` | Whether the radio and the IP stack come up, and whether this board's DRAM budget holds them |
| `sensor-probe` | Whether the four bench I²C sensors scan, self-check and keep producing readings on the 100 kHz bus; the product shares the same bus |
| `sdcard-probe` | Whether the TF card comes up on SDMMC 1-bit, mounts exFAT/FAT32, and what raw/file I/O and metadata scans cost |
| `recording-probe` | TF recording container start/batched append/reopen/frame and payload reads/delete timings and data checks on the S3 exFAT card |
| `sdcard-format-probe` | **Destructive one-shot bench setup**: erase the card in the S3 TF slot, format exFAT, then run the verification |

```sh
moon run iot:probe-demand-s3 && moon run iot:flash-probe-demand-s3
```

`probe-*-s3` only builds; `flash-probe-*-s3` is what flashes. The port is in the command in `moon.yml`. `wifi-probe` exists for both chips (`-s3` / `-c6`): the C6 one uses a **plain reset** rather than `-a watchdog-reset` (why: `@/development/iot/flashing.md`).

`wifi-probe`'s credentials are a **build-time input**:

```sh
IOT_WIFI_SSID=home IOT_WIFI_PSK=secret moon run iot:probe-wifi-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-wifi-s3
```

Without those two variables it still runs, it just says "this build was not told to connect to anything" — which is the answer to "does the scan itself work", and it does **not** pretend to be a connection test. Both names are in `FORWARDED_ENV` in `scripts/iot-xtensa.sh`, and the host test `build_env.rs` fails the build when one is read but not forwarded.

**Probes are compiled on every `check-s3`, and only compiled, never linked.** A probe nothing compiles rots in place: each one calls a bring-up or a chip API of its own, so a change to the framework breaks its build and nobody notices until the day it is needed on a bench. **The boundary between probe and product can move silently**: both sides still compile, so drift is not caught at compile time. When a change touches a framework path a probe calls (`poll_plan_of`, `MotionConfig::for_mode`, a driver entry point), flash the probe once and treat it as evidence.

## Check tasks

`moon` caches on a content hash. With no `inputs` its default takes in **every file under the project**; declaring `inputs` **replaces** that rather than adding to it. So a task that compiles through a workspace-root script (`check-s3` / `check-features` / `probe-*-s3`) must name that script explicitly, or editing the dispatcher does not invalidate the cache. See the [Check tasks and caching record](@/records/iot/tasks.en.md).

## Full records

| Chapter | Contents |
| --- | --- |
| [Playback record](@/records/iot/playback.en.md) | `Cp0Disabled`, master mixer channels and the three-second fade, rejected approaches, feed-tick ownership, the ISR/cooperative split, sound recipes |
| [Hardware constraints record](@/records/iot/hardware-constraints.en.md) | Shared MCLK, stack capacity, watchdog and safe mode, the face and panel metrics |
| [Camera record](@/records/iot/camera.en.md) | Field-of-view arithmetic, bins, PSRAM unusable, panel wiring, chain rebuilds |
| [Panel double-buffering record](@/records/iot/panel-buffering.en.md) | The double-buffering measurement and rejection, breath repaint decoupling |
| [Audio record](@/records/iot/audio.en.md) | Silence detection, the capture chain, marginal cost, calibration, dBA |
| [Wi-Fi record](@/records/iot/wifi.en.md) | No lwIP, only an address counts as connected, the DRAM budget, the PHY calibration `todo!()` that is never reached |
| [Motion record](@/records/iot/motion.en.md) | Rejected tap approaches, where the thresholds come from, No-Motion is a level |
| [Input and touch record](@/records/iot/input.en.md) | Page cycle, four polled sources, touch coordinate transform, pointers and scrolling |
| [Scroll bar modes, fade and overscroll shrink record](@/records/iot/scroll-bar.en.md) | Three modes, the 600 ms hold + 300 ms fade, overscroll shrink, the Scroll demo page |
| [HTTP client and HTTP test page record](@/records/iot/http.en.md) | Vocabulary in core, fixed-size URL, four lanes in parallel and the socket budget, header badge |
| [Device page implementation record](@/records/iot/webui.en.md) | Multi-device console and manifest navigation, lazy chunks and gzip budget, persisted boot key, AP/STA serving, static stack and route table |
| [HTTPS, WebSocket and live media record](@/records/iot/https-ws.en.md) | Certificates and mDNS, rustls unbuffered, `describe`/manifest and state diffs, media frames, volume mapping |
| [Echo cancellation record](@/records/iot/aec.en.md) | Acceptance reference, delay search, CPU budget, rejected approaches |
| [Runtime CPU clock record](@/records/iot/clock.en.md) | Out-of-range register writes, switch cost, the table following the chip |
| [TF card (SD card) probe record](@/records/iot/sdcard.en.md) | 1-bit raw read, exFAT/FAT32 backend and measurements, long names, space scan, TF recording store, file management, system logs and on-device Files page, card-read concurrency and protection, unmeasured items |
| [Local media implementation record (text / music / video)](@/records/iot/local-media.en.md) | Partition and decoder selection, text reading, WAV/Opus/MP3/FLAC music, MJPEG video double buffer and 10 fps cap, arbitration and protection, hardware readings and unmeasured items |
| [Advanced widgets and Feed](@/records/iot/widgets.en.md) | Component/page layering, `LocalPage`, gestures and scrolling, rejected abstractions |
| [Footer clock and SNTP record](@/records/iot/time.en.md) | Time source fallback, 3-second transient news, footer layout, SNTP wire format and measurements |
| [Check tasks and caching record](@/records/iot/tasks.en.md) | moon's cache key, `check-features`, the C6 check moving to the host |
| [Logging record](@/records/iot/logging.en.md) | Default `info`, a single holder, the event/telemetry/crossed-bound split, fixed line ring, system log rotation/retention/settings and measurements |
| [Remote screen implementation and measurement record](@/records/iot/remote.en.md) | Mirror/scene isolation, shared view/lease, host scene/mirror measurements, 2026-12-28 semantic removal and page-model rename, unmeasured items and deferred scope |
| [I²C sensor drivers, Env page, Clock page and RTC setting](@/records/iot/sensors.en.md) | Four drivers on the shared product 100 kHz bus, 12-slot polling, fixed UTC offsets with local time, Env missing-slot toggle, Clock-page write results, full DS3231 date/time validation, bench readings and unverified items |
