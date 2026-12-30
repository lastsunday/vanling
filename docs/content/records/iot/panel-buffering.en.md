+++
title = "Panel double buffering: measured, rejected"
description = "A PSRAM staging copy buys +16% frame rate at the cost of core occupancy 40%→84% and a 674 ms frame in the Wi-Fi association window; the real cause was the lamp's breath driving full-panel repaints, now decoupled into `GlassBreath`."
weight = 25
sort_by = "weight"
[extra]
source_file_hash = "90f52dde255bee363795a8cc41365adccbb685de"
translated_at = "2026-12-30T09:29:07Z"
+++

<!-- doc-audience: ai -->

# Panel double buffering: measured, rejected

Whether the panel path in `apps/iot` can overlap painting with the SPI transfer by double buffering. **AI-produced, not human-reviewed** — see the [parent note](@/records/_index.en.md).

Basis tags follow this domain's convention: **`[test]`** a unit test covers it, **`[measured]`** a hardware measurement with a reproduction, **`[as-reported]`** not reproduced, kept only as a lead.

## Verdict

`[measured]` **Full-frame double buffering: not doing it.** The panel stayed single-buffered at the time: the model was a 153,600 B DRAM arena (shared with the camera ring), and a painted frame was posted and awaited directly. Since 2026-12-30 the panel is no longer a single whole-frame buffer; it uses a 320×24 internal-SRAM strip (see "Strip rendering" at the end). The double-buffer measurements and rejection below remain as recorded.

Staging double buffering (the model stays in DRAM, another 153,600 B is allocated in PSRAM, damaged pixels are copied over and posted) buys +16% frame rate (24→28 fps), but `held the executor` goes 40%→82–84%, and the Wi-Fi association window contains one **674 ms** frame (single buffering in the same window is at most 25 ms). The 20 ms of waiting saved is idle; the 13 ms of copying bought is occupancy — only 18% is left for timers and the Wi-Fi worker. `worst write` and the chunk also rise slightly (DMA reads from PSRAM more slowly).

It does not fit in fast memory: two full frames 307,200 B, this board's `dram_seg` has 0 left, and the main stack has only 16,760 B above the task floor. Striped double buffering (16 KB ≈ 34 rows) was not implemented at the time; on 2026-12-30 it landed as two 15,360 B internal-SRAM strips plus planned frames (see "Strip rendering" at the end), giving Widgets a steady 50 fps.

## To raise the frame rate, press paint first

`[measured]` Single buffering: each frame = paint 19–20 ms + wire 15–16 ms. Double buffering can only move the second half and cannot avoid PSRAM; the first half (`fill` only takes 1–2 ms) is the only route that needs no extra memory.

## Partial repaint: the framework computes damage itself

`[measured]` Pages no longer specify repaint rectangles. After layout the framework computes two fingerprints per node: `structure` (node count + kind, rectangle, clip) and `content` (`Style` field-by-field hash, text bytes, self-drawn leaf `state`); the previous frame keeps only `FramePrint { structure, content: [u32; 64], len }` (~262 B, on the stack). If the structure changed, the whole frame; otherwise only the rectangles of nodes whose content changed (intersected with the clip). `Ui::custom_state(style, state, painter)` declares with one `u32` whether the leaf is the same image this time; `Ui::custom` means the pixels are not described, so it repaints whenever the snapshot moves.

- A partial frame first fills the damage back with the ground colour (text is drawn on an inverted ground, so painting the same block twice flips it), then repaints intersecting nodes in tree order, and later-painted cards and scrims cover back automatically.
- Each dialog column declares `Style::cover()` (paint the whole rectangle itself), and the framework skips fully covered nodes on that basis: without it the dialog wheel is ≈35 fps, with it 50 fps. `Picker`'s scrim is still a strip around the card.
- `[measured]` Dialog wheel 45–50 fps, `held` 46%, `worst render` 10–15 ms; inline hour wheel 50 fps, `held` 26–29%, `worst render` 5–9 ms (whole-frame baseline 19 fps / 66% / 36 ms). 50 fps is the ceiling of `STEP_MS = 20`, not a rendering capability. Pixels are point-for-point identical to a whole frame (a test compares partial and whole-frame results).

## Breath repaint: the real cause is not buffering

`[measured]` The trigger of the full-panel repaint is the lamp: `ColorOutput::step` → `Screen::set_rgb` → `fill` + `page_dirty`. Every lamp breath repaints a whole frame (19 ms paint + 15 ms wire); Camera and Network carry their own `ground()` and stay still instead, proving the problem is the ground colour following the lamp. After decoupling, an ordinary page repaints 2–4 times per 2 s with `held` 0–1% (before the change 47–49 times/2 s, 40%).

Screen breathing is now an explicit capability `GlassBreath { period_ms, hue, saturation, min_value, max_value }` (`shared/model/light.rs`). `DeviceState.glass_breath` is the global (alarm) entry, `PageSnapshot.glow` is the page-private entry, and the projection composes them in `FrameSnapshot.glass_breath` (global wins). Default `None`: entering a page or changing the lamp colour lays the still ground once, and `step()` returns `Idle`. Pages with their own `ground()` still fill their own; the alarm breath does not cover them.

Backlight takes only `Backlight` and no longer follows the breath; 0 is fully black. Making the backlight follow lamp brightness was not done: the default boot breath's `max_brightness=80` would press the whole panel to about 72%, and the risk outweighs the gain.

## Reproduction

```sh
IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3
espflash monitor --port /dev/cu.usbmodem1442301 --non-interactive
```

Read the `[DISPLAY] … repaints in … held the executor …%, worst render … ms (fill …), worst wait … ms, worst write … ms (longest chunk … ms)` line printed every 2 s. Pass criteria: `worst write` ≤17 ms, no screen corruption, no 600 ms-class stall in the Wi-Fi association window — the third did not pass, hence the rejection.

With `IOT_LOG_LEVEL` at its default `info`, a window that does not exceed budget prints nothing (`over_budget` only looks at 25% and 20 ms), so an ordinary page having "no lines" is itself a pass signal. The breath's two sets of numbers need `IOT_LOG_LEVEL=debug`.

## Strip rendering: 320×24 double-strip ping-pong and planned frames (2026-12-30)

`[test]` The panel no longer holds a whole-frame buffer: `PANEL_STRIP_A` / `PANEL_STRIP_B` in `boards/lckfb_szpi_esp32s3/mod.rs` are two 320×24×2 = **15,360 B** internal-SRAM strips (ten 24-row bands per frame), and `Screen::new` accepts two whole-row strips, asserting `len % stride == 0 && len / stride <= height && len > 0`; both whole-frame targets and strip targets work. The camera DVP ring is now a separate `FRAME_ARENA` of 38,400 B (160×120 RGB565) and no longer shares the panel buffer; the three static regions total 69,120 B, 84,480 B less than the old 153,600 B. Confirmed in the current linked image (via `moon run iot:tool -- elf symbol`): `PANEL_STRIP_A +0x3c00`, `PANEL_STRIP_B +0x3c00`, `FRAME_ARENA +0x9600`.

- **Double-strip ping-pong**: `Panel`'s request queue holds 2 entries, `Ticket` carries its slot, and `SHIPPED_0` / `SHIPPED_1` are per-slot completion signals; `submit(slot, ...)` / `wait(slot)` wait per slot, so reusing a strip only waits for that strip's previous DMA. `Screen.next_strip` points to the other strip after every submission, so single-band frames alternate strips and painting overlaps the other strip's SPI transfer; camera/footer paths stay serialized on slot 0's `write`.
- **Planned frames and damage-driven scheduling**: a page frame first declares, lays out, and computes the frame-wide `FrameDamage` once in `ScreenPainter::begin_frame`; `flush_pending` only fills/paints/submits strips intersecting that damage and skips untouched strips entirely. The same laid-out `Ui` is reused by every strip through `draw_on` instead of being re-declared per band; across frames `PreparedView` reuses the `Ui` allocation and `Tree` replays node geometry node by node (node count/kind/rect/clip/text and packed `Style` fingerprint), falling back to a full re-layout on mismatch. When the last strip is skipped, `end_frame` commits `last`/`print`/`layout`/`footer`. On strip targets the scroll path does **no `scroll_blit`**: `Source::Diff` repaints every band from the ground, while damage carries the whole scroll-box/header/thumb/toast/footer set.
- **`RemoteOutput` planned mode**: only strip pixels intersecting damage are merged into the full-frame aggregation buffer and delivered in `end_frame`; a newly appearing remote/capture demand or an invalidated frame cache forces a full repaint so stale or zero pixels are never delivered.
- **Tick-side support**: the `Differ` baseline shares `Rc<FrameSnapshot>`, refills it in place each frame, and reuses a spare allocation no renderer holds any more instead of copying several KB of snapshot per frame; `Style::fingerprint` uses a packed-word FNV fold; `Retained::publish_if_changed` compares and updates in place and wakes only on change, so `WebSystem` keeps no `seen` shadow copy; S3 temperature sampling is a non-blocking cross-frame state machine, avoiding the ~50 ms spin every 2 s in the coordinator loop.
- `[test]` Coverage: `a_band_canvas_maps_screen_rows_into_its_own_slice`, `a_band_canvas_clips_clear_and_blit_to_its_rows`, `a_sensor_frame_scales_two_for_two_into_a_panel_band`, `a_same_size_picture_copies_each_band_unchanged`, `a_banded_paint_matches_the_whole_frame_paint`, `a_planned_band_frame_draws_only_damage_and_matches_whole_frame_pixels`, `remote_output_reassembles_banded_frames_before_offering_them`, `remote_output_tracks_planned_band_damage_and_rebuilds_after_a_demand_gap`, `a_page_with_late_style_updates_replays_its_geometry`, `footer_equality_ignores_attitude_noise_below_the_drawn_step`, `an_unchanged_value_is_not_republished_or_woken_for`.
- `[measured]` 2026-12-30 S3 product image (240 MHz), entered Widgets through `POST /api/v1/action {"op":"page","path":"widgets"}` and read four 2 s windows with `iot-tool log s3 --no-reset`: `100 / 100 / 101 / 100 repaints in 2000–2018 ms` (steady 50 fps, the 20 ms pacer ceiling), `held the executor 963–976 ms (48%)`, `worst render 11–13 ms`, `worst wait 0–1 ms`, `worst write 0 ms`, no panic. Temporary tuning probes themselves raised the per-frame cost to ~19–20 ms (~33 fps) and were all removed before this measurement; the numbers above are from the final probe-free build.
- `[unverified]` Real-picture/pixel inspection of the 160×120 ratio 10 camera on the strip path, a long soak, and per-page measurements for pages other than Widgets.
