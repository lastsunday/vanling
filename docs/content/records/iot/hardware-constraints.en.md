+++
title = "Hardware Constraint Record"
weight = 20
sort_by = "weight"
[extra]
source_file_hash = "a95b00c474f01ad013d9c44f8808d3f58eda10e9"
translated_at = "2026-12-31T03:43:44Z"
+++

<!-- doc-audience: ai -->

# Hardware Constraint Record

The current constraints and pitfalls `apps/iot` has felt out on real hardware. **AI-produced, not human-reviewed** — see the [parent note](@/records/_index.en.md).

Each judgement is marked with its basis: **`[test]`** a matching unit test, **`[measured]`** a hardware measurement with a reproduction, **`[as-reported]`** not reproduced, kept only for the record.

## No power management yet, so no clock-source lock — but the order cannot be reversed

`[as-reported]` ESP-IDF's `esp_pm` expresses power demand with three **recursive** locks: `ESP_PM_CPU_FREQ_MAX`, `ESP_PM_APB_FREQ_MAX`, `ESP_PM_NO_LIGHT_SLEEP`. Two facts that will collide in future:

- **During light-sleep peripherals are clock-gated and raise no interrupt**, so any driver relying on peripheral interrupts must hold `NO_LIGHT_SLEEP`. This board's DVP capture chain and I2S capture/playback chains all rely on DMA and fall under this.
- `REF_TICK` / `XTAL` / `RC_FAST` are not affected by APB downclocking.

The current firmware has **no PM configuration at all** (no light-sleep, no `esp_pm_configure`, no `WFI`); the feed task is on its own `InterruptExecutor`, and executor contention is settled structurally. **Not implementing locks is right**: adding two locks with no holders is dead code, and a deadlock is harder to diagnose than dead code.

To add light-sleep there must first be a reference-counted lock, held at minimum by:

| Holder | Why |
| --- | --- |
| Playback feed | its existence is the clock source; stopping it stops the codec's master clock |
| Capture chain | a completed DMA releases the ring, and a gated DMA means the ring is never drained |
| DVP capture chain | same, and its repair poll lives render-side |

`InputSource::set_demand_collecting` is already this shape (a device being off cannot be learned from the next poll), the wiring point is right, and only the lock itself is missing.

## One shared MCLK

`[measured]` The capture and playback codecs hang off the same MCLK / BCLK / LRCK. If each declared an independent clock, they could differ by a few Hz with **nothing reporting it**: the panel meters the capture correctly, while the speaker runs slightly sharp.

`[measured]` **Which unit drives that pair of pins has been tried both ways, and both are broken**:

| Who drives | Transmit side | Capture side |
| --- | --- | --- |
| Capture unit | continuous crackle | normal |
| Transmit unit | normal | constant full scale + dead flat waveform |

So **the transmit unit drives the pins and capture is forced subordinate**; the direction is not interchangeable. In code, `shared_tdm_config`'s `with_signal_loopback` **is the only misleading name**: it does not pass samples across units, it only shares the clock.

`audio::tdm_config` and `audio_out::shared_tdm_config` are **two copies kept deliberately**: the two features are independent (a board with only a speaker and a board with only a microphone both really exist), so neither half may own the shared answer. The capture-side copy must disable subordination — with no transmit unit there is no master.

## The microphone front-end's DC-blocking write order

`[test]` Each ES7210 input pair's DC-blocking filter occupies two registers that differ only in bit 5 (`0x0A ^ 0x2A == 0x20`), and the corner is the only field they share; MockI2c's write-order trace guards this order.

Registers are named by **the bit they carry**, not by stage: the datasheet is "Everest Semiconductor Confidential", the bit definitions point at a non-public guide, and the two driver families do not even agree on names (`esp-bsp` calls `0x22` HPF2, `esp-audio-dev` calls it HPF1).

`[measured]` Swapping this pair **is not cosmetic**: it raises the silence noise floor. The write order follows the reference driver, not an undocumented stage order.

## 0 dBFS = 102 dB SPL

`[as-reported]` Calibrated on 2026-09-28 against speech at 30 cm: noise floor 66 dB SPL, peak to 80. Not reproduced this time.

Derivation chain: ES7210 full scale is AVDD/3.3 Vrms, which under `ANALOG_POWER_RUN` is 1.0 Vrms; ZTS6216's −38 dBV/Pa is 12.59 mV/Pa, through `GAIN_30DB` to 397.8 mV/Pa at the converter — full scale 2.51 Pa, which against 20 µPa is 101.98 dB.

**Recalibrating** (changing capsule or gain step): set `CAL_SPL_LOG` and speak at the same distance. These numbers stay in code comments because they decide the reading; changing a value must change both here and the code. Why the core side takes the offset as a parameter is in the [audio record](@/records/iot/audio.en.md).

## Main task stack capacity

`[measured]` Current values (`vanling`, reading ELF symbols after `moon run iot:build-s3`):

`[measured, 2026-12-30, 160×120 ring + double strip build]` Current values (after `moon run iot:image-s3`, read with `moon run iot:tool -- elf stack`):

```
main stack: 149,944 B (0x3fcc4d58..0x3fce9710)
floor:      57,344 B
headroom:   92,600 B
```

Static sizes measured with `moon run iot:tool -- elf symbol`: `FRAME_ARENA +0x9600` (38,400 B), `PANEL_STRIP_A/B +0x3c00` (15,360 B each); the three regions total 69,120 B, 84,480 B less than the old 153,600 B whole-frame arena, and the main stack widened accordingly; boot logs measured `[DISPLAY] stack peak 45565 B of 149944 B` on the Menu first-frame path. The old 153,600 B layout (`[measured, 2026-12-14, esp-hal 1.3 + esp-bootloader-esp-idf 0.7.0]`) had `_stack_start_cpu0 - _stack_end_cpu0 = 65,328 B`, 7,984 B headroom and a 29,336 B boot peak; **the worst render peak across all pages has not been re-measured page by page**. The Audio page once crashed on this stack (the exception's `A1` fell below `_stack_end`) and its peak under the old span was 38,152 B; it has not been re-measured since, so **the Audio page is the next thing to watch**.

- `esp-hal`'s `stack.x` puts the stack top at the end of `dram_seg`, `dram2_seg` is unclaimed, and `crates/app/linker/esp32s3-main-stack.x` joins it up, so the stack spans two contiguous blocks.
- `_stack_start_cpu0` sits `ROM_BOOT_STACKS` below the upper edge of `dram2_seg`: the ROM's PRO/APP boot stack must not be pushed into by the main stack. Missing this block yields the wrong conclusion that "ring in `vanling` must region-overflow". `esp-bootloader-esp-idf 0.7.0` moved the upper edge of `dram2_seg` from `0x3FCED710` down to `0x3FCEB710` and changed `ROM_BOOT_STACKS` from `0x4000` to `0x2000`, which is why the span fell from 91,928 B to 65,328 B (`_stack_start_cpu0` unchanged).
- `check-s3` only type-checks and does not link; **a static quantity hitting the main-stack assertion is only visible to `build-s3` / `iot:image`**.

### A large value carried by value into a future is copied three times

`[measured]` `Board` is passed by value into `main`'s future, and the future lives in the `__embassy_main::POOL` static pool, so **however much is inlined in fields, that much more static quantity**. After boxing the S3 `Screen` (2,712 B) and `Option<Es7210Rx>` (9,168 B), `Board` drops from 12,112 B to 240 B, POOL shrinks by 35,616 B (≈ 3 × field size: construction, `take_*` temporary, landing each one), and the main-stack wall widens by 35,616 B. **A large value carried by value only needs boxing once.**

### The panel SPI copy buffer must stay, but only needs 128 B

`[measured]` `SpiDma::write` judges an **internal DRAM slice** as `InPlace`, so an internal-DRAM strip slice (15,360 B) and on-stack commands go straight through (the old whole-frame 153,600 B frame did too); only a **constant slice rustc promoted to `.rodata`** (`&[0x01]`) lands in flash, which DMA cannot read, and goes through the copy buffer. Deleting `with_buffers` gives `board init failed: Spi(DmaError(BufferTooSmall))` directly — the software reset's `&[0x01]` is exactly that kind of constant. The buffer is sized by "longest command argument": two 64 B, 128 B total (previously two 4 KiB, wasting 8,088 B of main-stack wall).

### Async DMA cannot be used with a heap future

`[measured]` `SpiDma<Async>::write_async` puts `[DmaDescriptor; …]` in the coroutine frame, while this repo's futures are all `Box::pin`ned to the PSRAM heap, so a real write panics:

```
panicked at ... unwrap of DescriptorSet::new(descriptors) failed: UnsupportedMemoryRegion
```

The descriptors must land in internal DRAM, which a boxed future on the heap cannot provide. So the driver stays `SpiDma<'static, Blocking>`, `write_frame` becomes async and chunks by 32 controller rows = 15,360 B, yielding `yield_now().await` between chunks; in strip mode `write_band` writes a single 15,360 B band (320×24) directly, clipping the window by `band_top` and damage; the two strips are 15,360 B each. `FRAME_CHUNK_BYTES ≤ 32,736` (esp-hal's private `MAX_DMA_SIZE`) is pinned by a compile-time assertion. `panel_spi` does not connect CS, and chunking only inserts into SCK idle gaps, so the byte stream is identical to one send.

### The second core's stack is cut from the main-stack wall

`[measured]` `Stack<N>` is a DRAM static and cuts an equally sized block straight from the main-stack wall. Currently `PANEL_CORE_STACK = 12,304 B`; the second core's measured peak is **4,780 B of 24,576 B** (Audio page, capture + panel + playback all on), so 12 KiB is 2.5×. Measuring method: paint the stack with `0xA5` (word pattern) then find the lowest complete word, scanning from 512 B above the stack bottom (esp-hal's entry closure stops at the stack bottom); a cross-core repaint will keep the board from booting.

`esp_rtos::start_second_core` hardcodes `FROM_CPU_INTR1`, and the product's `Priority2` speaker feed executor originally occupied it, so the feed moved to `FROM_CPU_INTR2`. The IRAM's DRAM image is 47,396 B (`.vectors` 1,024 + `.rwtext` 14,392 + `.rwtext.wifi` 31,980), and **this repo occupies 0** of it: `#[ram]` appears only once in the whole repo, on a data item. The D-cache has only 32/64 KB steps; 16 KB is rejected by esp-hal's build script.

## `IOT_BOOT_PAGE` must be resolved at build time

`[measured]` Any build with `IOT_BOOT_PAGE` **set** dies while joining the network: the log stops at `joining …`, the exception is `StoreProhibited`/`LoadProhibited`, the PC lands in esp-radio's `os_adapter::free`/`event_post`, `EXCVADDR = 0x3`. Without the variable it connects every time.

The crash is not on the main stack: `THREADPTR` is the radio task's TCB, `A1` is 20,472 B below `_stack_end`. What got corrupted is the radio blob's static quantity, the whole stretch from `sta_con_timer` sitting tight against the main stack bottom. `ESP_HAL_CONFIG_STACK_GUARD_MONITORING = "false"` makes the overrun raise no warning and appear only as "someone else's code crashed".

The difference is pinned to one place: `boot_page()` resolved `option_env!` at runtime at the time (`String` + table lookup); setting the variable grew the main task's poll frame from 21,824 B to 26,384 B, +4,336 B at the connection point, and then it always crashed. The fix is a **compile-time constant**: `const BOOT_PAGE: Page = boot_page_from_env(option_env!("IOT_BOOT_PAGE"))`, a `const fn` stripping whitespace and case; an illegal name is stored separately in `const UNKNOWN_BOOT_PAGE: Option<&str>`. After the fix it matches the product build value for value. `only_a_name_no_page_answers_to_is_reported` pins that only an illegal name warns.

**Constraint**: the boot page stays at compile time — the bench and the product share one stack budget, and the six pages' `main stack` matching to the byte is exactly because the boot page does not take part in runtime layout.

## esp-hal's stack-overflow watchpoint fires spuriously

`[measured]` esp-hal / esp-rtos implement stack-overflow protection on a hardware STORE watchpoint, and the armed window gets pressed by legitimate writes, throwing a level-6 Debug exception that kills the boot (once observed on render's `on_appearance`).

`.cargo/config.toml` therefore disables hardware detection and enables a software canary:

```toml
ESP_RTOS_CONFIG_HW_TASK_OVERFLOW_DETECTION = "false"
ESP_HAL_CONFIG_STACK_GUARD_MONITORING = "false"
ESP_RTOS_CONFIG_SW_TASK_OVERFLOW_DETECTION = "true"
```

The software canary checks the stack-bottom sentinel at every context switch and panics with the failing task's name.

## The face: 12 px bitmap and whole-factor magnification

The face is in `apps/iot/crates/core/src/ui/font.rs`, the table is `crates/core/assets/font/ui12.bin` (486,881 B), cut by `cargo run -p iot-tool -- font` from `crates/tool/assets/fonts/ui12.bdf`. The BDF is TakWolf Fusion Pixel 12px Mono: `zh_Hans`'s GB2312 7,475 glyphs as the base, merged with `zh_hant`'s full Big5 table (13,706 code points), 15,466 glyphs in total; 866 Big5 code points have no glyph upstream and are drawn as □ per `MISSING`. `SIZE 12 75 75`, `FONT_ASCENT 10`, `FONT_DESCENT 2`.

- **Table format `VLF1`**: 32 B header + per glyph code point `u16`, packed metrics `u32`, bitmap offset `u32`, bitmap. Code points sorted, binary search; `Face::glyph/advance/measure/glyphs` is the only entry.
- **Monospaced**: ASCII advances 6 columns, hanzi 12; line height 12, line spacing 13, ascent 10, descent 2.
- **Only whole-factor sizes**: `Metrics::at(size)` magnifies 12 px by `size.div_ceil(12)`; 13..=24 all take 24, 36 takes 36; no 14/20 px. Page titles, buttons and chips use 24, body text and readings use 12.
- **Panel metrics follow the face**: footer 12 lines, content bottom edge 228, margin 10, minimum touch 44 px. `panel.rs`'s `FACE_HEIGHT == LINE` and `the_panel_is_measured_in_the_face_it_draws_with` keep "size changed but layout didn't" out of compile/test.
- **The vector chain has been removed**: 24 px vector body text's first frame was 52–55 ms, 30 ms steady after adding a 69 KiB `GlyphCache`; now 24 px looks up the same table magnified twice, and `vector.bin`, `iot-tool outline` and `ttf-parser` are history.
- **Colour and span**: `Color(u32)` is ARGB32; `Style`/`RunStyle` store only `ColorId` (a 16-slot palette dedup), and `Canvas` src-over's coverage into RGB565 when inking. `Ui::span` is at most 8, and changes only colour/decoration line/background, not line metrics.
- **Static footprint**: one table 486,881 B in flash; the `Ui` declaration arena is heap-boxed in production (`Ui::boxed_*`), made of 256 nodes × 160 B + 2 KB text + span table; `Style` 84 B, `Length` 4 B. The `Ui` size ceiling is pinned at 48 KiB by `a_declaration_fits_the_stack_the_panel_core_was_given`, off the main stack.

## The Text page: two independent scroll regions

`[test]` Long content is split into `WRAP` (mixed Chinese/English wrapped long text, 24 px) and `GLYPHS` (line-by-line 12 px samples), each 306×90 px. The body is 25 lines, 600 px total, scrollable 510 px.

- **Layout does not clamp the offset**: `Style::scroll_area(id)` only names and records the rectangle and scroll distance; clamping and spring-back stay in the page's `ScrollState`.
- **Scroll frames: ink only the narrow strip, screen the whole box**. `AppPainter` compares the previous frame's offset, `memmove`s the existing pixels and computes two `FrameDamage`s. The ink set contains only the narrow strip entering the viewport, the header reading and the thumb; the screen set hands the whole scroll box to `St7789` — the panel is GRAM, and writing only the narrow strip leaves the rest of the box at the content from when the drag started. **A debug badge once disabled this whole path**: `keeps_frame` returned false as soon as it saw an overlay, and the product image repainted the whole frame every frame (drag ~35 ms/frame, about 20 fps); now the badge only adds the bottom 320×12 footer to both damages.
- **The first version that wrote only dirty rectangles blacked the panel**: `write_rect` sent `0x2C` and then called `write_chunk` directly, while `write_chunk` does not touch DC — `emit_command` with no arguments leaves DC low, so the whole pixel block was sent to the ST7789 as commands; coverage/red/accent inevitably contain `0x01` (SWRESET) and `0x28` (DISPOFF), and the panel resets and is never initialized again. DC is now raised by `write_chunk` itself.
- **Finding the region by the press point on lift permanently holds a region**: a finger presses outside a box and drags inside, `Drag` claims it, and on lift the press point is still outside, so `Release` returns `None` and `drag[slot]` never releases. Now `Release` first takes the area by id from the claimed `drag`, falling back to the press point only if not found.
- **Touch identity pairs by nearest neighbour, slot number only breaks ties**: FT6336's burst carries `Pn_YH[7:4]` slot number (invalid `0x0F`), and a self-capacitive panel swaps two points between samples; `TouchContinuity` pairs all candidates (within 80 px) by distance ascending, first come first served. A lift is confirmed only after 3 consecutive missing samples (about 30 ms); phantom radius 16 px.
- **Discrete intents are not dropped**: when the input ring is full, `Press`/`Swipe`/`Tap`/`LongPress`/`Button` wait for a slot via `IntentBus::send().await`; only `Drag`/`Touch`/`Motion`/`ChipGesture`/`Ghost` may be refused — dropping a `Press` loses the whole gesture, dropping a `Drag` is made up by the next sample.
- **Getting moving**: `PageSystem` calls `LocalPage::tick` with a wall-clock delta (0 on the first frame, clamped to `MAX_CATCH_UP_MS = 5·STEP_MS`), no longer a fixed `STEP_MS` — a 52 ms rasterization once made a glide advance only 20 ms.

## A frame's declaration footprint

`[test]` The layout layer keeps no tree: `Ui` accumulates declarations in one `root`, lays out once, inks once. `MAX_NODES = 256`, 160 B per node; the fullest Env page (eight PCF8591 chips) still fits the budget. Production paths heap-box `Ui` via `Ui::boxed_*`, and `a_declaration_fits_the_stack_the_panel_core_was_given` pins it under 48 KiB.

Three refactors that "look like they should be done" and their trigger lines:

- **`ControlRect` is not merged into `ui::Rect`**: the former is panel space (usize, non-negative), the latter layout space (i32, can be negative, 1/64 px). Merging would add casts and lose the non-negative invariant; the duplicated `holds` is only two lines.
- **`Style` is not packed yet**: 84 B; packing sentinels/flags saves about 18 B/Style at the cost of the page's most-written API all going through bit operations. The `Ui` declaration arena is still under the 48 KiB ceiling; **do it when a fourth word is needed**.
- **The face table is not trimmed**: 575,155 B in flash, the image is 28.59%; the wall is static RAM not flash, so only dual-slot OTA or a smaller-flash board needs trimming.

## Numbers must not drive layout

`[test]` The Attitude page once wrote its three-column readings as `grow(1)`: flex's start is the content width, so a change in digit count redistributes column widths and the text jumps left and right. Two layers of fix:

- **Reading rows have a fixed width**: an 84 px `Row` with the ends apart (`page::FIELD`), label on the left and the value right-aligned in a 66 px slot (`page::VALUE`); a wider value keeps its own width instead of truncating. Three columns total 252 px and still fit the 306 px content width.
- **Column widths explicit**: each of the three columns `width(84)`; the dial is `absolute().right(MARGIN).bottom(0)` at the stack's bottom-right, declared after the text.

Two engine gaps were fixed along the way: when a `stack` is stretched, absolutely positioned children get their edges from tight constraints; `inset` used to use `0` to also mean "unset", now `Option<i16>`.

## Derived sizes and touch targets

`[test]` A page's key sizes no longer copy pixels: `FIELD_W = 14 * GLYPH = 84`, `VALUE_W = 11 * GLYPH = 66`, menu `BUTTON_W = (CONTENT_W - 2 * GAP) / 3 = 98`, dial `DIAL = 8 * LINE = 96`, lighting label `6 * GLYPH = 36`, each with a `const assert!` pinning the result on the current panel. `Style`'s `*_len` setters take `Length`, so percentages / dp / rem mean the same as the pixel setters.

`[test]` An interactive node is at least `TOUCH_MIN = 44`: `Switch` / `Checkbox` / `Radio` wrap their original visual size in a 44×44 hit area, `Slider` is 44 high, `TreeView` rows are 44, keyboard keys 44, the `Accordion` header 44, calendar cell height 44, and `Wheel`'s minimum row height is 44. A calendar column may still be narrower than 44 (the height gives the aiming band); the lighting page became a scroll host so its 44 px slider rows do not overflow.

## Painting a frame: layout measured the same text fifty times

`[measured]` Attitude was about 104 ms per frame, Ambient `worst render 92 ms`. Split into `fill`/`layout`/`draw`: `[PAINT] Attitude body 0.70 ms, layout 98.9 ms, finish 102.4 ms` — layout is 97%.

The host counted 2,394 `wrap`s per frame, while Attitude has only 45 text nodes (about 53 per node). The fix is `Node::measured_at: Measured(u64)`, packing the four constraints after `enforce` into one word and returning on a full-key hit; text only hits on width, and a height change re-clamps without re-laying out. `Tree::push` uses `..Node::default()`, and `u64::MAX` is the sentinel.

| Reading (S3, 240 MHz) | Before | After |
| --- | --- | --- |
| `wrap` calls/frame (host) | 2,394 | 41 |
| Attitude `[PAINT]` | layout 98.9 / finish 102.4 ms | layout 3.9 / finish 4.5 ms |
| Ambient `worst render` | 92 ms | 25–33 ms |

The pixel layer was tightened at the same time (the 16-row full-page golden hashes stay unchanged): `draw_glyph` takes the bitmap row by row and skips eight pixels for an empty byte; `fill_rect` computes the span once per row; `draw_text` draws a non-wrapping run directly; `Screen::fill` writes two pixels at a time. Ambient still has 224 `wrap`s per frame and 7 measurements under different constraints (the `grow` cascade); pushing further means changing flex measurement order, not this round. A whole frame also has a 15.36 ms wire floor (153,600 B / 80 MHz); in strip mode it is still 10 × 15,360 B, with about 1.536 ms per band on the wire.

## Panic reset and the watchdog

- **By default a panic only halts**: esp-backtrace's `panic-handler` prints the backtrace and then parks the core in an interrupt-off spin loop. This repo enables `custom-halt` for the dependency, and `custom_halt()` first sets the crash flag and then calls `software_reset()`. **Never enable `halt-cores`**: with both `halt-cores` and `custom-halt` on, the latter does not run, and it does not fail the build.
- **The RWDT is turned off by esp-hal's `init`**, and can only be re-armed at the chip layer: `watchdog.rs` takes `RTC_TIMER` with `Rtc::new(steal())`, and `Rwdt` is stored in a `critical_section::Mutex<RefCell<Option<_>>>`.
- **Armed twice**: `arm_boot_watchdog()` arms at **30 s** before the heap and `Board::new`; `start_watchdog()` tightens it to **5 s** once the coordinator executor is available and starts the feed task. Stage0 uses `ResetCore` rather than `ResetSystem` — the latter resets the RTC domain, and the crash count lives in `store0`.
- **Crash count and safe mode**: one word in `store0`, high 16 bits magic `0x5642`, bit 15 "panicked last time", low 15 bits the consecutive count. Panic, heap/PSRAM/board failures all go through `crashed_reset()`; only a power-on clears the RTC domain, and neither the reset button nor a reflash clears `store0`. **The 5th** consecutive crash reset enters safe mode (the previous 4 retry normally). `[measured, 2026-12-14]` With the count stuck at 5, one `espflash` watchdog reset and one reflash both still entered safe mode; the only ways back to the product path are unplugging the USB cable, or writing `mark_healthy()` before `note_boot()` and flashing once.
- **Whether a boot is healthy is not judged by time**: `Readiness` needs both halves — the first frame `flush`ed on every wired panel, and the network worker building the IP stack, or this build having no radio at all. Only when both arrive does the feed task `mark_healthy()` and zero it. An association failure or DHCP not getting an address **does not** count as a crash.
- **Safe mode still keeps Wi-Fi and a read-only diagnostic surface**: it skips `Board::new`, takes only `WIFI`/`FLASH`/`TIMG0`/`FROM_CPU_INTR0`, and brings the stack up with `try_init_heap()` and `EspStation`. It first tries one station attempt with the stored network; if it gets an address within 20 s it serves diagnostics at the station address; otherwise it opens AP `vanling-safe-xxxx` (192.168.4.1), with read-only text pages at `GET /`, `/status`, `/health`, and 400 for other methods/paths.
- **Safe mode latches**: once `enter_safe_mode()` is set, panic, `crashed_reset()` and heap/board failures all `park_forever()` without arming the watchdog; only a power cycle returns to one normal boot (the reset button and a reflash leave `store0` alone). When the diagnostic path itself panics, the evidence is still there.
- **The feed is an ordinary task on the coordinator**, waking every 1 s; `1 s × 3 ≤ 5 s` is a compile-time assertion. It does **not** cover an independent executor or the other core stuck on its own while the coordinator keeps running.
- **WS2812 writes retry on failure**: the C6's lamp is its only panel, and a write failure used to `expect` every frame (a 5 s reboot loop) and was swallowed; now `RgbLight::set_rgb` returns whether the write landed, `Ws2812RgbLed` returns `false` on failure and keeps the single `[RGB]` warning (with the error), `ColorOutput` commits the dedup colour only after success and sets `retry` on failure, `LampRenderer`/`ScreenRenderer` keep retrying while retrying or steady, and demand switching to Off clears retry to avoid spinning. `[test]` covers rewriting black/theme ground after a failure and resuming dedup after success; `moon run iot:test`, `iot:test-bsp`, and `iot:check-s3`/`check-c6`/`check-host` passed; the C6 lamp turning off after stopping a task was not re-verified on hardware.
- `[measured, 2026-12-14]` Panic → `custom_halt` → reset, five consecutive crashes really entering safe mode, and a reset or a reflash preserving `store0` are all reproduced (see above).
- `[as-reported]` The safe-mode open AP (`vanling-safe-xxxx`) has not been read from a real browser yet: every entry so far had the stored network associate.

## Panel dimensions are compile-time constants

`[test]` Widget geometry is all derived from the passed `Rect` (`Wheel`/`MonthGrid`/`Picker`/`DatePicker`/`TimePicker` each have four sets of size tests). But pages and the render layer still treat the panel as a constant: `ui::panel::{PANEL_COLUMNS, CONTENT_BOTTOM}` is referenced directly by `CONTENT_W`, `page::OVERLAY`, `ScrollAreaView` and the painter, 111 `PANEL_*` occurrences across the repo (27 files). Making one firmware fit a different panel needs `PanelMetrics` threaded through declaration, layout and painter; right now there is only one product target (320×240), **change it here when a new board comes in, don't copy another constant into a page**.
