+++
title = "Input and Touch Implementation Record"
weight = 60
sort_by = "weight"
[extra]
source_file_hash = "67cda3f20201af837742a06d02e74f88cd59debd"
translated_at = "2026-12-03T15:07:32Z"
+++

<!-- doc-audience: ai -->

# Input and Touch Implementation Record

The four polled paths in `apps/iot` — button / touch / motion / capture — plus gesture recognition and the page cycle. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** a unit test covers it, **`[measured]`** there is a hardware measurement with a reproduction, **`[as-reported]`** not reproduced, recorded only as a lead.

The touch path **must be exercised by a hand on the glass** — the FT6336's touch registers cannot be faked from the host — so all the evidence in this section comes from a person plus the hardware together. Reproduction: from `apps/iot/`, flash the default firmware and read `[INPUT] page is now` and `[INPUT] held the executor …` over serial.

## The page cycle is right on hardware; a 2-second window cannot show the page order

`[measured]` One run of 46 transitions: 0 consecutive repeated pages, 0 deviations from the `PageId::ALL` order, and all five pages appeared. `[test]` `every_page_the_board_can_back_is_shown_on_the_way_round` (`core/src/state/mod.rs`) has long pinned the order table on the host, so the value of the measurement is that **the driver, recognition, intent, state and renderer — the whole chain — really advance only one step at a time on hardware**.

`[measured]` One wrong judgement is worth recording: `[DISPLAY]`'s cost report is a **2-second window** and only reflects the page at the end of it. `Ambient → Attitude → Audio` can easily happen inside the same window, and reading "Audio at the end of the window" as "Attitude was skipped" is wrong. **The person was right; the 2-second window was not.**

So `[INPUT] page is now <page>` was added, one line per page change: **print on change, not on operation** (the capture source publishes an `Intent::Operation` every 20 ms), and **print the page name, not the whole event** (an `AudioSample` carries a 200-column envelope, 1.6 KB expanded).

## Of the four polled paths, only capture can be switched off

`[measured]` `[INPUT] held the executor … worst source: …` reports the whole tick, the longest single hold and each of the four paths' worst times. The stable shape is `button 0 ms, touch 1 ms, motion 3 ms, capture 16–20 ms` (folding one sample through capture runs a sixth-order IIR).

- `[test]` The interaction path is off-limits by design (`poll_plan_of` returns `active: true` outright for `DemandKind::Interaction`). Measured floor **10.87%** (every device `Off`, measured at 100 kHz) — all of it button and touch. **A device given nothing still has to answer the button**, so this is a theoretical minimum, not tuning headroom.
- `[measured]` Whatever throttling gives up on the executor is taken by the animation clock: batching motion to 30 s takes the input side from 49.5% to 35.5% and `[DISPLAY]` from 45.3% to 58.5%, with the device total 94.8% → 94.0%. "The input side got cheaper" is not "the device got cheaper".
- `[measured]` The `[DEMAND]` poll side, scaled to the actual cadence, now agrees: default 497_300 against a measured 494_600 (+0.6%), thrift 340_104 against 354_800 (−4.1%); before scaling, thrift reported 40% high.
- `[test]` The capture path may not be throttled (`Es7210Rx::accepts_slower_poll()` answers `false`), because the ring is emptied only by `sample()`. **`capture 0 ms` is not "cheaper", it is "no ring to drain"** — see the failure chain in the [audio record](@/records/iot/audio.en.md).

## I2C 100 → 400 kHz: the input side's hold is halved

`[measured]` The bus (PCA9557 button, FT6336 touch, QMI8658 attitude, ES7210/ES8311) went from esp-hal's default 100 kHz to fast-mode 400 kHz (`I2C_FREQ_HZ` and `i2c_config()` in `lckfb_szpi_esp32s3/mod.rs`):

| Window | 100 kHz | 400 kHz |
| --- | --- | --- |
| `[INPUT] held`, 5 s steady state | 1,293–1,302 ms (26%) | **531–574 ms (11%)** |
| the 5 s window including boot association | 1,871 ms | 1,147 ms |
| worst single hold, steady state | 4 ms | 1–3 ms |

All the saving comes out of polling: `worst write 15–17 ms` is the same on both (153,600 B / 80 MHz). On-board acceptance: `[HW] 7 devices: 7 present`, `[AUDIO] ES7210 serial: 16-bit word, I2S`, `[CAM] chain verified: 40 descriptors`, `[WIFI] Connected` all as before, and 70 s in a row with no over-bound line.

`[measured]` **The 597 ms single hold at boot is not something this change can fix**: it appears at both 100 and 400 kHz, lands on a random source (`touch 597 ms` / `motion 599 ms`), and appears only once in the boot 5 s window — during that span the whole core stops once (association / getting an address), and the poll just happens to be whoever was running.

## Touch coordinates need one frame change; `IDENTITY` was wrong all along

`[as-reported]` The module's digitizer reports **the panel controller's own 240×320 portrait window**, while the panel is addressed as 320×240 landscape (`MADCTL = MV|MX`): the two differ by a **transpose + mirror**, and the net transform is

```
raw(rx 0..240, ry 0..320)  →  fb(x, y) = (ry, 239 − rx)
```

With `IDENTITY`, the same touch read as `(239 − fy, fx)`: the column came from the vertical position and the row from the horizontal, with the column also mirrored. Tapping `7` (box centre `(96,133)`) hit `(106,96)`, i.e. `2`; a list band came from `fx`; an up/down swipe on the light page classified as `Left`/`Right`.

The value is `bsp-esp::components::ft6336::LANDSCAPE_MAP`: `TouchMap { swap_xy: true, mirror_x: false, mirror_y: true }`. The `mirror_y` in the name is the **post-swap** `y`; it uses `239 − rx` rather than the vendor's `240 − rx`, because the latter puts the top row outside the framebuffer.

`[test]` (`bsp-esp/src/components/ft6336.rs`, `iot:test-bsp`):

- `a_finger_lands_where_the_panel_shows_it`: writes (96,133) as the raw coordinates the inverse transform implies and feeds them to `read_sample`, asserting the result is still (96,133); setting it back to `IDENTITY` immediately turns it red.
- `the_panels_own_frame_is_transposed_and_mirrored`: the four corners `(0,0)→(0,239)`, `(239,0)→(0,0)`, `(0,319)→(319,239)`, `(239,319)→(319,0)`. A transpose is invisible in the middle, so only the corners pin it.

The mistake survived because the only on-board verification until then was direction-agnostic taps (the page cycle counts any tap as a transition), and each list row is a full-width band. **Still owes a finger**: tapping `abc` gives `abc`, tapping `7` gives `7`, and an up/down swipe on the light page changes the brightness.

## A finger that lands right after a lift is not the same finger

The defect came from a user: after sliding the slider on the Widgets page, tapping any other control did nothing. Two independent causes:

- **The recogniser folded the new finger into the old contact**: `TouchContinuity`'s match radius is `MAX_REACH_PX = 80`, while a lift needs `RELEASE_CONFIRM_SAMPLES = 3` consecutive empty samples (30 ms) to confirm, and the old tracker stays active through that window; a new landing within 80 px is merged into a `Contact` with no `Press`, and the lift emits a `Tap` at the old `down_x/down_y` — the tap lands on the slider itself.
- **The page carried the held state into the next gesture**: `WidgetsPage.values.pressed` was never cleared, and while the latch was set any movement of ≥2 px was judged a `Slide`.

The fix: `TrackerPoint.gap` records the number of missing samples; `gap == 0` uses 80 px (the distance between neighbouring samples of a full-speed flick), `gap > 0` uses `REACQUIRE_REACH_PX = 24`; the page clears the latch on `Release` (a swipe's lift, a tap, a LongPress's close).

`[test]` `a_point_that_reappears_after_a_dropout_does_not_inherit_a_far_contact`, `a_tap_right_after_a_slide_reaches_the_control_it_lands_on` (the whole chain; setting 80 back turns it red immediately), `a_slider_lets_go_of_the_finger_when_it_lifts`, `a_hold_that_never_became_a_swipe_also_lets_go`.

## Catch-up in one division; a zero beat does not spin

`[test]` `PollEntry::advance_past` (`app/src/input.rs`) moves "the next slot" to the first grid point after `now`. The old version stepped `+= cadence` cell by cell: a source that had been off for an hour (`set_active` parks the next slot at 0) walked 180k times, on the main stack. Now one division locates it, and `a_source_that_resumes_after_an_hour_lands_on_the_next_slot_once` pins "the first slot, not several cadences late".

`cadence_ms == 0` is not a value any board wires (`set_cadence_ms` rejects anything below the board's floor outright), but the constructor accepts any value, and the old version looped forever on it; it now lands at `now + 1`, and `a_zero_cadence_moves_the_schedule_instead_of_dividing_by_zero` pins it.

## Gestures have only one entry point

`claim(op, target) -> Option<GestureIntent>` in `services/gesture.rs` is the only entry point: a held finger goes to `target.held()` first, otherwise it walks `target.path(x, y)` from the top down, takes the first hit with a tag, and turns it by `role` into a `Tap`'s `value`, or writes the box and coordinates into `Wheel` / `WheelEnd` / `Point`; a high-z backdrop with `tag == 0` and `z_index > 0` answers `None` outright. A non-zero tag with `role == 0` is an ordinary `Tap`.

- The role constants are gathered in `shared/ui/foundation/role.rs`, and their meaning is unwrapped only in the `role -> fn` table inside `claim`; a component declares its own tag, role, box and painter.
- `Pointers` binds each finger to the tag it landed on; `Services::on_input` reads `Pointers::tag` first, and `Target::with_held` keeps following events on the same control.
- `[test]` `the_gesture_order_is_written_once` (`crates/tool/tests/module_boundaries.rs`): `gesture::claim(` appears exactly once in `services/mod.rs`, and a page must not contain `role::` or `.interact(`.

## Pointer leases and scroll ownership

`shared/ui/interaction/pointer.rs` records the frame each finger pressed on: two slots keyed by `(surface, id)`, holding the `Layout`. Lifts, drags and page turns read this table back, so a page can no longer get the other row that happened to come to rest under the finger after a slide.

- A page turn revokes every lease, and the old page's outstanding lift returns `Gone` exactly once; an unknown id's `Drag` takes over in place at the first frame it appears; when a third id appears, the least-recently-seen lease is evicted (the panel has only two contacts).
- The FT6336 has no `InputSource::held()`, so a lease is not revoked by "the contact is still down", only by a page turn and third-finger eviction.
- A press during a glide is caught by `LocalPage::scrolling` / `stop_scrolling`: a page with a `Scroller` zeroes the velocity on press and calls `Scroller::stop(id)`, and the lift comes back as a `Release`, never as a tap on the row it slid over.
- **The hand that stops the glide taps whatever tag it pressed**: the tap reads the press frame and press point, not the row the finger slid over; only receiving a `Drag` takes away its tap eligibility.
- Cross-finger leak: when `Tap`/`Swipe`/`LongPress` read `self.drag`'s region they must filter by `id` (`tracked(id)`), otherwise the second finger's lift is taken as the first's `Release`; `press`/`slide` also get two slots per finger. `Scroller`'s `Tap` still clears every press frame at once (`GestureIntent::Tap` carries no `id`); that is the current interface's known limitation.
- **A backdrop must block the scroll region beneath it**: `Layout::blocked(x, y)` answers "is the topmost hit a backdrop", and `Scroll::feed` / `sample` neither record a press nor claim a drag under a backdrop. Otherwise the date dialog's OK is grabbed by the page's scroll region below as a drag, the lift comes back as `Release`, and the dialog never receives the Tap — on the board this is "tapping OK in Pick a date does nothing".
- Overlays follow z order: `Style::z_index(u8)` + `Hit.z_index`, and `Layout::hit` takes the greatest `(z_index, declaration order)`; z only decides hits, it does not reorder the picture.
- Focus is one slot per frame: `Ui::focus(tag)` / `is_focused(tag)`, `Style::focusable()`; a `Style::disabled()` box never enters the hit table.

`[test]` Several were verified in reverse: `a_lift_is_read_against_the_frame_the_finger_landed_on`, `a_tap_that_stops_a_glide_taps_what_it_landed_on`, `a_page_turn_drops_the_finger_that_was_still_down`, `lifting_one_finger_leaves_the_other_dragging`, `a_tap_on_ok_by_its_coordinates_closes_the_dialog`.

## Interfaces still not replaced

"Pages no longer read raw events" is not this round's scope: canvas controls need raw coordinates, and folding them into a single entry that exposes only `hit` would mean rewriting every canvas and picker at once. `LocalPage` already has `on_input` / `on_target` and a default `handle_event`, and `a_page_reads_no_raw_event` pins that pages do not directly match `GestureEvent::`; folding the canvases in is the next batch's entry point, not an unfinished check.

The touch feel (pressing a list mid-glide, two fingers independently, changing pages mid-drag, stacking overlays) still owes one human pass.
