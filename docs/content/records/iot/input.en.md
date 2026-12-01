+++
title = "Input and Touch Implementation Record"
weight = 60
sort_by = "weight"
[extra]
source_file_hash = "06319844b51560bc28d020b5266894286632dccb"
translated_at = "2026-12-01T09:55:14Z"
+++

<!-- doc-audience: ai -->

# Input and Touch Implementation Record

The four polled input paths in `apps/iot` — button / touch / motion / capture — plus gesture recognition and the page cycle. **AI-produced, not reviewed by a human** — see the [section above](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** a unit test covers it, **`[measured]`** there is a hardware measurement with a reproduction, **`[reported]`** not reproduced, recorded only as a lead.

To reproduce: from `apps/iot/`, flash the default firmware and read `[INPUT] page is now` (one line per page change) and `[INPUT] held the executor …` over serial. The touch path **has to be exercised by a hand on the glass** — the FT6336's touch registers cannot be faked from the host — so all the evidence in this section is a person plus the hardware together.

---

## The page cycle is right on hardware, and a 2-second window cannot show the order

`[measured]` To reproduce: flash the default firmware, ask someone to tap through `Ambient → Attitude → Audio → Speaker → Camera` and back round, repeat for a few minutes, and read `[INPUT] page is now`.

The verdict over one run of 46 transitions:

- **0** consecutive repeated pages
- **0** transitions deviating from the `PageId::ALL` order
- all five pages appeared
- one physical tap = one transition, which is what the zero repeated pages proves

`[test]` `every_page_the_board_can_back_is_shown_on_the_way_round` (`core/src/state/mod.rs`) has pinned the order table on the host for a while, so what this measurement adds is not "is the order right" but that **the driver, the recognizer, the intent, the state and the renderer really do advance one step at a time on hardware.**

`[measured]` One **wrong reading** is worth recording, because it changed how I read logs: `[DISPLAY]`'s cost report is a **2-second window** and only names the page at the end of it. `Ambient → Attitude → Audio` can all happen inside one window, and from "the window ended on Audio" I concluded the pages were jumping. **The person was right and the 2-second window was not** — the same suspicious observation was settled by eye.

Hence one line per page change: `[INPUT] page is now <page>`. Two details were learned the hard way:

- **On the change, not on the operation.** The capture path publishes an `Intent::Operation` on every cadence tick, so a line per operation is a line per 20ms.
- **The page name, not the whole event.** An `AudioSample` carries a 200-column envelope, so printing it is 1.6 KB a line and tens of MB of noise per capture.

That line also makes "did one gesture become several operations" falsifiable — the repeated-page count is the test.

---

## Only one of the four polled paths can be switched off

`[measured]` `[INPUT] held the executor … worst single hold … worst source: …` reports the whole tick, its longest single hold, and each path's worst time. The stable shape is `button 0 ms, touch 1 ms, motion 3 ms, capture 16–20 ms`. Capture is the largest because folding a sample runs a sixth-order IIR.

`[test]` The interaction path is off-limits by design (`poll_plan_of` returns `active: true` outright for `DemandKind::Interaction`). Measured floor: **10.87%** on a build with every device `Off`, over 8 windows of 5 s within 0.1 point — all of it button and touch polling.

`[measured]` That floor survives switching everything off, because it has nothing to do with demand: **a device given nothing still has to answer the button.** So it is a theoretical minimum rather than tuning headroom.

`[measured]` Whatever this side gives up under throttling, the animation clock takes: batching only motion to 30 s, the input side drops from 49.5% to 35.5% (equivalent to the old `IOT_BUDGET=thrift`, see the [audio record](@/records/iot/audio.en.md)) while `[DISPLAY]` goes from 45.3% to 58.5%, for a device total of 94.8% → 94.0%. So "the input side got cheaper" is not "the device got cheaper" — their sum is the device's occupancy.

`[measured]` And the `[DEMAND]` poll side now keeps up with it: scaled to the cadence actually installed it reads 497,300 against a measured 494,600 (+0.6%) on the default build and 340,104 against 354,800 (−4.1%) under thrift. Before the scaling it read 497,300 for thrift — 40% high.

`[measured]` Throttling's effect on the worst single hold: 22–23 ms in the default build (capture due every tick) and 17–19 ms under thrift, dropping to 1 ms in the windows where neither batched source was due. `MAX_SINGLE_HOLD_MS = 30` is not breached in either.

`[test]` The capture path may not be batched (`Es7210Rx::accepts_slower_poll()` answers `false`), because the ring is emptied only by `sample()` — see the [audio record](@/records/iot/audio.en.md).

`[measured]` `capture 0 ms` is not "cheaper", it is **a ring with nothing in it** — see the failure chain in the [audio record](@/records/iot/audio.en.md). Reading that line, `0 ms` and `1 ms` mean opposite things, and the first one is a fault.

---

## I2C goes from 100 kHz to 400 kHz, and the input side's hold halves (2026-11-01)

`[measured]` This bus (PCA9557 button, FT6336 touch, QMI8658 motion, ES7210 and ES8311 codecs) ran on esp-hal's default **100 kHz**, and every poll is a blocking `write_read` straight off the cooperative executor. Raising it to fast-mode **400 kHz** (`I2C_FREQ_HZ` and `i2c_config()` in `lckfb_szpi_esp32s3/mod.rs`):

| window | 100 kHz | 400 kHz |
| --- | --- | --- |
| `[INPUT] held the executor`, 5 s steady state | 1,293–1,302 ms (26%) | **531–574 ms (11%)** |
| same, for the 5 s window holding the boot association | 1,871 ms | 1,147 ms |
| worst single hold, steady state | 4 ms | 1–3 ms |
| `[DISPLAY]` side, same windows | 8–14% | 4–11% |

`[measured]` All of it comes out of polling: the frame-write window reads the same on both (`worst write 15–17 ms`, i.e. 153,600 B / 80 MHz). The 11% steady state is already below the "every device `Off` floor" of 10.87% quoted above — that floor was measured at 100 kHz.

`[measured]` Acceptance on the board (`/dev/cu.usbmodem1442301`): `[HW] 7 devices: 7 present, 0 degraded, 0 absent`; `[AUDIO] ES7210 serial: 16-bit word, I2S`, `[PLAY] Tap`, `[CAM] chain verified: 40 descriptors` and `[WIFI] Connected, address …` all unchanged; 70 s with no `[INPUT]`/`[DISPLAY]` line over bound (at 100 kHz every window printed one).

`[measured]` **The 597 ms is not something this change fixes**: the same 597–601 ms single hold shows up at both clocks, lands on whichever source was polling (once `touch 597 ms`, once `motion 599 ms`), appears once in the boot window and never again. So it is not touch-driver cost — the whole core stops for that long once during association/DHCP, and the poll just happens to be the code that was running.

---

## The touch coordinates need one frame change, and `IDENTITY` was wrong all along

`[reported]` This module's digitizer reports the **panel controller's own 240×320 portrait window**, while the panel is addressed as 320×240 landscape (`MADCTL = MV|MX`): the two differ by a **transpose plus a mirror**, and the correct net mapping is

```
raw(rx 0..240, ry 0..320)  →  fb(x, y) = (ry, 239 − rx)
```

Before that, the FT6336 was handed `TouchMap::IDENTITY`, so a single touch read as `(rx, ry) = (239 − fy, fx)`: the **column came from the finger's vertical position and the row from its horizontal one, with the column mirrored**. Tapping `7` (`pqrs`, box centre `(96,133)`) hits `(106,96)` — the `2` (`abc`) key; a list band came from `fx` (`(fx−47)/61`, the vertical position ignored entirely); and a physical up/down swipe on the light pages classified as `Left`/`Right` — changing the colour rather than the brightness.

Two independent sources:

- The vendor's touch configuration for this panel (wiki chapters 9/11; the `08-lcd_lvgl` and `14-handheld` examples carry the same one, as does a third-party LVGL port blog): `.x_max = BSP_LCD_V_RES(240)`, `.y_max = BSP_LCD_H_RES(320)`, `swap_xy = 1`, `mirror_x = 1`, `mirror_y = 0`, paired with the display configuration `swap_xy(true)` + `mirror(true, false)` — that is `MV|MX`, this repository's `MADCTL_LANDSCAPE = 0x60`.
- Upstream `esp_lcd_touch.c` transforms in the order **mirror first (using `x_max`/`y_max`, so on the raw axes) and swap last**, while `esp_lcd_touch_ft5x06.c` hands the registers up untouched; the two compose to exactly `(ry, 240 − rx)`.

So this end's value is `bsp-esp::components::ft6336::LANDSCAPE_MAP`: `TouchMap { swap_xy: true, mirror_x: false, mirror_y: true }`. Its `mirror_y` is the **post-swap** `y` (`TouchMap::map` swaps first and mirrors after), which is the same act as the vendor's `mirror_x`; this repository uses `239 − rx` rather than the vendor's `240 − rx`, because the latter puts the top row outside the framebuffer.

`[test]` Two of them, in `bsp-esp/src/components/ft6336.rs`, run by `iot:test-bsp` (which is why `ft6336` was added to that task's feature list — it was the one bsp driver with no host coverage at all):

- `a_finger_lands_where_the_panel_shows_it`: writes "a finger at (96,133)" as the raw coordinates the inverse map implies and feeds them to `read_sample`, asserting that what comes out is still (96,133). The input side is derived from `LANDSCAPE_MAP`, so putting the constant back to `IDENTITY` turns this one red.
- `the_panels_own_frame_is_transposed_and_mirrored`: the four corners, `(0,0)→(0,239)`, `(239,0)→(0,0)`, `(0,319)→(319,239)`, `(239,319)→(319,0)`. A transpose is invisible in the middle of either axis, so only the corners pin it.

The mistake survived this long because **every touch behaviour verified on hardware until now was direction-agnostic** (the page cycle: any tap counted as one transition), and each list row is a full-width band — a horizontal error is only obvious in the keyboard's **columns**.

**Not verified yet**, because software cannot synthesise touch and only the FT6336 produces panel coordinates: tapping the `abc` key must type `abc`, tapping `7` must type `7`, and a physical up/down swipe on the light pages must change the brightness.

`[measured]` This build is already on the S3 (bench image, `IOT_PORT=/dev/cu.usbmodem1422301`): `App/part. size: 880,112/6,291,456 bytes`, `[IOT] boot page is Network` at boot, no panic, and `[DISPLAY] Network 1 repaints in 5901 ms, held the executor 18 ms (0%)` — **so the board is running this build**, and the item above owes a finger, not a flash.

---

## A finger that lands right after a lift is not the same finger (`[test]`, 2026-11-23)

The defect came from the user: after sliding the slider on the Widgets page, tapping any other control did nothing.

Two independent causes, both of which had to be fixed:

- **The classifier folded the new finger into the old contact.** `TouchContinuity` matches neighbouring samples within `MAX_REACH_PX = 80`, while a lift needs `RELEASE_CONFIRM_SAMPLES = 3` absent samples (`TOUCH_SCAN_MS = 10`, so 30 ms) before it is confirmed; the old tracker stays active through that window. A new landing within 80 px of the old position is merged into it as a `Contact`; `TouchGestures` emits `Press` only for a slot that is not already pressed, so no press was reported, and the lift emitted its `Tap` at `down_x/down_y` — the slider's own start point.
- **The page kept the slider's hold into the next gesture.** `WidgetsPage.values.pressed` is the slider latch and `Release` never cleared it; while the latch was set, any movement of `MOVE_DEADBAND_PX = 2` or more was bound as a `Slide`, so an ordinary tap whose first contact drifted 2 px could never become a `Tap`.

The fix: `TrackerPoint.gap` counts the samples a contact was missing from, and the match radius is 80 px while `gap == 0` (the distance between two samples of a full-speed flick) and `REACQUIRE_REACH_PX = 24` once it is not (a distance no finger covers inside one dropped sample). `WidgetsPage` clears the latch on `Release` — a swipe's lift, a tap, and the `LongPress` that closes a hold which never became a swipe.

`[test]` `a_point_that_reappears_after_a_dropout_does_not_inherit_a_far_contact` (core): 60 px after a missed sample is a new contact, while 60 px between consecutive samples is still one id. `a_tap_right_after_a_slide_reaches_the_control_it_lands_on` (app) runs the whole chain, raw → `TouchContinuity` → `TouchGestures` → page: after sliding, lifting, missing one sample, a landing on a chip 58 px away must select it; setting `REACQUIRE_REACH_PX` back to 80 turns it red immediately. `a_slider_lets_go_of_the_finger_when_it_lifts` and `a_hold_that_never_became_a_swipe_also_lets_go` pin the latch clearing; the first also checks that the next drag scrolls the gallery instead of sliding the slider again.

`[claimed]` Confirmation on the board still owes a finger: the FT6336 cannot produce injectable touch, and the host tests cover the same classification and page code.

---

## Catch-up lands in one division; a zero cadence no longer spins (`[test]`, 2026-10-28)

`PollEntry::advance_past` moves "the next slot" past `now` after every poll (`app/src/input.rs:212`, inside the input task's loop). It used to step `+= cadence` cell by cell: a source that had been off for an hour (`set_active` parks the next slot at 0) walked 180k of them, on the main task's stack. Now one division lands on the same cell — `a_source_that_resumes_after_an_hour_lands_on_the_next_slot_once` holds it to "the first slot, not several cadences late".

`cadence_ms == 0` is not a value any board wires (`set_cadence_ms` refuses anything below the board's floor, see `a_budget_can_never_shorten_a_cadence_the_board_wired`), but the constructor takes any value and the old walk looped forever on it. It now lands at `now + 1`: this tick does nothing, the next one decides. `a_zero_cadence_moves_the_schedule_instead_of_dividing_by_zero` holds it to that.

---

## The gesture layer is one function (`[test]`, 2026-11-30)

The `services/gesture.rs` `GestureLayers` trait is gone: it existed for one thing — a shared `sources()` default for the six gesture pages — while the order itself was already written only in `sample`. The six pages now hand `&[&dyn GestureSource]` straight to `gesture::sample` in `bind` (planner lists its overlay, wheel and picker; the other five list only themselves), and each source still answers its own `overlay`/`captured`/`modal`/`held`/`fresh`.

`[test]` `the_gesture_order_is_written_once` (`crates/tool/tests/module_boundaries.rs`) replaces `the_gesture_pages_are_the_six_demos`: service sources may no longer contain `GestureLayers` or `fn sources(`, the six pages must call `gesture::sample`, and `services/gesture.rs` holds exactly one `fn sample(`.

`[test]` Same round: `moon run iot:test` (681 passed), `cargo test -p iot-tool --test module_boundaries` (36 passed), and `moon run iot:check-host` / `check-s3` / `check-c6` all pass.

`[measured]` Both boards run this build: S3 `App/part. size: 1,951,840/6,291,456 bytes`, C6 `1,746,352/6,291,456 bytes`, and `espflash` reported `Flashing has completed!` for each. The bench stopped at flashing and boot this round (`espflash monitor` cannot grab stdin in a session with no TTY, so no serial reading was captured).

Still untouched: the pointer-ownership table and `Cancel` (`shared/ui/pointer.rs`), scroll state moving into the framework, sources for `State`'s `PRESSED`/`DRAGGED`/`SCROLLED_UNDER`, intents 13→6, and the recogniser moving up out of the driver. The constraints are fixed: a page may not name a pointer id, may not hit-test with panel absolute coordinates, and driver semantics may only move up, never down.

---

## Pointer leases and scroll ownership (`[test]`, 2026-11-30)

`shared/ui/pointer.rs` records the frame each finger landed on: two slots keyed by `(surface, id)`, holding the `Layout`. Lifts, drags and page turns read the table back, so a page can no longer answer a row that slid under the finger. A page turn revokes every lease; the old page's lift answers `Gone` exactly once. An unknown id's `Drag` takes over at the first frame it appears on; a third id evicts the least-recently-seen lease — the panel has two contacts, so a third is a hardware leftover.

`Services::bind` feeds the table before any page. `gesture::sample` gained a layer after `captured`: a finger `Scroller::owns(id)` (dragging, sliding, or the touch that just stopped a glide) goes straight to the box, which removed the six `dragging()` pre-checks and stopped two fingers from suppressing each other. The FT6336 does not implement `InputSource::held()`, so a lease is revoked by a page turn or by the third-id eviction, not by "the contact is still down".

A press on a gliding box is caught by `LocalPage::scrolling` / `stop_scrolling`: the nine pages with a `Scroller` and List's feed zero the velocity on touch-down, and `Scroller::stop(id)` remembers whose touch it was. That finger's lift comes back as a `Release` (0 lines, 0 speed), never as a tap on the row it slid over.

`must_arrive` became `InputEvent::is_lifecycle()`: Button, Press, Tap, Swipe and LongPress are true; Drag, Ghost and raw frames are false. `every_gesture_with_a_terminal_semantic_is_a_lifecycle_event` pins every variant.

`[test]` Seven table tests (frozen press, page-turn revocation, bare tap, unknown-Move takeover, two fingers keeping their own frames, third-finger eviction) and three page behaviour tests: `a_lift_is_read_against_the_frame_the_finger_landed_on`, `the_touch_that_stops_a_glide_is_not_a_tap` (renamed `a_tap_that_stops_a_glide_taps_what_it_landed_on` on 2026-12-01: a stopping touch that never moved still taps), and `a_page_turn_drops_the_finger_that_was_still_down`. All three were mutation-checked — reading the current frame again, deleting the stop branch, or dropping the pointer table turns them red.

One cross-finger leak was left in `Scroller::sample`: `Tap`/`Swipe`/`LongPress` read `self.drag`'s region without filtering by `id`, so a second finger's lift came back as the first finger's `Release`. The region is now looked up per finger (`tracked(id)`), and `a_second_fingers_lift_does_not_release_the_first_fingers_drag` pins it: make the filter always true and the second finger immediately gets a `Release`, red.

`press` / `slide` also went from one slot to one per finger: when two fingers land in turn, the second no longer rewrites the first's touch-down frame. `a_second_press_does_not_rewrite_the_first_fingers_origin` keeps a sideways drag measured from its own landing point. `Scroller`'s `Tap` still clears every press at once (`GestureIntent::Tap` carries no `id`); that is the interface's known limit.

`Style::modal` + `Layout.modal` landed in core: a box declared modal makes every point outside it hit `None`, covered by `a_modal_layer_masks_every_point_outside_it`. The pages moved onto it: `GestureSource::overlay()` is gone, `gesture::sample` reads the frame's `Layout.modal` and asks only `modal` when one is declared; the data page's three overlays, the extended page's keyboard and the planner's date/time dialog declare `.modal()` on the frame they are open in. `module_boundaries::a_modal_layer_is_declared_in_the_frame` pins "a source no longer reports its own overlay".

Focus is one slot per frame too: `Ui::focus(tag)` / `is_focused(tag)`, the private `focused` in `field.rs` / `search_field.rs` is gone and the frame answers the focused state; `Style::focusable()` marks a box that may take focus. A `Style::disabled()` box never enters the hit table, covered by `a_disabled_control_is_not_a_hit_target`, and `module_boundaries::a_field_does_not_carry_its_own_focus` pins that fields no longer each keep focus.

`moon run iot:test` 713 passed (`iot-core` 580 passed); `module_boundaries` 39 passed; `moon run iot:format` / `lint-smoke` / `lint` / `check-host` / `check-s3` / `check-c6` all pass.

`[measured]` S3 and C6 were rebuilt and flashed: S3 `App/part. size: 1,958,464/6,291,456 bytes` (`IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3`), C6 `1,757,232/6,291,456 bytes` (`dist/…-esp32c6…-merged.bin` written at `0x0`); both reported completion. `espflash monitor --non-interactive` reads the boot without a TTY: S3 `[IOT] boot complete`, `[HW] 7 devices: 7 present`, `[IOT] boot page is Menu`; C6 `[IOT] boot complete`, `[HW] 2 devices: 2 present`, `[IOT] boot page is Headless`; no panic. The interactive monitor still reports `Failed to initialize input reader`, so touch still needs one human pass.

Recognition moved up: the S3 board no longer installs `TouchGestures`; its touch entry is `PassThrough` and reports contacts only. The recognizer lives in `app/shared/ui/recognize.rs`, and `runtime/feature/input.rs` folds `InputEvent::Touch` through one boxed copy while letting every other event through (a button never enters the touch state). `resolve` is the one fold, covered by `a_contact_sample_is_classified_before_it_reaches_the_page` and `a_button_never_enters_the_touch_recognizer`; the 17 classifier tests moved with the struct and core keeps only the pure geometry tests (`swipe_classify`/`direction_between`/`isqrt_u32`). `module_boundaries::the_board_reports_contacts_and_the_product_names_gestures` now also pins that core has no `TouchGestures` and the app must have one.

## Scroll in the framework, recognition moved up, pointers supply frame state (`[test]`, 2026-11-30)

> The "scroll hosts moved into `Services`" part of this section is reverted by the next one; recognition moving up and pointers supplying frame state still hold.

The scroll hosts moved from the pages into the runtime: `Services` holds `services/scrolls.rs`'s `Scrolls`, one `Scroller` per page; `Services::{remeasure,tick,leave}` drive the rectangle, the glide and the reset, and a page only borrows `&mut Scroller`/`&Scroller` in `bind`/`publish`. `Layout::area_at(x, y)` moved down into core and `Scroller::area_at` is its caller. The `shared/scroll.rs` and `shared/gesture.rs` buckets are gone; `services/gesture.rs` keeps the one layer order and the `module_boundaries` shared-bucket list drops from ten to nine. `[test]` `a_panel_point_finds_the_scroll_region_it_landed_in` (core) and `moon run iot:test` 718 passed.

Recognition moved up (C0): the S3 board no longer installs `TouchGestures`; its touch entry is `PassThrough` and reports contacts only. The recognizer lives in `app/shared/ui/recognize.rs`, and `runtime/feature/input.rs` folds `InputEvent::Touch` through one boxed copy while letting every other event through. `resolve` is the one fold, covered by `a_contact_sample_is_classified_before_it_reaches_the_page` and `a_button_never_enters_the_touch_recognizer`; the 17 classifier tests moved with the struct and core keeps only the pure geometry (`swipe_classify`/`direction_between`/`isqrt_u32`).

The pointer table now supplies frame state: a lease remembers the page and hit tag of its touch-down, `pressed(page)` answers the control still held and `dragged(page)` the one past the slop; `Services::snapshot` writes `pressed` into `PageSnapshot`, and the Widgets page draws its buttons and slider held from it, so the page's own `values.pressed` is gone. `the_framework_supplies_the_pressed_control`, `a_held_finger_supplies_the_pressed_tag`, `a_control_is_dragged_only_after_the_finger_travels` and `a_lift_clears_the_pressed_tag` pin it. `SCROLLED_UNDER` still has no consumer and is not wired.

`moon run iot:test` 718 passed (`iot-core` 581); `module_boundaries` 39 passed; `moon run iot:format` / `lint-smoke` / `lint-host` / `lint` / `check-host` / `check-s3` / `check-c6` all pass.

`[measured]` Both boards were rebuilt and flashed: `moon run iot:image` produced S3 `App/part. size: 1,954,832/6,291,456 bytes` and C6 `1,755,424/6,291,456 bytes`; S3 used `IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3`, C6 wrote `dist/…-esp32c6…-merged.bin` at `0x0`, and both reported completion. `espflash monitor --non-interactive` reads: S3 `[IOT] boot complete`, `[HW] 7 devices: 7 present`, `[IOT] boot page is Menu`; C6 `[IOT] boot complete`, `[HW] 2 devices: 2 present`, `[IOT] boot page is Headless`; no panic. The interactive monitor still reports `Failed to initialize input reader`, so touch still needs one human pass.

**The interface still not replaced**: `LocalPage::input(&Event)` replacing `bind`, and deleting `Target`/`GestureSource`, are not in this round. Recognition has moved up, but pages still read semantics from `GestureEvent` variants (canvas controls need raw coordinates); replacing that with an `Event` exposing only `hit` means rewriting every canvas and picker at the same time. The `module_boundaries` R1–R7 therefore still lack the rules for pages naming no `id: u8`, no constant hit tests, and no direct `GestureEvent::` match. That is the next batch's entry point, not an unfinished check from this round.

## Scroll returns to the page, overlays order by z (`[test]`, 2026-12-01)

Moving the scroll hosts into `Services` was reverted: `services/scrolls.rs` is gone and `shared::ui::scroll::Scroll<N>` is back on the page as one of its own fields. The reason is not that the framework should not know about scrolling, but that a scroll region belongs to the page's furniture: the region name, the `scroll` declaration and the `error` are written only in the page's `view`, while a runtime host made every page borrow `&mut Scroller` from `Services` and carry one more lifetime through `bind`/`publish`, buying only "the framework knows the offsets". The eight single-region pages now each hold `scroll: Scroll<1>`; `scroll_of(Self::view)` measures the first frame from the page's own declaration at construction, `remeasure` refreshes it from the `Layout` the painter just produced, `tick` advances the glide and `on_hide` calls `reset()`. `Scroll::view`/`Scroll::measured` are deleted; `ScrollAreaViewData::of_scroll(&scroll)` in `shared/snapshot.rs` and `services::scroll_of(view)` take those two directions, so the `ui` layer no longer depends on `snapshot`.

`Scroll` has one entry, `feed(op, layout, claimed) -> Option<GestureIntent>`: a finger the box already owns (`owns(id)`) stays with the box, otherwise the page sources' `claimed` wins, and only then does the box take it by tag and region. A press on a glide first calls `stop(id)` and remembers whose touch it was: if the finger never moves again, its lift still reaches the page as a tap at the press frame's coordinates (`Tap` already carries the down point), and once a `Drag` arrives the finger only scrolls. Drags, slides and lifts are consumed inside the box (a private `Act`, no longer borrowing `GestureIntent` as a command), and only `Slide`/`SlideEnd` come back to the page. `GestureIntent` therefore loses `Grab`/`Release`/`Scroll`, `Slide`/`SlideEnd` gain `x`, and a slider follows the finger from the first `Drag` sample (even when `dx == 0`). `holds(id)` answers "this finger still has a touch-down remembered" and `owns(id)` answers "this gesture already belongs to the box"; LongPress and the page tests use the former.

A page's `bind` is fixed in two stages: first `let claimed = gesture::sample(...)`, then `self.scroll.feed(op, layout, claimed)`. Writing both as one call that borrows `&self as &dyn GestureSource` in the arguments borrows `&mut self.scroll` and `&self` at the same time, which E0502 rejects outright; the two stages also make the "page answers first, box catches the rest" order visible in the code.

`text` keeps its own `ScrollState<2>` and `press: [Option<Press>; 2]`: a `Scroll<N>`'s drag slot is a single `Option<Drag>`, which cannot hold two fingers dragging two regions at once. It is the only scrolling page that did not move to `Scroll`, and `claim`/`tracked`/`sample` stay in the page.

`modal` is replaced by `z_index`: core deletes `Style::modal`/`is_modal`/`bits::MODAL` and `Layout.modal`, adds `z_index(u8)` to `Style` and `z_index` to `Hit`; `Layout::hit` takes the greatest `(z_index, declaration order)`, and a high-z node with no tag is a backdrop — a point outside the layer lands on it and answers `None`. `tags()` lists only tags != 0, `geometry()` takes `tag != 0 || z_index > 0`, and drawing stays in declaration order bottom-up: z only decides hits, never repaints. The data page's three overlays each use a full-panel node plus their own card tag at z 10/20/30, and a tap outside the card returns `Action::Dismiss`; the extended and Widgets keyboards are z 10. `module_boundaries::a_modal_layer_is_declared_in_the_frame` becomes `a_float_is_ordered_by_its_z_index`: a source may not have `fn overlay(`, a page may not contain `.modal()`, and `measure.rs` must read `z_index`.

A backdrop must block the scroll region beneath it too: `Layout::hit` answers only tags != 0, while `Scroll` used to claim a press straight from `area_at`, so the date dialog's OK was taken as a drag of the page's scroll region below it, the lift came back as `Release`, and the dialog never saw the Tap — on the board this is "tapping OK in Pick a date does nothing". `Layout::blocked(x, y)` now answers whether the topmost hit is a backdrop, and `Scroll::feed`/`sample` neither remember a press nor claim a drag under one. The regression test `a_tap_on_ok_by_its_coordinates_closes_the_dialog` presses and lifts on OK's real pixels (not a synthesized `picker::OK` tag); removing `blocked` makes it red.

The STEPPER on the Advanced page and the BUSY OVERLAY on the Feedback page are the last controls in their content, so reaching either takes a scroll to the bottom; a swipe's lift usually carries a glide, so the old rule treated the first touch after that as "the hand that stopped a glide" and the box consumed the lift as a `Release` — on the board this reads as "tapping does nothing" until the second tap. Now the stopping touch taps whatever tag it pressed: the tap is read against the press frame (`Pointers` keeps that frame) and the down point, not the row that slid under the finger; only a `Drag` takes the tap away. Regression tests `a_tap_that_stops_a_glide_still_steps_the_stepper` (press and lift on the STEPPER's real pixels), `a_drag_that_stops_a_glide_does_not_step_the_stepper`, and `a_tap_that_stops_a_glide_taps_what_it_landed_on`; dropping `Halt.moved` or letting `owns` swallow every halt turns the first red.

The boundary tests also drop the shared bucket list to eight (`scroll` is no longer under `shared/`), add `Scroller` to the `LocalPage` forbidden words, and change the gesture page list to `advanced,data,extended,feedback,menu,planner,records,widgets`, recognising `sample_layers`.

`[test]` `cargo test -p iot-app --lib --no-default-features --features host` 713 passed; `cargo test -p iot-core --lib` 583 passed; `cargo test -p iot-tool` 39 passed; `moon run iot:format` / `lint-smoke` / `lint-host` / `lint` / `check-host` / `check-s3` / `check-c6` all pass.

`[measured]` `moon run iot:image` produced S3 `App/part. size: 1,960,640/6,291,456 bytes` and C6 `1,755,344/6,291,456 bytes`. S3 used `IOT_PORT=/dev/cu.usbmodem1442301 moon run iot:flash-s3` (`Flashing has completed!`), C6 wrote `dist/…-esp32c6…-merged.bin` at `0x0` (`Binary successfully written to flash!`). `espflash monitor --non-interactive`: S3 `[HW] 7 devices: 7 present`, `[IOT] boot page is Menu`, `[WATCHDOG] … this boot is healthy`; C6 `[HW] 2 devices: 2 present`, `[IOT] boot page is Headless`, `[WATCHDOG] … this boot is healthy`; no panic on either. The interactive monitor still reports `Failed to initialize input reader`, so the touch feel (pressing a list mid-glide, two fingers independently, changing pages mid-drag, stacking overlays) still needs one human pass.
