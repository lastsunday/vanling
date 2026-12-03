+++
title = "Camera Implementation Record"
weight = 30
sort_by = "weight"
[extra]
source_file_hash = "2c8db32c2612a8c6c9be337551278c3a28dbc0b7"
translated_at = "2026-12-03T15:07:32Z"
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

`[measured]` With `0xfd` (bit 0 row scalar, bit 1 column scalar) turned on, the frame rate goes 5→10 fps with every other register unchanged. But the picture is **narrower** than the decimation path it replaced: `0x95`–`0x98` name a rectangle of the read window, and a 320-wide rectangle over 1616 wide is a fifth of the array in both modes.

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

## The 150 KB ring is the panel frame buffer

`[measured]` In the product these 150 KB are now **the panel frame buffer itself**. `FRAME_ARENA` (formerly `FRAME_RING`) is unconditionally in `.bss`, `camera` has been folded into the board feature, and `--gc-sections` can no longer drop it — the 150 KB went from "whatever a link-time GC decides" to a link-time fact. `cargo check` does not link and `check-s3` cannot see it; only `moon run iot:image` / `build-s3` can falsify it.

What is saved is the per-frame 150 KB memcpy (about 4.5 ms each), not DRAM: the panel's former `Vec` became this static arena, the same size, so `.bss` grows by 14,336 B net. The difference is in CPU time and ownership coupling.

## The camera fills the whole screen, with the readout inverted over the picture

`[test]` (compile-time assertions) The camera picture is the panel's whole frame: `dvp::FRAME_WIDTH/HEIGHT` are the panel's 320×240, and `RING_BYTES` equals `FRAME_ARENA`'s 153,600 B; the page no longer keeps a black band at the top. The sensor's `set_window(320, 240, 5)`: a 1600×1200 read window, registers read back as 1616×1208, output 320×240; the descriptors slice a whole frame into 40 chunks of 3,840 B each, 32 B aligned.

`[measured]` Full-screen `[PROBE] painted` reports 10–11 new frames every 2 s at `691`–`844 KB/s`, i.e. **5.0–5.5 fps**; the product booted straight into the Camera page measures `11 repaints in 2119 ms`. The picture has been confirmed by eye: a full-screen 320×240 with the readout inverted over the picture and no black header.

`[test]` While the Camera page is up the panel refuses CPU fills (`FrameOwner::Camera`); the camera path writes the readout into the same frame after `advance` reports a frame and before the next re-arm, then ships the whole frame; the DMA is idle at that point. The fingerprint is folded over the whole frame before any glyph is drawn, so the readout does not make the fingerprint change every frame.

## The band scheme: implemented, reverted

`[measured]` The camera was once shrunk to the panel's bottom 120 rows (320×120, 76,800 B, 20 descriptors), with the top left for the black ground and readout; the sensor's `set_window(320, 120, 5)` read 1600×600, vertically centred — a wider strip of the array, not a crop of the old picture.

The band gave **9.5–10 fps** (each frame halved, the byte rate almost the same as the full screen), and entry gap of about 100–105 ms. `[as-reported]` It was reverted before the picture quality could be confirmed by eye. It was reverted because the product wants the full screen: the band was an 8:3 strip and pushed the FPS badge to row 4. The numbers above are only the "frame size decides frame rate" comparison, not current product values.

## The descriptor TX list once ate the main stack

`[measured]` After the full-screen change grew each frame from 76,800 to 153,600 B, the product hung at speaker bring-up. The root cause was the second argument of `dma_descriptors_chunk_size!` (the TX total size): passing `RING_BYTES` statically allocated an extra, unused TX descriptor list (484 B). The camera only receives; after the full-screen growth the main-stack region fell from 66,360 B to 65,848 B, and speaker initialisation ran out.

With the three-argument `dma_descriptors_chunk_size!(RING_BYTES, 0, CHUNK_BYTES)` the TX list is 0 and the main-stack region returns to 66,360 B. Like `RING_BYTES`, this is a link-time fact that `check-s3` cannot see.

`[test]` `CHUNK_BYTES` stays 3,840: 7,680 trips esp-hal's `chunk size must be <= 4095` (the descriptor size field is 12 bits), so a whole frame can only be 40 chunks.

## The pixel clock cannot be changed; the frame-rate ceiling comes from the data volume

`[measured]` `PIXEL_CLOCK_HZ` is fixed at 24 MHz: at 20 MHz the sensor PLL does not lock, and from then on it **continuously outputs frames that are perfectly framed but entirely noise** — every register reads back fine, and only the eye sees the speckle.

`[measured]` The frame rate is **not** locked by AEC exposure: `sensor exposure 486 lines` against a full-frame readout of about 1200 lines, so the exposure sits below the window. rockchip's frame-rate steps (`0x27`–`0x2e`) are written in the power-on table (page 1, written twice); exposure is read from page 0's `0x03`/`0x04`, and the power-on table's values `0x04`/`0x62` = 1122 lines.

`[measured]` The frame rate is pinned by the data volume: the full screen's `691`–`844 KB/s` is exactly 5.0–5.2 fps, and 153,600 B/frame is precisely that number; the band's 76,800 B/frame measured 9.5–10 fps — **the byte rate did not change, and the frame rate doubled only because each frame was half the size**.

The datasheet formula `Ft = VB + Vt + 8` gives 11.9 fps, **2.29×** off the measured 5.2 fps (an equivalent line clock of ~10.5 MHz). The blanking reads exactly as the power-on table wrote it, so the gap is **not in the registers**; either the formula does not hold for this revision, or `0xf7`/`0xf8` (PLL mode) leave the real line clock out of step with `PIXEL_CLOCK_HZ`. **Not located.**

**Conclusion**: going faster means a smaller readout window (the same switch as field of view) or a different chip. **No register knob is orthogonal to field of view.**

## The frame buffer's holder is one value, not two flags

`[test]` The panel and the camera share a 153,600 B frame buffer, so exactly one of them may be writing it. This was once recorded as two flags ("is the camera running" + "does the CPU have a colour waiting"), which yields a combination that cannot exist in this domain: the camera running **and** no colour waiting.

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

`[measured]` Under a single buffer the first frame has to wait for the DMA to fill the whole frame, so there is a fixed gap between the triple-tap and the picture appearing: full screen 5.2 fps ⇒ about **192 ms**; band 9.5–10 fps ⇒ about 100–105 ms (derived from the frame rate).

The response is a transition frame: on the frame the page is entered it paints `CAMERA WAIT / ----`, rather than leaving the previous page's colour (the original implementation left the previous page frozen on screen, which looked like a hang). **This is mitigation, not removal** — the gap's length is set by how long the sensor takes to produce a frame. The transition frame also skips the fingerprint computation (at that moment the buffer holds a fill colour).

The gap cannot be shortened through the frame-rate steps: the frame rate is this sensor's physical ceiling at the current readout window. **The current full-screen Camera page's ~5.2 fps preview is not an intermediate state waiting to be optimised.**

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
