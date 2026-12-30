+++
title = "Camera Implementation Record"
weight = 30
sort_by = "weight"
[extra]
source_file_hash = "8bd15678f303e8c9775e1484661f31b873c1d20e"
translated_at = "2026-12-30T04:57:09Z"
+++

<!-- doc-audience: ai -->

# Camera Implementation Record

Judgements from the GC2145 capture chain and ST7789 panel wiring in `apps/iot`, established on real hardware. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** a unit test covers it, **`[measured]`** there is a hardware measurement with a reproduction, **`[as-reported]`** not reproduced, recorded only as a lead.

Reproduction: from `apps/iot/`, flash `camera-probe` and read the lines beginning `[PROBE]` / `[CAM]`. Every 2 s the probe prints `sensor exposure`, `blanking h/v` and the window's KB/s.

## The sensor is a GC2145; the wiki's GC0308 is wrong

`[measured]` The LCKFB wiki says this board is a **GC0308**; the repository drives a **GC2145**. The ID registers sit in different places (GC2145 at `0xf0`/`0xf1` on page 2, GC0308 at `0x00` on page 0), and the arrays are 1600×1200 against 640×480.

`[measured]` The probe reads back `[CAM] sensor id 0x2145`, `sensor reports 320x240 out, read 1616x1208 at 0,0 ratio 5:5`, `691 KB/s of new sensor data` — GC2145's shape, and genuinely delivering frames. **The code is right and the wiki is wrong.**

But `lckfb_szpi_esp32s3/camera.rs` **only logs this ID and does not check it**: if the board really were a GC0308, `read_id()` would read back garbage rather than raising an error. That is a real silent-failure gap.

## Field of view is arithmetic, not a register

`[measured]` **Field of view = output pixel width ÷ array width, independent of any register value.** A 320-wide output can cover at most 20% of a 1600-wide array; changing the ratio, bins, scalar or margins does not move that number.

ratio 5 applies to the whole 1600×1200, and `1600÷5` and `1200÷5` both divide exactly, so `320×240` **is** the complete decimated image and `out_win` crops not a single pixel — the full field of view.

That refutes "a bigger output widens the view": **800×600 at ratio 2 also divides exactly and is also full field of view**, it just has 6.25× the pixels to shrink. It was implemented (streaming capture + 5:2 box downscale); the view did not widen, and it cost three new faults, so the driver has no 800-wide path.

`[test]` The divisibility is a compile-time assertion (`ARRAY_WIDTH / EXTRACT_RATIO == POWER_ON_OUT_WIDTH`).

## The bins decide the field of view, at the cost of frame rate

`[measured]` `0x9b`–`0xa2` (`Sub_row_N1`…`Sub_col_N4`) specify which rows and columns inside each decimation bin are kept: `0x00` averages the whole bin, while `0x01`/`0x23` take only one fixed offset per bin.

| bins | field of view | frame rate | DMA |
| --- | --- | --- | --- |
| `0x01`/`0x23` | about 1/5, **visibly magnified** | 10 fps | 1558 KB/s |
| `0x00` | **the whole array** | 4.5 fps | 691 KB/s |

**Full field of view and frame rate are two faces of the same switch.** This repository writes `0x00`. `[as-reported]` Why averaging a 5×5 bin costs twice as much as taking one point is missing DSP material.

`[measured, 2026-12-24]` The frame rates in that table were measured under the old `0xfa = 0x10` divider; after `0xfa` was written as `0x00`, the full-screen sensor runs at about 10 fps (see below and the closing section).

## Read window margins: +8 vertically, +16 horizontally

`[measured]` `0x09`–`0x10` are the read window's origin and size, and the part **counts its margins into its own line timing**, so the size written in code has to add them in. The values come from `esp32-camera`'s `set_framesize`: `0x0d = H8(win_h + 8)`, `0x0f = L8(win_w + 16)`.

`+16` was used at one point, on the grounds that the datasheet gives these registers' reset value as 1216 rather than 1208; **that is the part sitting in its default window**, not the state after code set it to 320×240. Reverting to `+8` made the view correct. The 16-horizontal against 8-vertical asymmetry is not a typo — those are the two values the official driver writes for QVGA.

## Measured throughput per ratio

| ratio | read window | DMA | distinct values per row |
| --- | --- | --- | --- |
| 5 | 1600×1200 | 1558 KB/s | 186 |
| 3 | 976×736 | 3444 KB/s | — |
| 2 | 656×496 | 3474 KB/s | — |
| 1 | 336×256 | 4641 KB/s | 0 (no frames) |

`[measured]` **ratio 1 produces no frames at all**; ratio 3 produces frames but each row carries only about half the distinct values of ratio 5 — the frame is right, the pixels are undersampled. Ratio 5 is the only setting that reads the whole array. `[as-reported]` There is no explaining it at the register level.

## Scalar mode: double the frame rate, a narrower view

`[measured, old 0xfa = 0x10]` With `0xfd` (bit 0 row scalar, bit 1 column scalar) turned on, the frame rate goes 5→10 fps with every other register unchanged. But the picture is **narrower** than the decimation path it replaced: `0x95`–`0x98` name a rectangle of the read window, and a 320-wide rectangle over 1616 wide is a fifth of the array in both modes.

Every reference driver pairs it with `out_win` as though it made the output size independent of the read window. **This driver does not write `0xfd`**, leaving it at the power-on table's `0x00`, but reads it back (`WindowGeometry::scalar`) to confirm it really is off.

## `0x9a`: the two values show no measurable difference

`[measured]` `0x06` (the datasheet reset value) and `0x0e` (`esp32-camera`'s power-on value) agree on field of view, byte rate and frame rate; the only difference is bit 3 (Y interpolation). This driver takes `0x06`.

## The unit of `0x95`–`0x98` is still unconfirmed

`[as-reported]` The datasheet only says `Out window height/width`, without saying whether they are sensor pixels or output pixels, and three reference drivers give opposite answers. `[measured]` The experiment to tell them apart **could not**: writing `320×240` and `1600×1200` gave the same DMA byte rate. So the parameter was removed from the API, leaving only "write the output size", with the code noting that the unit is unconfirmed.

## A circular descriptor chain does not run on this chip

`[measured]` A circular chain (the last descriptor pointing back at the first) measured **28 KB/s against 645 KB/s for a linear chain** — the peripheral stops before finishing the first lap. **Reverted; the linear chain stays.**

`[measured]` The linear chain's gap really does lose bytes: with a 61 KB ring the DMA gives 645 KB/s, and back to a whole frame of 153 KB it gives 1558 KB/s. **One lost byte offsets every row after it, and the picture shows as moving horizontal bands.** So the ring must be a whole frame; the 320×240 frame is 153,600 B, and `camera-probe` reports 10–11 re-arms per 2 s (about 5.2 fps). The 76,800 B band measured 9.5–10 fps and has been reverted.

## Internal DRAM is not a shortage of memory; the DMA cannot get into it

`[measured]` The ring must be in internal DRAM. The ESP32-S3 has 8 MB of PSRAM, but:

- Espressif's `ll_cam.c` puts the receive descriptor and data burst bits under `//internal SRAM only`, leaving both clear for PSRAM;
- esp-hal **cannot express that distinction**: `set_descr_burst_mode` is called with a literal `true` on every receive, and `BurstConfig::is_burst_enabled` is always true on the PSRAM path.

So a PSRAM ring is always left in the configuration the official code explicitly rejects, and the data the part writes into it is **scrambled**; **no setting reaches the official state**. The descriptor list cannot point into PSRAM either. The internal DRAM alignment constraint is the 32-byte cache line (`DMA_ALIGNMENT_BYTES`).

## The 150 KB ring was the panel frame buffer (split since 2026-12-30)

`[measured]` In the product at the time these 150 KB were **the panel frame buffer itself** (since 2026-12-30 it is a separate 38,400 B camera ring plus a 15,360 B panel strip; see the last section). `FRAME_ARENA` (formerly `FRAME_RING`) is unconditionally in `.bss`, `camera` has been folded into the board feature, and `--gc-sections` can no longer drop it — the 150 KB went from "whatever a link-time GC decides" to a link-time fact. `cargo check` does not link and `check-s3` cannot see it; only `moon run iot:image` / `build-s3` can falsify it.

What is saved is the per-frame 150 KB memcpy (about 4.5 ms each), not DRAM: the panel's former `Vec` became this static arena, the same size, so `.bss` grows by 14,336 B net. The difference is in CPU time and ownership coupling.

## The camera fills the whole screen, with the readout inverted over the picture

`[test]` (compile-time assertions) At the time the camera picture was the panel's whole frame: `dvp::FRAME_WIDTH/HEIGHT` were the panel's 320×240, and `RING_BYTES` equalled `FRAME_ARENA`'s 153,600 B; the page no longer keeps a black band at the top. The sensor's `set_window(320, 240, 5)`: a 1600×1200 read window, registers read back as 1616×1208, output 320×240; the descriptors slice a whole frame into 40 chunks of 3,840 B each, 32 B aligned. See the last section for the current 160×120 ratio 10 form.

`[measured]` Full-screen `[PROBE] painted` reports 10–11 new frames every 2 s at `691`–`844 KB/s`, i.e. **5.0–5.5 fps**; the product booted straight into the Camera page measures `11 repaints in 2119 ms`. The picture has been confirmed by eye: a full-screen 320×240 with the readout inverted over the picture and no black header.

`[test]` While the Camera page is up the panel refuses CPU fills (`FrameOwner::Camera`); the camera path writes the readout into the same frame after `advance` reports a frame and before the next re-arm, then ships the whole frame; the DMA is idle at that point. The fingerprint is folded over the whole frame before any glyph is drawn, so the readout does not make the fingerprint change every frame.

## The band scheme: implemented, reverted

`[measured]` The camera was once shrunk to the panel's bottom 120 rows (320×120, 76,800 B, 20 descriptors), with the top left for the black ground and readout; the sensor's `set_window(320, 120, 5)` read 1600×600, vertically centred — a wider strip of the array, not a crop of the old picture.

The band gave **9.5–10 fps** (each frame halved, the byte rate almost the same as the full screen), and entry gap of about 100–105 ms. `[as-reported]` It was reverted before the picture quality could be confirmed by eye. It was reverted because the product wants the full screen: the band was an 8:3 strip and pushed the FPS badge to row 4. The numbers above are only the "frame size decides frame rate" comparison, not current product values.

## The descriptor TX list once ate the main stack

`[measured]` After the full-screen change grew each frame from 76,800 to 153,600 B, the product hung at speaker bring-up. The root cause was the second argument of `dma_descriptors_chunk_size!` (the TX total size): passing `RING_BYTES` statically allocated an extra, unused TX descriptor list (484 B). The camera only receives; after the full-screen growth the main-stack region fell from 66,360 B to 65,848 B, and speaker initialisation ran out.

With the three-argument `dma_descriptors_chunk_size!(RING_BYTES, 0, CHUNK_BYTES)` the TX list is 0 and the main-stack region returns to 66,360 B. Like `RING_BYTES`, this is a link-time fact that `check-s3` cannot see.

`[test]` `CHUNK_BYTES` stays 3,840: 7,680 trips esp-hal's `chunk size must be <= 4095` (the descriptor size field is 12 bits), so a whole frame can only be 40 chunks.

## The pixel clock cannot be changed; frame rate was once blamed on data volume (corrected 2026-12-24)

`[measured]` `PIXEL_CLOCK_HZ` is fixed at 24 MHz: at 20 MHz the sensor PLL does not lock, and from then on it **continuously outputs frames that are perfectly framed but entirely noise** — every register reads back fine, and only the eye sees the speckle.

`[measured]` The frame rate is **not** locked by AEC exposure: `sensor exposure 486 lines` against a full-frame readout of about 1200 lines, so the exposure sits below the window. rockchip's frame-rate steps (`0x27`–`0x2e`) are written in the power-on table (page 1, written twice); exposure is read from page 0's `0x03`/`0x04`, and the power-on table's values `0x04`/`0x62` = 1122 lines.

`[measured, old 0xfa = 0x10]` The frame rate is pinned by the data volume: the full screen's `691`–`844 KB/s` is exactly 5.0–5.2 fps, and 153,600 B/frame is precisely that number; the band's 76,800 B/frame measured 9.5–10 fps — **the byte rate did not change, and the frame rate doubled only because each frame was half the size**.

The datasheet formula `Ft = VB + Vt + 8` gives 11.9 fps, **2.29×** off the measured 5.2 fps (an equivalent line clock of ~10.5 MHz). The blanking reads exactly as the power-on table wrote it, so the gap is **not in the registers**; either the formula does not hold for this revision, or `0xf7`/`0xf8` (PLL mode) leave the real line clock out of step with `PIXEL_CLOCK_HZ`. **Not located.**

**Old conclusion (overturned 2026-12-24)**: going faster means a smaller readout window (the same switch as field of view) or a different chip. **No register knob is orthogonal to field of view.**

`[measured, 2026-12-24]` The 2.29× gap between the datasheet formula and the measurement came from converting clocks to pixels: on 8-bit DVP, RGB565 needs 2 PCLKs per pixel, so 24 MHz ÷ 2 = 12 M pixels/s; `Hb = 280` and `Sh_delay = 46` give `row_time = 1,946` PCLKs and `Ft = VB + win_height = 1,254`, and 12 M ÷ (1,946 × 1,254) = 4.92 fps, matching the 5.0–5.2 fps measured at the old divider. What was "not located" was that conversion and divider, not a PLL mismatch.

`[measured, 2026-12-24]` After changing the power-on table's last `0xfa` write from `0x10` (`0xfa[7:4] divide_by = 1`) to `0x00` (divide_by = 0), the read window, pixels and every other register stayed the same while the full screen doubled from about 5.0 to about 10.5 fps. **`0xfa` is a frame-rate knob orthogonal to field of view**; `[test]` `power_on_table_pins_the_entries_that_decide_the_picture` asserts the last `0xfa = 0x00`. `PIXEL_CLOCK_HZ` stays at 24 MHz (at 20 MHz the PLL does not lock).

## The frame buffer's holder is one value, not two flags

`[test]` The panel and the camera once shared a 153,600 B frame buffer, so exactly one of them may be writing it; since 2026-12-30 their storage is separate, but `FrameOwner` still gates preview/release. This was once recorded as two flags ("is the camera running" + "does the CPU have a colour waiting"), which yields a combination that cannot exist in this domain: the camera running **and** no colour waiting.

That combination was unreachable because the way out of it was guarded by itself: `consume()` repaints only when "a colour is waiting", while it is `paint()` that releases the camera; entering the Camera page clears the colour to "none", so **on leaving the page the only call that could release the camera was blocked by its own guard** — the flag stayed true forever, and the screen froze on the last camera frame.

The fix is `FrameOwner` (`iot-core::drivers::camera`): the three variants `NeedsPaint` / `Painted { fill, color }` / `Camera` each correspond to one legal state, so the fourth combination is unrepresentable. `a_released_camera_lets_the_next_fill_through` walks exactly the sequence that could not be left back then; `host-smoke`'s `HostLight` uses the same type.

Alongside it: `LightRenderer` once held both `camera_page: bool` and `page: Option<Page>` for the same fact, and the former is gone; the panel's `owner` field is **not** gated on the camera feature — the colour half is also how a panel with no camera decides whether a fill is worth shipping.

## Entering and leaving the Camera page repeatedly rebuilds the DMA chain, and the fresh one stalls

`[measured]` Booting straight into the Camera page (`IOT_BOOT_PAGE=camera`) and tapping in and out are two different costs:

| | Booted straight in | Repeated in and out (183 page switches) |
| --- | --- | --- |
| Repaints / window | 11 / 2119 ms (5.2 fps) | 25–29 / 2100 ms |
| Render-side occupancy | 188 ms = **8%** | **626–754 ms = 29–36%** |
| Chain re-arms | 0 | **140** |

The "repeated in and out" fps should not be taken at face value (during 140 rebuilds each one may hand out a frame that gets counted as "new"), but the render side going 8% → 29–36% is solid.

The mechanism: leaving the Camera page makes the demand's camera `Off`, so `Screen::consume` calls `pause()` and hands the buffer back; coming back, `paint_camera` finds the buffer is not the camera's and calls `resume()` — and `resume` **rebuilds the whole chain** (`camera.receive(ring)`), it does not resume it. 36 entries, 140 re-arms, stalling several times right after each entry: **enter the camera page and the chain stalls as soon as it is built.**

`[measured]` Entering the camera page can also breach the single-hold bound: at 00:00:06 `worst single hold 31 ms` (bound 30), with the Camera page entered at 00:00:04.68. `[as-reported]` The cause is not located; a candidate is `check_stall` judging the ring stalled before `resume`'s rebuild has filled it (`STALL_MS` 420 ms).

## Entering the Camera page has a ~192 ms gap

`[measured, old 0xfa = 0x10]` Under a single buffer the first frame has to wait for the DMA to fill the whole frame, so there is a fixed gap between the triple-tap and the picture appearing: full screen 5.2 fps ⇒ about **192 ms**; band 9.5–10 fps ⇒ about 100–105 ms (derived from the frame rate).

The response is a transition frame: on the frame the page is entered it paints `CAMERA WAIT / ----`, rather than leaving the previous page's colour (the original implementation left the previous page frozen on screen, which looked like a hang). **This is mitigation, not removal** — the gap's length is set by how long the sensor takes to produce a frame. The transition frame also skips the fingerprint computation (at that moment the buffer holds a fill colour).

The gap is set by how long the sensor takes to produce a frame; the old-divider ~5.2 fps full-screen preview was not a fixed ceiling, and `0xfa = 0x00` raises the sensor to about 10 fps (see above); the new gap has not been measured on its own.

## The sensor can be read back; the panel cannot

`[measured]` The GC2145 is on I²C, and `read_window_geometry()` reads the registers the part **actually holds**, not the bytes that were written — so "the write did not land" is visible immediately.

**Rejected**: reading only `0x95`–`0x98`. That reports the size that was **asked for** and says not a word about the read window or the extract ratio; with the extract ratio written wrong the picture is stretched, yet it passes the "size is correct" check.

The panel is the opposite: **no MISO**, so any register readback is `0x00` (what a floating input looks like). Reading back `COLMOD` to verify `MADCTL` was tried, and the zero read landed right beside the `0x55` just written, so that route was ruled out; window geometry can only be confirmed by eye against a known pattern.

`[measured]` The panel is 320×240, `MADCTL = MADCTL_LANDSCAPE (0x60)`, and a 320×240 buffer goes out unmodified, not transposed. The controller's own size is the transpose of the panel's (240×320), and the two must not be confused. **Getting it wrong shows as truncation rather than rotation**: the address window transposes with `MADCTL`, so a `CASET` of 0..319 overruns a 240-wide RAM and the picture is cut off. The orientation tables giving `(0x60, 320, 240, 0, 0)` are for 240×320 panels.

## GC2145 has no official wide-angle support

`[as-reported]` The Espressif FAQ recommends BF3005 and OV2640, and GC2145 is not among them; low-resolution cropping was raised in espressif/esp32-camera issue #845 with no official response. Set against "field of view is arithmetic": **if a narrow view cannot be fixed by changing the sensor configuration, what is left is the lens and the sensor itself.**

## A sensor that did not come up does not take the Camera page away

`Gc2145Capture::pending()` hands the boot-time `receive` result and the sensor to capture together: if the DMA did not start, it leaves `(camera, ring)` in `parked`; if the sensor did not answer, it leaves the reason. While the page is open, `ensure_ready()` retries every 5 s; `FrameSource::fault()` hands the reason to `CameraReadout.fault`, and the page draws `NO CAM`, the reason and `RETRYING` instead of dropping out of the cycle.

A DMA chain that fails in `rearm`/`resume` takes the same route: it goes back into `parked` with the reason recorded, and the next page pass retries, rather than only logging a single "going dark" line and staying silent for good.

`[measured]` A temporary patch made the first sensor bring-up fail, with `IOT_BOOT_PAGE=camera`: at 2.17 s it printed `sensor deferred, retrying while the page is open`, and at 8.25 s `sensor id 0x2145`, `sensor answered, capture running`, `first frame arrived`.

## The master clock is a 2.4 GHz interferer; route it only while capturing

`[measured]` The sensor's XCLK is a 24 MHz square wave on GPIO5, driven by LCD_CAM's `CAM_CLK`. While it was routed from boot onwards, the S3 station link lost **20%** of its idle pings with RTTs of 200–900 ms; the C6 and the gateway were at 0% at the same moment, RSSI −51…−56 dBm. Taking that clock off the pin changed the same link to **0–5%** and 13–40 ms. This is why the product link was worse than the probe's: **the probe has no camera**.

`[measured]` A 24 MHz square wave puts a harmonic every 24 MHz across 2.4 GHz, and channel 11 (2462 MHz) sits between the 102nd and 103rd. The old `Camera::with_master_clock` drove it at the default **20 mA**, and never turned it off.

What the fix does:

- `MasterClock` owns the pin (`Output`, 5 mA drive, initially low): it calls `connect_to(CAM_CLK)` only while frames are wanted, and `disconnect_from` plus a low level in `pause()`. After disconnecting, the GPIO output register drives the pin low instead of leaving it floating.
- Once streaming, every captured frame is followed by `gate()`: the DMA stops first, then the XCLK, so the clock is off between frames; the next due frame `wake()`s it. The Camera page's own preview still runs at the panel's pace and only gates when the page is left or nothing wants a picture.
- A clock that stopped and starts again resumes the sensor from wherever it froze: `wake()` only rewrites the window registers (`restart`, no settle) — not the reset, the power-on table or the mirror. `pause()` still clears `ready`, so the next preview runs the full `bring_up`. `set_window`'s 100 ms settle serves the read-back in `bring_up` only and is not paid per stream frame.

`[measured, 2026-12-14]` Product firmware streaming with the clock gated between frames (3 fps requested, 160×120 colour 4:2:2 JPEG, quality 40; the colour change keeps this pace on the same path, and 2:1 horizontal chroma costs only about a tenth more bytes per frame):

- One capture from `sensor clock routed` to `sensor clock gated` measured 160–260 ms; if the sensor had already finished a frame at `wake()`, the first one left after 20–26 ms.
- Three independent sessions gave 18–19 frames / 16.2–16.7 s = 1.11–1.14 fps and 9.2–9.4 kB/s of audio; every 7-probe HTTP batch in those windows answered 200 (1.9–7.4 s), with no `no descriptor completed` and no video frame dropped by the send gate.
- Idle (Menu page) ping was 0% loss, avg 15.7–17.9 ms; sitting on the Camera page preview measured avg 273 ms (the preview needs the clock); back on Menu it returned to 17.9 ms.
- Fallback when the part will not leave the gated state: a failed window rewrite clears `ready` and keeps the reason, so the next poll runs the full `bring_up` instead of opening a full second of clock every 500 ms and killing the link.
- While streaming, the local panel does not paint a page: with `WANT_VIDEO && !WANT_REMOTE`, `paint_camera` only `capture()`s and encodes without `present` (`CameraPaint::Stream { remote: false }` returns false outright), so the person at the board keeps seeing their own page's content while capture and encoding carry on. While the camera owns the frame buffer, `ScreenPainter::paint_footer` repaints only the bottom 12-row status band and ships only `footer_damage()` (`overwritten` forces restoration, retaining the CPU's last `ground`), so `CAM`, the activity icon and the waveform keep updating during streaming without overwriting the panel content rows with camera pixels. From `2026-12-24`, `capture()` returns `CapturePass`: the active `Running` pass never calls `paint_footer`, which is painted only on a `Gated` pass after the sensor clock stops (see the footer-fix section at the end). With both `WANT_VIDEO | WANT_REMOTE`, the sensor still captures on the time-driven beat and the browser picture is overlaid; only `WANT_REMOTE` (`RemoteOnly`) leaves the sensor untouched, paints once per browser-frame generation and parks, as below.

`[measured]` The capture's time budget must come from a real clock: on a late pass the coordinator's frame clock skips its steps to catch up with the wall clock, so 31 ms after `capture` opened it read 1500 ms, fired a false `no descriptor completed` and threw that frame away. `CameraFeed` therefore owns an `Instant` origin, and `camera_due`, the capture budget and the DMA stall check all read it rather than the frame clock.

`[measured]` `camera-probe` with a 5 s stop every 15 s (temporary patch, reverted after the check): `sensor clock gated` → no polling for 5 s → `sensor clock routed` → `sensor id 0x2145`, `sensor answered, capture running`, and frames returned within the same second (5 frames in the 6 s window, then 10–11 per 2 s as before the stop).

`[measured]` Product firmware (clock routed only while capturing): the boot log has no `sensor clock routed`; `settle.sh 192.168.1.136 8` shows eight blocks at 0% loss, avg 19–31 ms (the first two blocks right after boot once showed 10%, then stayed at 0%).


## A DMA channel index out of bounds inside `Camera::receive` at boot

`[measured, 2026-12-14]` After moving to esp-hal 1.3 / esp-radio rc.0 the product image panicked here on every boot with `codegen-units = 1` (five in a row, the fifth entry being safe mode):

```
[00:00:01.265] INFO - [CAM] chain verified: 40 descriptors, ending at null
panicked at esp32s3-0.38.0/src/dma.rs:25:10:
index out of bounds: the len is 5 but the index is 116
```

`n` is `ChannelInfo::channel` (`l8ui a10, [info], 28`), while `&DMA_CH2::INFO` is a constant in flash whose byte 28 is always `0x02`; `AhbGdmaRxChannel` starts with `[info, state]`, so an out-of-range `n` means **the `info` pointer in the `Camera` is not `&DMA_CH2::INFO`**. The `.noinit` probe read `0x3c016834` — the low 16 bits of the correct `0x3c066834` with `0x3c01` in the high half, so `[bad + 28]` lands inside a string and reads as `'n'` (110) / `'c'` (99) / `'u'` (116).

`[measured]` The damage is in `new_dvp`'s **return value**, not around `receive`: three probes (top of `new_camera`, top of `new_sensor_capture`, just before `receive`) all read the same bad word, at consistent addresses (`0x3fce0b20` in `new_camera`, `0x3fce06d8` in the parameter copy). `new_dvp`'s epilogue writes the 20 B `Camera` field by field into the return slot, and the `info` word is lowered into two `s8i` plus one `s16i`:

```
4227eac1:  l32r   a8, <lit>          ; a8 = 0x3c066834 (&DMA_CH2::INFO)
4227eac4:  s8i    a8, a10, 0         ; [0] = 0x34
4227eac7:  srli   a8, a8, 8
4227eaca:  s8i    a8, a10, 1         ; [1] = 0x68
4227eacd:  retw.n
4227ea61:  s16i   a4, a10, 2         ; [2..4] = a4
4227ea68:  l16ui  a4, a8, 2          ; a4 = *(u16 *)(INFO + 2) = 0x3c01
```

What should have been one `s32i` became "low 16 bits from the literal, high 16 bits read from `INFO + 2`", and `INFO + 0` points at `0x3c0143a0`, whose high half is also `0x3c01` — the compiler applied a same-64 KiB-page assumption to two objects that are not on the same page. This is a layout-sensitive bug in the Xtensa backend; the `s16i`-where-`s32i`-belongs family is also recorded in `esp-rs/rust#278`.

`[measured]` Verdict and handling:

- `codegen-units = 1` crashed on 3 of 3 boots with the same bad word `0x3c016834`; `codegen-units = 16` (LTO still on) booted clean 3 of 3 on the same source, and again 3 of 3 after every probe was removed.
- Marking only `new_sensor_capture` as `#[inline(never)]` did not help (3 of 3 still crashed), so the trigger is the codegen-unit split itself, not "a big function got inlined".
- The cost is the app partition going from 3,822,896 B to 3,969,056 B, 60.76% -> 63.09% (what `iot:image` prints).
- **Recurrence test**: any source change can move the layout back. If `receive` ever reports `index out of bounds` with an index outside 0-4, bracket the window with those three probes instead of reasoning back from the panic.
- The CPU numbers in `@/records/iot/aec.md` were measured at cgu=1 and were not re-run after the switch, so `aec-probe` absolutes may move by a point or two.

`[measured]` `camera-probe` never reproduced it on the same dependency set: its `Camera` reads `[3c005400, 3fcc5908, 00050001, 00000000, 00000001]` (`info`, `state`, config, two niche bytes), so whether it hits depends on the layout of the whole image, not on the camera code.

Safe mode blocks the product path: once five crashes are recorded, neither a reset nor a reflash clears `store0` (`@/records/iot/hardware-constraints.md`); during the probing a single `store0 = 0` in the report block kept boots normal, and it has been removed together with the probes.

## The picture is decoupled from the Camera page

The old rule was "stream only while the Camera page is being drawn", so what the browser saw depended on which page the user stood on; the UI could only turn on video and also send `page` to force the user there, and after leaving, the device stayed on the last camera frame.

The verdict now comes from the media lane, not the page: `ScreenRenderer` treats `media::WANT_VIDEO | WANT_REMOTE` as "the camera owns the picture", `on_frame` calls `release_camera` only when `!camera.mode.is_collecting() && !live`, and `step` sees `live` go false and runs `forget_color` + `present` + `paint_due(force)` to put the user's page back. A still page parks the coordinator, so the WS `media` message calls `wake_render()`, which lets that tick run `RenderSet::wake()` through a `Signal`.

`[test]` `the_lane_pulls_frames_on_a_page_that_is_not_the_camera` (Input page plus `WANT_VIDEO` still produces a frame), `a_lane_that_ends_puts_the_users_page_back` (`want(0)` repaints the user's page).

`[measured, S3 2026-12-15]` `iot-tool media video` on the Menu page: 4 frames, 1.8–2.2 fps, `160×120`, 0% chroma outliers; `media page` switched to Menu first and then streamed: 2 frames, state reporting `page menu`. C6 has no camera, so the command exits non-zero.

## Browser-only camera no longer repaints every tick

When only the browser camera was open, `media::wanted()` had `WANT_REMOTE` without `WANT_VIDEO`, so `Screen::paint_camera` fell into the preview branch `camera.advance`; `Gc2145Capture::advance` returned `Fresh` from the cached `latest` on every tick. The 20 ms tick then ran `overlay_remote` plus a full-screen paint and DMA flush continuously, starved the executor and network, and showed up as the picture appearing while the device froze.

The fix is a policy: `iot-core::drivers::media::CameraPaint` splits `wanted` into `Preview` / `Stream { remote }` / `RemoteOnly`, with `touches_sensor()` and `overlays_remote()` as constants the tests pin; `CameraFeed::readout()` in `bsp-esp` only reads the sensor's stored snapshot without `resume`/`advance`, `RemoteOnly` pauses and calls `owner.released()` first if the buffer is still the sensor's, and `overlay_remote()` returns whether `blit_remote` succeeded so a racing or missing picture skips the frame instead of painting stale pixels. `ScreenRenderer::step` with only `WANT_REMOTE` calls `paint_camera` once when the lane is entered or the browser frame `generation` changes and returns `Drive::Idle` (parked between frames), while `WANT_VIDEO` keeps its time-driven beat; `ws::serve()` calls `watch.wake_render()` after `media::release` so releasing the lane puts the user's page back. `[test]` `the_remote_only_lane_leaves_the_sensor_untouched`, `the_remote_only_lane_paints_once_per_picture_and_parks_between_them`, `releasing_the_remote_only_lane_puts_the_users_page_back`; `cargo test -p iot-core drivers::media` (14 cases) and `cargo test -p iot-app --lib --no-default-features --features host,localpage render::screen` (53 cases) pass.

`[measured, S3 2026-12-18]` With Playwright feeding only the browser camera for `13` frames over `13.54 s` (`fps=1`), an independent Node HTTPS probe polling `/api/v1/state` every 500 ms got `30/30` 200s (median 310 ms, max 1,915 ms; the probe's 6 timeouts in 62 total samples all fell during page open/first-load handshakes before that window) and the preview was `320×240 readyState=4`; after both lanes ran together and were released, reopening the device camera delivered fresh canvas frames within 1.2 s; the serial log had no panic or stack overflow. The device camera itself kept producing frames once the `/ws/video` binary callbacks were restored (`320×240` canvas, `68,799/76,800` lit pixels, brightness sum changed over 1.2 s).

## The chroma bug was byte order; the grey picture is the room

`[measured, S3 2026-12-15]` The garble (salt-and-pepper colour blocks with no objects in them) came from the two bytes of RGB565: `rgb565` used `from_be_bytes` for the high-byte-first sensor output, while `blit_gray565`, which sends the browser's frame back to the panel, used `to_be_bytes`. The pair looks symmetric and is not: it swaps the high and low bytes, which turns colour into noise. `[test]` `the_sensors_high_byte_is_the_red_half` (`0xf8 0x00` must be pure red; read the other way it is dark blue-green), `the_browser_picture_reaches_the_glass_in_the_panels_byte_order` (a `0x11` nibble widened with the high byte first), `a_five_six_five_picture_decodes_to_the_colour_it_carried` (red left, blue right, each decoded above `120` and beating the other channel by 60).

With that fixed the picture has real structure and can still be grey — that is the scene, not the chain. `[measured, S3 2026-12-15]` In one session, `[CAM] colour: gain 0x55, awb r/g/b 0x4f/0x40/0x7d, saturation auto 0x40 cb/cr 0x30/0x30`: the global gain `0x55` has left the unity value `0x40` (the AEC is moving), the blue gain `0x7d` is ≈1.95× (warm light, the AWB is compensating), and saturation `0x30` against a unity of `0x20` is 1.5× (it has not been turned down automatically). So "grey" is this dark, nearly colourless scene, not an AEC or saturation that is off. The read goes through `read_colour()`: page 2 for the auto saturation and Cb/Cr, page 0 for the gain and AWB, and it has to hand the part back on page 0 because the window writes live there; `[test]` `the_colour_registers_read_back_across_their_two_pages` pins that round trip.

The `iot-tool media video` verdict changed with it: `colour` (mean chroma) and `seam` (block seams) misjudge a dark scene, so they are printed as numbers only. What fails the run is `colour-over-brightness` — the share of neighbouring pixels whose chroma steps while their brightness barely moves. In a normal picture colour follows the light; with the byte order wrong every pixel walks through colour. `[measured]` bad frames 9.5–13.7%, good frames (including very dark ones) 0.0%, and anything above `0.04` fails; `[test]` `a_picture_moves_its_colour_where_it_moves_its_brightness` / `colour_that_steps_at_every_pixel_reads_as_a_swapped_sample`. At `luma < 24` the tool says in so many words that the picture is too dark to judge colour, instead of treating low brightness as a defect.

## Streaming uplink settings (2026-12-23)

`[measured, S3 build of that round (old fixed-rate model)]` The device camera streams 320×240 colour JPEG, quality 80, `CAMERA_MIN_MS = 320`: `media video --secs 8 --fps 3` gives 24 frames / 3.00 fps steady, frame mean 11,401 B (10,967–12,675 B; another static scene 7,673–35,433 B, all within the then-40 KiB ceiling), frame interval 333 ms mean / 583 ms max, 0% chroma outliers; `--fps 2` gives 12 frames / 6 s = 2.03 fps, matching the requested beat. Browser uplink then changed to 320×240 JPEG with a 2 fps ceiling. From 2026-12-24 this became the resource-tier/budget model (see the closing section); these numbers remain as historical comparison, and see the same-dated section in `https-ws.md`.

## Selectable JPEG output presets (2026-12-23)

`[test]` Device output geometries are `160×120`/`256×192`/`320×240` (all multiples of 16×8, JPEG 4:2:2 MCU aligned), quality clamped to 30..100 (UI choices 40/60/80/100, defaults 80 device and 60 browser), a 256 KiB per-frame ceiling, and format selectable between 4:2:2 colour and single-component grayscale; `encode_jpeg565_scaled` scales from the fixed 320×240 sensor frame to the chosen geometry, and grayscale writes DQT/SOF/SOS single-component headers. `publish_remote_jpeg` accepts the same set of uplink geometries, decodes into the shared RGB888 work area and nearest-neighbour scales to the 320×240 panel RGB565; grayscale JPEG takes the same path. The `media video` probe explicitly requests the device defaults (320×240, quality 80, colour), and camera settings reset when the `video` lane is released so the previous session's choice does not stick to the next one.

`[measured, S3 final build]` Switching the `0x13` output live: `160×120` grayscale q40 single-component about 1.05–1.14 KB/frame, `256×192` colour q60 three-component about 3.7–4.8 KB/frame, `320×240` grayscale q40 about 2.6–3.0 KB/frame and colour q80 about 9.6–10.2 KB/frame (same live scene); illegal geometry `200×150` is ignored, geometry stays at the previous preset while the format field in the same message still applies. Under the then fixed-rate model `CAMERA_MIN_MS = 320` still capped the device uplink; from 2026-12-24 this became the resource-tier/budget model (see the closing section), and smaller resolutions only reduce encode/decode and lane bytes without changing the tier semantics. Browser uplink alternating `160×120` colour and `256×192` grayscale JPEG keeps the lane open; the final picture on the glass has not been confirmed by eye.


## Camera speed-up, resource tiers and footer leak fix (2026-12-24)

`[measured]` With the power-on table's `0xfa` written as `0x00` (divide_by = 0), the full screen runs at about 10 fps (see above); `PIXEL_CLOCK_HZ` stays 24 MHz, since 20 MHz prevents the PLL from locking. The speed-up leaves the read window and field of view alone: ratio 5 still reads the 1616×1208 window and outputs the full-view 320×240, with the reset log `[CAM] sensor reports 320x240 out, read 1616x1208 at 0,0 ratio 5:5`.

`[test]` The camera streams now use the board-neutral `ResourceTier::{Low, Medium, High, Unlimited}` (IDs `low`/`medium`/`high`/`unlimited`, default `medium`) and `StreamBudget { bytes_per_second, work_ms_per_second }`, with no fixed fps ceiling or `fps` request field: the ledger accrues over time, charges actual JPEG bytes and encode/decode time, admits the next frame only once both balances clear, always admits the first frame, caps positive credit at 1 second, and `Unlimited` sets no software budget. `/ws/video`'s `videoTier`/`remoteTier` select the device-stream and browser-uplink tiers separately (unknown IDs ignored, absent fields keep the current value); `iot-tool`'s `--tier` and the UI's two selects (`Device resource tier`/`Uplink resource tier`) carry only tier IDs/names and promise no actual fps; the UI removes the fps control, display and `DEVICE_FPS_MAX`/`UPLINK_FPS_MAX`, while `MediaOptions`/`VideoAsk` carry `videoTier`/`remoteTier`. Browser and tool send on a fixed 100 ms probe cadence, and the device-side `upload_budget`/`StreamLedger` refuses over-budget frames. BSP `S3_BUDGETS` (same as `DEFAULT_BUDGETS`) calibrates: device stream `low` 5,000 B/s + 60 ms/s, `medium` 10,000 + 120, `high` 18,000 + 200; uplink `low` 4,000 + 50, `medium` 8,000 + 100, `high` 16,000 + 200; `Unlimited` is unconstrained. Tests: `tiers_round_trip_their_ids_and_the_unlimited_tier_has_no_ceilings`, `the_first_frame_is_allowed_and_a_later_one_waits_for_its_debt`, `both_budget_axes_gate_and_unconstrained_axes_are_ignored`, `unused_credit_is_capped_at_one_second_and_cannot_bank_idle_time`, `a_zero_charge_still_waits_for_the_measured_work_axis`, `a_media_message_selects_each_direction_tier_independently`, `the_camera_requests_carry_only_the_selected_tier_id`, `the_remote_probe_uses_a_fixed_neutral_cadence`, plus UI `offers resource tiers and probes the uplink at a neutral cadence`, `gives each camera direction its own resource tier`.

`[measured, S3 final build, 320×240 colour JPEG quality 80, bright scene luma 92–94]` After a reset, `iot-tool media video --secs 8 --tier ...` measured the four tiers in order:

| tier | frames / observed fps | JPEG mean (range) | interval mean / max | colour-over-brightness |
| --- | --- | --- | --- | --- |
| `low` | 4 / 0.49 fps | 10,661 B (9,265–11,602) | 2,039 / 2,078 ms | 0% |
| `medium` | 9 / 0.98 fps | 11,513 B (11,218–12,217) | 1,022 / 1,265 ms | 1% |
| `high` | 15 / 1.77 fps | 11,430 B (11,332–11,670) | 566 / 692 ms | 1% |
| `unlimited` | 31 / 3.87 fps | 11,437 B (11,317–11,691) | 259 / 515 ms | 1% |

Observed fps is only a measurement, not a promise for any tier; actual pacing follows the charge of frame bytes and encode work against the budget. Browser uplink concurrency and the fixed 100 ms probe cadence's inbound-load limit are in the same-dated section of `https-ws.md`.

### The footer leaking into JPEG

`[measured]` The symptom was the device UI status band (clock, `CAM`, waveform, …) intermittently appearing in the bottom ~12 rows of the JPEG when the browser viewed the device camera. Mechanism: ESP32-S3 internal DRAM is not D-cached (`soc_internal_memory_cached = false`), so the cache invalidate/writeback `FrameRing`/`SpiDma` perform on the internal-DRAM frame buffer is a no-op; the panel and camera share the 153,600 B `FRAME_ARENA` in internal DRAM (`RING_FRAMES = 1`), and the 320×12 = 7,680 B below `CONTENT_BOTTOM = 228` are exactly the last two 3,840 B descriptors of the 40-chunk ring. The old `screen/camera.rs` stream branch called `paint_footer` on the bottom 12 rows even when `FrameAdvance != Fresh`, racing the sensor's DMA filling those last two descriptors; the next `Fresh` encode read pixel by pixel from the shared buffer and shipped the freshly written footer inside the JPEG.

`[test]` The fix extracts "never write the footer while capture is active" into `iot-core`'s `CapturePass::{Running, Gated { readout, touched }}` and `footer_safe()`: `CameraFeed::capture` returns `Running` while waiting for a sensor frame, and `Screen::paint_camera`'s stream branch returns immediately on `Running` without calling `paint_footer`; only a `Gated` pass after `gate()` may paint the footer, while the `Fresh` path gates the clock before encoding and publishing and a timed-out gate also returns `Gated { touched: true }` to force restoration. Regression test `a_running_capture_forbids_writing_the_footer_into_the_dma_buffer` pins that `Running.footer_safe().is_none()` and only `Gated` may paint. Since 2026-12-30 the panel strip and camera ring are separate storage, `paint_footer` writes only the panel strip, the `CapturePass` gate stays, and `touched` is `false` on surfaces with a separate ring.

`[measured]` Leaking old-firmware frames showed bright pixels in the bottom 12 rows (max 255, adjacent-pixel edge 20.5); on the 2026-12-24 final build, every saved frame across the four tiers had its bottom 320×12 (y = 228..239, bright scene) checked: max 209.8–232.0, mean 77.3–111.7, edge 2.48–4.54, with no footer text or icons. The local status band still updates on `Gated` passes through `paint_footer` (the existing `FooterPrint`/`footer_damage` logic and tests are unchanged).

### Quality 100%, the 256 KiB frame ceiling and the WebSocket large-frame fix

`[test]` The quality range opens from 30..80 to 30..100, with UI choices 40/60/80/100 while the defaults stay 80 on the device and 60 in the browser. A worst-case 320×240 colour 4:2:2 quality-100 random-noise frame encodes to 203,602 B on the host, above the rejected 128 KiB candidate; therefore `CAMERA_MAX_BYTES`, `REMOTE_JPEG_MAX`, `UPLINK_JPEG_MAX` and both WS send/receive frame buffers use 256 KiB (262,144 B). The test `a_full_size_quality_100_frame_fits_the_camera_cap` encodes 320×240 random RGB565 and asserts the quality-100 frame is >128 KiB and ≤256 KiB so a later cap shrink cannot silently drop full quality again.

`[test/measured]` The first quality-100 run on hardware closed the device-stream WS. The cause was in `web/ws.rs`: for a body >65,535 B `frame_in_place` returned `None`, so `stream_video` ended the session (quality-80 frames, at most about 35 KB, never reached it). The fix raises `FRAME_HEAD` from 4 to 10 and makes `frame_in_place` and `send_split` use RFC 6455's 64-bit length (127) format for payloads >65,535 B; `web::ws`'s `a_frame_is_laid_out_before_its_body_in_one_buffer` covers the 10-byte header and full payload of a 65,536 B frame.

`[measured, S3 final build, unlimited tier, 320×240 colour JPEG quality 100]` After the fix, 10 s produced 17 frames with JPEG bytes min 62,869 / mean about 90,291 / max 189,512 B (all <256 KiB), mean interval about 515 ms and first frame at 1,613 ms; saved frames all decoded as 320×240 three-component baseline. The scene is very dark (luma about 10/255), so frame sizes stay below the random worst case of 203,602 B; quality 100 still charges each frame against the `StreamLedger` tier budget and promises no actual fps.

### Sensor-reset self-recovery from a capture stall

`[measured log]` During a stall the serial log showed `[CAM] no descriptor completed in 420 ms, stalled at 0 of 40, peripheral running (re-arm 95..101)` followed by `media: no camera frame reached the lane`. The old path only called `rearm()` on the DVP chain while the sensor itself produced no frames; it must run a soft reset and the complete power-on table on the powered part.

`[test]` `SensorStart` gained `recover`; the S3 board implementation calls `Gc2145::reinit` (sets `running = false`, then re-runs probe, soft reset and the whole `POWER_ON_REGS` power-on table), rewrites the window/mirror and reads back ID, geometry and colour. After a `STALL_MS = 400 ms` timeout, `check_stall` calls `recover()` under a `SENSOR_RETRY_MS = 5_000 ms` cooldown: success clears fault/geometry and calls `rearm()`, failure sets `ready = false` and the fault for the page to retry; a frame-number advance (`pick.finished > self.finished`) clears the cooldown. `reinit_replays_the_reset_and_power_on_table_on_a_running_part` pins that the reset precedes the replayed power-on table and the part ends at RGB565.

`[unverified]` This round's hardware run covered normal streaming and continuous quality-100 frames, not a re-induced real stall to observe `[CAM] sensor reinitialized after a stalled stream` / `sensor did not recover from the stall`; the recovery path is currently covered by the `Gc2145::reinit` unit test and code review, and triggering a real stalled stream on the bench remains to be done.

## 160×120 source + separate 38,400 B ring + panel strip (2026-12-30)

`[test]` The camera source is now **160×120 RGB565** with `FRAME_RATIO = 10`: the read window still covers the 1600×1200 array (160×120 is a 1/10 decimation of 1600×1200, so arithmetically it does not crop the field of view), `FRAME_BYTES = 38,400 B`, `RING_FRAMES = 1`, `RING_BYTES = 38,400 B`, and the ring has 10 descriptors of 3,840 B each. The board's `boards/lckfb_szpi_esp32s3/camera.rs` pins `FRAME_WIDTH/HEIGHT × 2 == panel 320×240` with compile-time assertions; `FRAME_ARENA` is a separate 38,400 B internal-SRAM static, which the panel no longer shares. The sensor's `set_window(160, 120, 10)` geometry and picture are **pending hardware validation** (all earlier 320×240 ratio 5 measurements remain as historical reference).

`[test]` The panel now uses `PANEL_STRIP` (320×24×2 = **15,360 B** internal SRAM) in `boards/lckfb_szpi_esp32s3/mod.rs`, with `BAND_ROWS = 24` and 10 bands per frame; `Screen::new` accepts any whole-row strip and asserts `len % stride == 0 && len / stride <= height && len > 0`. `ScreenSurface::flush_frame` calls `ScreenPainter` band by band with `ScreenTarget.band_top` naming the current band; `Screen::paint_camera` queues a pending frame and `flush_pending` scales the 160×120 source 2× into the current 320×24 strip with `scale_rgb565_into_band`, overlays the readout/footer, and sends it through ST7789 `write_band` with damage clipped to the band window. Together the two static regions are 53,760 B, 99,840 B less than the old 153,600 B.

`[test]` On a strip target `paint_measured` skips whole-frame clear/set_damage and repaints each band in full from the ground; `AppPainter` commits `last`/`print`/`layout`/`footer` only on the last band and makes `flush_pending` decide the send region from the same whole-frame-level damage on every band. The scroll path does no `scroll_blit` (`Source::Diff` + `scroll_damage`'s `ship` set); whole-frame host/offscreen targets keep the old scroll blit. On strip targets `RemoteOutput` lazily allocates a full frame and aggregates bands before delivering to capture/remote (camera resources prefer the raw sensor pixels), so a single band is never mistaken for a whole frame.

`[measured, local build verification 2026-12-30]` The new static sizes are confirmed in the linked image: `moon run iot:tool -- elf symbol FRAME_ARENA` reports `+0x9600` (38,400 B) and `PANEL_STRIP` reports `+0x3c00` (15,360 B); `moon run iot:tool -- elf stack` reports a 165,656 B main stack, a 57,344 B floor and 108,312 B headroom (the old 153,600 B layout had 65,328 B / 7,984 B headroom). Linking passes (`moon run iot:image-s3`, App/part. size 5,793,776/6,291,456 B); `moon run iot:check-s3`, `iot:check-c6` and `iot:check-host` pass, and `cargo test` passes: iot-core 168 + 10 integration, iot-app lib 820, test-bsp 112, test-nopage 222. **This is not a bench measurement**: hardware frame rate/picture/strip SPI timing, the 160×120 ratio 10 view, and the real `camera-probe` output have not been re-measured and await the next flash.
