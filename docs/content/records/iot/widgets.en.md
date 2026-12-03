+++
title = "Advanced widgets and Feed"
description = "25 advanced widgets, one Feed and six galleries are in place: 733 host tests, 38 golden rows, an S3 main stack of 91,960 B (peak 38,152 B), images of 1,962,544 / 1,764,688 B, both flashed and booting."
weight = 70
sort_by = "weight"

[extra]
source_file_hash = "7fda75e45a9c40c3db55c6ceb4c2af79306a4184"
translated_at = "2026-12-03T07:50:00Z"
+++

<!-- doc-audience: ai -->

# Advanced widgets and Feed

> 2026-11-25: the vector face was removed and only the 12 / 24 px bitmap remains. The `vector.bin`, `vector-sample.txt` and `iot-tool outline` references below describe that time, now replaced by magnifying `ui12.bin`.

Every advanced widget that `docs/content/development/iot/widgets.md` used to list as a plan is implemented, plus `Feed`: one component that is a list, pull-to-refresh and load-more at once. Three demo pages replace the single basic gallery, and the menu grows from 9 entries to 12 — still four rows, with about 24 px of scroll left over.

## Scope

| Page | Contents |
| --- | --- |
| `Advanced` | `AppBar` / `NavigationBar` / `Tabs` / `PageIndicator`, `Accordion` / `Segmented` / `Stepper`, `Banner` / `Toast` / `Skeleton` / `LoadingOverlay`: 11 controls |
| `Extended` | `SearchField` / `FilterChips` / `FormField` / `NumberField` / `Keypad`, `Table` / `Chart` / `Gauge` / `SwipeAction` / `EmptyState`, `Dialog` / `PopupMenu` / `Sheet`: 13 controls |
| `List` | `Feed`: 34 rows over pages of 8, with 600 ms of fake work; pull resets, load appends, a left slide deletes, and an empty list shows a hint |

The new files live in `shared/ui/widgets`; `Feed` is `shared/ui/feed.rs`. `ListView` is no longer a separate entry: `Feed` is the long list.

## Feed's two edges

Both gestures share one `ScrollState<1>`; splitting them would duplicate the offset, the drag and the fling.

- Pull: only `ScrollConfig.pull > 0` allows top overscroll, and a release past `PULL_MIN = 28 px` enters `Refresh::Running`. The content follows the finger and springs home; the indicator floats at the top and takes no content height.
- Load: a release within `LOAD_AHEAD = 24 px` of the end, with a row count different from `asked_at`, enters `More::Running`. One row count is asked once; `loaded(rows, end)` or `failed()` reopens it under the new count.
- Footer: `FOOTER_H = 26` is always part of the content, so `max` does not jump when the state changes; after `More::End` nothing is requested.
- Delete and selection stay in the page: `FeedView` takes only `selected` and `reveal: Option<(row, px)>`; neither `SwipeAction` nor the row data enters the component.

## Two hard edges in the pages

`shared::intent` must not reach `shared::route` (`intents_name_what_is_asked_and_not_what_answers_it` scans shipping sources). The gallery intent therefore carries a route code:

```rust
BusinessIntent::Gallery { wire: u8, intent: GalleryIntent }
```

`Services::apply` turns it back into a page with `PageId::from_code`, and the `advanced` / `extended` `apply` methods compare `wire` too. That is one less reverse dependency than putting `PageId` in the intent, and it matches `NavigationIntent::Go(u8)`.

`Extended`'s dialog first sat inside `ui.stack(grow(1).basis(0))` and the scroll region came out 0 px tall: a stack is not a flex container, so the in-flow `page::scroller` row does not stretch. The fix keeps the scroller in the normal flow of `page::body` and adds the dialog as an `absolute` custom sibling above it. The scroller still takes the remaining height via `grow`, and the card does not scroll away. While `dialog` is true the page takes the tap first; the hit test uses the `Ui::paint_rect` rectangle and `dialog::action_at`.

Custom slots: `Extended` uses 6 (keyboard/keypad, table, chart, gauge, swipe row, dialog), `Advanced` uses 1 (the carousel dots), both below `PAINTS = 8`.

## Measured

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **523 passed** |
| Tool tests | `cargo test -p iot-tool`: **31 + 4 passed** |
| Format / lint | `cargo fmt --all`, `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings`: no output |
| Target checks | `moon run iot:check-host` / `check-s3` / `check-c6` all pass |
| Goldens | The page table grows 22 → **28 rows** (`advanced` / `extended` / `list`, two debug states each); the menu was re-recorded for its 12 entries |
| Vector face | 306 glyphs, **157,460 B**, +16,634 B over the previous 140,826 B |
| S3 main stack | `nm`: `_stack_start_cpu0 − _stack_end_cpu0 = 0x3fce9710 − 0x3fcd5538 = 82,392 B`; the serial line agrees: `[DISPLAY] main stack 82392 B` |
| Images | S3 **2,014,432 / 6,291,456 B** (32.02%); C6 **1,812,672 / 6,291,456 B** (28.81%) |
| Flash | One write to each board, verification clean; S3 boots to `Menu`, C6 to `Input`, and both print `this boot is healthy` |

## Feel not measured here

Goldens pin the pixels; only a finger can confirm the `Feed` thresholds and spring-back: how the 28 px pull trigger feels, whether the release springs home naturally, and whether load-more fires too early or too late. The three constants sit at the top of `shared/ui/feed.rs` (`PULL_MIN`, `LOAD_AHEAD`, `FOOTER_H`), so tuning them never touches a page.

## Follow-up: four pages and one gesture arena

The previous delivery packed 24 widgets into two pages, `Advanced` and `Extended`, with interactive rows 22–30 px tall, so controls near the bottom were hard to hit; a vertical drag that started on a tagged control lost its first few pixels to the tap, and the scroll lost them too. This round splits the galleries into four pages and puts press, drag and tap into one arena.

| Page | Contents |
| --- | --- |
| `Advanced` | `AppBar` / `NavigationBar` / `Tabs` / `PageIndicator` / `Pager`, `Accordion` / `Segmented` / `Stepper` |
| `Feedback` | `Banner` / `Toast` / `Skeleton` / `LoadingOverlay` |
| `Extended` | `SearchField` / `FilterChips` / `FormField` / `NumberField` / `Keypad` |
| `Data` | `Table` / `Chart` / `Gauge` / `SwipeAction` / `EmptyState`, `Dialog` / `PopupMenu` / `Sheet` |

`Menu` grows from 12 entries to 14 over five rows; the last row needs a scroll. `PageId::ALL` has 16 items, and `COUNT` and `ROWS` derive from it rather than hard numbers.

## Pager and dots

`shared/ui/widgets/pager.rs` is a horizontal card strip: a card is two thirds of the region wide, the pitch is three quarters, and the neighbours peek. `turn(index, count, rect, dx)` picks a card on release at a quarter of the width; `page_at(rect, index, count, x, y)` uses the same geometry to name the card under a point and returns `None` in the gap. Each `PageIndicator` dot gets a `TOUCH_MIN`-wide target (`dot_at`), and `fit` drops dots that do not fit. Dragging, tapping a card and tapping a dot all land on one `pager` index.

## Gesture arena

`Scroller` in `services/gallery.rs` only remembers `{ id, tag, x, y }` on `Press`; it claims nothing yet. The first move past `DRAG_SLOP` picks an axis:

- Vertical: claim the scroll region under the press and replay the travel already made into the first `Drag`, so the opening pixels are not lost.
- Horizontal on a slide control: hand the gesture to the page as `Slide`, which owns the live preview.
- Below the threshold: wait for `Tap`, so the control still gets its click.

The first claimer owns the gesture; `Slide` and `Drag` cannot steal from each other. The `Menu`, `Widgets` and `Data` sliding rows share the same `Press` / `Slide` / `SlideEnd`. A translucent `LoadingOverlay` carries a tag only while it is up, so a tap takes it down.

## Sizes

Tappable elements all take `TOUCH_MIN = 44`: the `Tabs` / `Segmented` / `Stepper` / `NavigationBar` rows, the `Accordion` header, the `Banner` action, the `NumberField` steppers and a `Keypad` cell. Canvas widgets derive sizes from `rect` and text metrics: `Table` uses `LINE + 4` for the header and `TOUCH_MIN` per row; `Dialog` uses `TOUCH_MIN` for the action band and sums the band, the title/body lines and `MARGIN` for the card; `Chart` / `Gauge` / `Keypad` scale with `rect`; page custom slots are multiples of `page::TOUCH`. The sample heights 22/26/28/30 and `KEY_H = 30` are gone.

## Measured

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **552 passed** |
| Tool tests | `cargo test -p iot-tool`: **31 + 4 passed** |
| Format / lint | `cargo fmt --all -- --check`, host/riscv/xtensa clippy: no output |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Goldens | 28 → **32 rows** (new `feedback` / `data` with two states each; `menu`, `advanced`, `feedback`, `extended` re-recorded for the new layout) |
| Custom slots | `Advanced` 2 (card strip, dots), `Feedback` 0, `Extended` 1 (keypad/keyboard), `Data` 5 (table, chart, gauge, sliding row, dialog) |
| Images | S3 **2,037,312 / 6,291,456 B** (32.38%); C6 **1,833,280 / 6,291,456 B** (29.14%) |
| S3 main stack | `nm`: `_stack_start_cpu0 − _stack_end = 0x3fce9710 − 0x3fcd55b8 = 82,264 B`; the same line on serial reads `[DISPLAY] … main stack 82264 B`, peak 20,696 B |
| Flash | S3 and C6 flashed once each, verified; S3 lands on `Menu`, C6 on `Input`, both print `this boot is healthy` |

## Feel: what only a finger can settle

The arena threshold is `DRAG_SLOP = GLYPH − 1 = 5 px` (`shared/ui/scroll.rs`), a card turns at a quarter of its width (`pager.rs::turn`), and a dot accepts `TOUCH_MIN / 2` either side of its centre. Tests pin the rule, not the feel: whether 5 px still reads as a tap and whether the card turn is too eager needs a finger, and both live in one constant each.

## The readability round: captions, scrims and gesture endings

The four galleries used to name only their sections, so a sample near the bottom did not say what it was or whether it could be tapped. Every sample now carries one caption (`page::caption`): its name plus the gesture, such as `TABLE / TAP A ROW`, with one `Msg` per language (24 new `Cap*` variants). `Advanced` and `Extended` therefore dropped their section words, while `Data` keeps `page::section` (a rule and a name) for the overlay band. A caption is a muted `nowrap` run with no tag.

Three fixes came with it:

- **Captions and tab labels measured zero wide.** The `page::scroller` body did not stretch, so a row written as `grow(1) + basis(0)` measured its natural width of zero and its labels were clipped to nothing. The body now stretches (Flutter's `ListView` hands its children the whole cross axis), and the `Tabs` / `Segmented` / `Stepper` / `NavigationBar` / `FilterChips` rows stretch too, so the cells really divide the width.
- **An `absolute` child on the root never got a size.** Flex, wrap and scroll placed only in-flow children; an out-of-flow child was never measured, so `paint_rect` returned `0×0`, and `stack` was the only flow that placed one. `place_absolute` now lays out the out-of-flow children of all four flows, with scroll adding its content shift; `an_absolute_child_of_a_row_or_a_scroll_is_placed_too` pins it.
- **The lift after a drag read as a tap.** On the wire that lift is still a `Tap`, so the `Data` table rows, the `Extended` keypad and the `Advanced` cards each selected something when a drag ended. `Scroller::dragging()` exposes the arena state and the three tap branches ask it first; the tests press, drag, lift, assert nothing was chosen, and assert the next drag still scrolls.

Interface changes: the `Dialog` scrim is now the opaque `theme.ground`, the card uses the new `theme.surface` (`rgb(0x22,0x22,0x22)`) with a muted outline, and the slot moved from the scroll region to the root at `320×228`, centring the card in the content area. `NavigationBar` became an inset accent pill on a `surface` strip, distinct from `Tabs` taking the accent paper whole; the `Accordion` body moved inside the header's paper; `Pager` clips each card; and `Table` rows dropped from `TOUCH_MIN = 44` to `LINE × 2 + 4 = 28` (`TABLE_H = 128`).

`Style::overflow` adds the half of Flutter's `TextOverflow` that a `nowrap` run can use: `Clip` (the default) and `Ellipsis`, with `.ellipsis()` as shorthand, used by `Banner` / `Button` / `EmptyState` / `FilterChips` / `Segmented` / `Stepper`. The vector table already carries `…` (`iot-tool outline` always appends `…` and `□`), so `vector-sample.txt` needed no change for it.

The Chinese captions needed 44 new hanzi and `-`, so `vector-sample.txt` grew and `vector.bin` was recut to 351 glyphs / **182,810 B** (from 306 glyphs / 157,460 B).

### Measured

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **557 passed** |
| Tool tests | `moon run iot:test-tool`: **31 + 4 passed** |
| Format / lint | `cargo fmt --all -- --check` clean; riscv `cargo clippy --workspace --exclude iot-tool --target riscv32imac-unknown-none-elf -- -D warnings`, the S3 `iot-xtensa.sh clippy …` and `cargo clippy -p iot-core --all-targets -- -D warnings` all pass |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Still 32 rows; `advanced` / `feedback` / `extended` / `data` re-recorded for the stretch, the captions, the scrim and the row height, `menu` / `widgets` unchanged |
| Custom slots | `Advanced` 2, `Feedback` 0, `Extended` 1 (keyboard and keypad share it), `Data` 5 |
| Images | S3 **2,064,128 / 6,291,456 B** (32.81%); C6 **1,861,584 / 6,291,456 B** (29.59%) |
| S3 main stack | Serial `[DISPLAY] … main stack 82264 B`, peak 20,696 B; `[STACK] core 1 peak 2000~2176 B of 24576 B` (two boots) |
| Flashing | S3 at `/dev/cu.usbmodem1442301`, C6 at `/dev/cu.usbmodem14201`, one write each; both print `this boot is healthy` |

In a shell without a tty, `moon run iot:flash` fails its last step: espflash opens an interactive monitor after writing and exits 1 with `Failed to initialize input reader`. The image is already written (the log's `Flashing has completed!` comes first); capture the boot log with `espflash monitor --non-interactive --after hard-reset` rather than flashing again.

## Four feel defects: untagged canvas slots and finished overlays

Three of the four the user reported (the `Extended` keypad dead, the `Data` chart and dial ignoring taps, the menu and sheet examples too thin) shared one root cause.

A tap on the wire is `Press` then `Tap`. The canvas slots inside `page::scroller` (`TABLE_SLOT` / `CHART_SLOT` / `GAUGE_SLOT` / `KEY_SLOT`) carried **no tag**: the press point's `tag_at` resolved to 0, so `Scroller::apply(Press)` claimed the gesture as a drag (`tag == 0 → claim`) and `dragging()` was true on the lift; both pages gate their tap branch on `!self.scroll.dragging()`, skipped it entirely, and `scroll.bind` ate the `Tap` as a `Release`. Tagged buttons and chips worked, so only the rows, bars, dial and cells inside those slots went dead — the table was broken too, though unreported. The old tests sent only `Tap`, never `Press`, so they could not see it.

Fix: tag each of the four slots (`TAG_TABLE` / `TAG_CHART` / `TAG_GAUGE` / `TAG_KEYPAD`) and grow `TagTable` by 3 / 1; a press is only remembered, and only a move past `DRAG_SLOP` claims the scroll. The regression tests run the whole `Press → Tap` chain through `bind`, assert the row / bar / dial / cell really reach the intent, and pin "every canvas hit area's centre has a non-zero `tag_at`".

Keyboard: a new `Layer::More` holds the 22 punctuation marks `SYMBOLS` left out (`" ' ( ) [ ] { } < > / \ & % + = * $ ~ ^ | ` `` ` ``), so the four layers (letters / digits / symbols / more) type every printable ASCII byte `0x20..=0x7E`. Pure ASCII, all already in `ui12.bin`; `vector.bin` needed no recut.

Menu and sheet: converted from always-inline `Widget`s to canvas overlays shaped like `Dialog` (`card` + `item_at` / `row_at` + `draw`, opaque scrim). `Data` gains two always-declared root `absolute` slots `MENU_SLOT` / `SHEET_SLOT`, drawn only while open; the triggers are tagged buttons, the menu is anchored at its trigger's bottom edge (the snapshot publishes `menu_anchor`, the paint clamps it inside the content area) and the sheet rises from the content area's bottom edge; while an overlay is open `bind` takes the tap before the scroller — a row picks and closes, the scrim or outside closes, every other gesture is swallowed. The pick is printed under its trigger with `page::reading`.

### Measured

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **568 passed** |
| Tool tests | `moon run iot:test-tool`: **4 passed** |
| Format / lint | `cargo fmt --all -- --check` clean; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` passes (under `--tests`, 4 pre-existing warnings in the untouched `i18n/lang.rs`, `render/engine/test_support.rs`, `render/screen/painter.rs`) |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Still 32 rows; the `data` default frame is unchanged (the triggers sit below the first screen and the overlays start closed), so nothing was re-recorded |
| Custom slots | `Data` 7 (`TABLE` / `CHART` / `GAUGE` / `SWIPE` / `DIALOG` / `MENU` / `SHEET`) |
| Images | S3 **2,065,824 / 6,291,456 B** (32.84%); C6 **1,866,448 / 6,291,456 B** (29.67%) |
| S3 main stack | Serial `[DISPLAY] … main stack 82296 B`; `[STACK] core 1 peak 2000 B of 24576 B` |
| Flashing | One write each to S3 and C6; both print `this boot is healthy` |

## One entry point for gestures and repaints

Each gallery page used to carry its own plumbing: a `TagTable` with `SubTag<FIRST, COUNT>` families, a `tag_at` closure, a `*_moved` repaint predicate and a `*_shift` scroll translation. This round moved them to where the framework can answer, leaving a page with only "which control was touched" and "this page changed".

- **Action**: one fieldless `#[repr(u16)] enum Action` per page, `tag()` is the discriminant, and `ALL` lists every variant the page can report (boxes plus the bases its arithmetic returns), so the default `from_tag` scans `ALL` and every reported tag decodes. `SubTag` and `TAG_*` are gone; a calendar day, a star, a dialog month cell, a table row, a chart bar, a heatmap cell and a list row carry their index in `GalleryIntent::Tap { tag, value }` / `Press { id, tag, value, x, y }`, settled by one `match` per page, and `mark_at` returns `(tag, value)` instead of subtracting a base tag. Family bases stay out of `ALL`, so `every_control_is_drawn_once` still pairs up.
- **Hits**: `Layout` stores `Hit { tag, slide, rect }` plus a private clip slot instead of `(tag, rect)`. `hit` takes the topmost box, later declarations covering earlier ones; `slides` answers the sideways-drag capability set by `Style::slide()`, so a page hands `Scroller` no predicate; whatever a scroll box clips away takes no part in a hit, while `rect` still reports the whole box (a slider or a menu anchor needs that geometry). `Scroller::bind(op, wire, layout)` takes `&Layout` and no closures.
- **Repaints and scrolling**: one `Repaint::Page` rule (overlay pages `PageOrOverlay`) checks the page stamp, `lang`, `theme`, `backed`, `glow`, `backlight` and the page's own record, and 18 `*_moved` functions are gone; a pure scroll keeps only `Pages::scroll` / `settled`, `Descriptor::with_scroll()` and one generic `gallery::shift`, and 11 `*_shift` functions are gone (including `lighting_moved`, `text_moved` and the text page's own `scroll_shift`).
- `CONTENT_W` was copied into seven pages and now lives in `shared::page`; date, time and two-digit padding moved into the new `shared/ui/fmt.rs`.

`PageSnapshot` keeps its twelve literal fields rather than becoming an enum: one page is published per frame, so an enum would only rename them; it waits for a second consumer.

### Deferred

- `Ui::env` (`lang` / `theme` in the declaration context, replacing 199 `Msg::X.bytes(lang)` calls): a mechanical swap that only saves one argument, while `Ui` already takes 13,048 of 13,312 B.
- `ROUTES` / `DESCRIPTORS` tables: `route()` is a `const fn` that `path()` / `from_path()` const-evaluate, so a table would push both to run time; services are owned values, so `get` / `service_mut` cannot look one up either.

### Measured

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: core **594** + app **676**, 0 failed |
| Format / lint | `cargo fmt --all -- --check` clean; `cargo clippy -p iot-core --all-targets -- -D warnings` and `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` pass |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: this round only touched hit testing and repaint entry points, so the 32 rows' pixels are unchanged |
| Images | S3 **1,940,448 / 6,291,456 B** (30.84%); C6 **1,734,064 / 6,291,456 B** (27.56%) |
| S3 main stack | `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2738 = 94,168 B`, **36,824 B** left above the 57,344 B floor; serial `main stack 94168 B`, peak 15,144 B |
| Flashing | One write each to S3 and C6; both serial logs print `this boot is healthy` |

## The dialog moves into the widget

`Planner` used to spread the whole dialog across the page: a `Wheels` enum naming the inline wheel, the date wheels and the time wheels; `DIALOG_RECT`, `WheelDrag`, `picker_drag`; three separate states for the date wheels, the month grid and the time wheels; and a per-gesture decision about which set to move. The page was compositor, geometry owner and gesture arbiter at once, and `GalleryIntent::Wheel` carried an `area` so `apply` could find the right set.

This round split it by "whoever draws it owns it":

- `wheel::Grab` holds one press end to end — the press stops the glide, each sample follows the finger, the lift snaps or picks the row — over `shared::ui::scroll::Drag`. `wheel::Columns` lets one wheel (`WheelState`) and a column set (`DateWheels`, `TimeState`) share the same per-column drag; the month-length clamp stays in `DateWheels`' own `drag` / `release` / `tap_row`.
- `picker::Dialog` owns the overlay rect, the open kind, the date wheels, the month grid, the time wheels and the current `Grab`. `hit` answers OK / cancel / prev-next month / day cells, `column_at`, `step` and `end` own the wheel gesture, and `declare` / `draw` declare the card and its four column slots and paint them. The page passes only the overlay and three runs of copy (title, cancel, ok); `DIALOG_RECT` is gone.
- `GalleryIntent::Wheel` loses `area` and `WheelEnd` loses `column`: `bind` routes by whether the dialog is open and which `Grab` holds the finger, and `apply` hands the intent to `Dialog` or the page's inline `WheelState`. The old "an unknown wheel code moves nothing" guard disappears with the enum — there is no code left on the wire to forge.
- The slot-order assert moved from `planner.rs` to `widgets/mod.rs`: `calendar < wheel < rating < color_picker < picker::SLOT`, and `picker::COLUMN + 3 <= PAINTS`. `Style::at(rect)` replaces every page's `absolute + left/top/width/height`, and `page::OVERLAY` replaces two overlay constants.
- `PickerOpen` / `PickerView` moved into `picker.rs` with `Dialog`; `snapshot.rs` only re-exports them, and the `MonthView` / `TimeView` imports shrank.

The golden fingerprints are unchanged: declaration order, slots, styles and the fingerprint salt all stayed the same (the card holds `SLOT` even while closed with state `open | lang << 8`, and the four columns are declared only when open).

### Measured

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: core **594** + app **676**, 0 failed |
| Format / lint | `cargo fmt --all -- --check` clean; `cargo clippy -p iot-core --all-targets -- -D warnings` and `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` pass |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 32 rows' pixels and both `Planner` fingerprints are unchanged |
| Images | S3 **1,940,528 / 6,291,456 B** (30.84%); C6 **1,735,184 / 6,291,456 B** (27.58%) |
| S3 main stack | `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2758 = 94,136 B`, **36,792 B** left above the 57,344 B floor; serial `main stack 94136 B`, peak 15,176 B |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` and C6 `/dev/cu.usbmodem14201`; both serial logs print `this boot is healthy` |

## Hit testing and ownership

After the dialog moved out, two things still had the page recompute them: hit testing and the inline wheel's latch.

- **Hit testing**: press and tap first asked `scroll.area().rect`, then read the calendar / stars / swatch / hour wheel rectangle through `layout.slot`. All four leaves declare one `custom_state` carrying both tag and slot, so `layout.hit(x, y)` returns the same geometry as `Hit { tag, rect }` and also applies the scroll box's clipping. The page now compares `hit.tag` alone; `picker_at`, `inline_point` and the three `slot` lookups in tap are gone.
- **Ownership**: the inline wheel used to keep a `WheelState` plus an `inline_grab` on the page, and `apply` / `bind` / `on_hide` each wrote their own `filter` / `take_if`. The new `wheel::Wheel` bundles the state with its live `Grab`; the page calls `step` / `end` / `held` / `cancel`, the same shape as `picker::Dialog`.
- **Tests**: no test reached `picker::Dialog`'s month branch (a 320×228 body only fits three wheels). A new 480×320 case opens `Month`, taps a day for `Hit::Day`, taps the next-month arrow for `Hit::NextMonth`, then runs `pick_day` / `turn` / `commit` and checks that crossing a month clamps day 31 to 28.

The `GalleryIntent` wire shape is unchanged and `area` did not come back; `bind` still re-decides the target from `dialog.open()`, matching the event model where `bind` and `apply` run as a pair — the ecosystem equivalent is pointer capture.

### Measurements

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: core **594** + app **677**, 0 failed (one new month-grid case) |
| Format / lint | `cargo fmt --all -- --check` clean; `cargo clippy -p iot-core --all-targets -- -D warnings` and `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` pass |
| Target checks | `moon run iot:check-host` / `check-s3` / `check-c6` all pass |
| Golden | Not re-recorded: the 32 rows' pixels and both `Planner` fingerprints are unchanged |
| Images | S3 **1,940,640 / 6,291,456 B** (30.85%); C6 **1,735,040 / 6,291,456 B** (27.58%) |
| S3 main stack | `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2758 = 94,136 B`, **36,792 B** left above the 57,344 B floor; serial `main stack 94136 B`, peak 15,176 B |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` and C6 `/dev/cu.usbmodem14201`; both serial logs print `this boot is healthy` |


## Paint ownership: the leaf brings its painter (2026-11-28)

- **Problem**: `Descriptor::with_custom` let a page build its tree in `view`, then paint every self-drawn leaf itself by matching on a slot. A new self-drawn component meant editing the page, renumbering `PAINT_SLOT`s and possibly hitting `PAINTS = 8`; `Widget` only had `build`, and a node kept just `slot + state`.
- **Fix**: `Widget::build` hands `Ui::custom_state(style, state, painter)` a closure at the declaration site. `Ui` keeps a fixed eight-cell `[Option<Box<dyn Paint + 's>>; PAINTS]` side table in declaration order, and `draw_all` calls it by the node's `slot`. `NodeKind::Paint`'s `slot` is now only a damage fingerprint and side-table index, never supplied by the page.
- **API**: `Custom` / `no_custom` / `Descriptor::custom` / `with_custom` / `Ui::paint_rect` / `Layout::slot` / `Tree::paint_rect` are gone; `Ui::paint` and `paint_measured` take no callback. Geometry comes only from `Layout::rect(tag)` and `Hit`.
- **Components**: `Calendar::new(tag, year, month, day)`, `HourWheel::new(tag, view, labels)`, `Stars::new(tag, count, whole)` and `Swatch::new(tag, picker)` paint themselves; `PickerView::declare(ui, overlay, lang)` declares the card and its 0..3 columns; `PAINT_SLOT` / `SLOT` / `COLUMN` and the `widgets/mod.rs` order assertion are deleted.
- **Pages**: `planner` / `advanced` / `data` / `list` / `records` / `widgets` / `extended` / `attitude` / `audio` / `network` drop `custom` and `with_custom`; the `list` feed, the `widgets` / `extended` keyboards and the `attitude` dial gain a tag (the keyboard uses 900, outside the dense control enum).
- **Cost**: at most eight small `Box` allocations per frame; the S3 image grows by 40,464 B and C6 by 28,144 B, the main-stack budget is 94,232 B with a 15,016 B peak, leaving 36,888 B. Pixels and both `Planner` fingerprints are unchanged.

### Measurements (2026-11-28)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: core **594** + app **677**, 0 failed |
| Format / lint | `cargo fmt --all -- --check` clean; `cargo clippy -p iot-core --all-targets -- -D warnings` and `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` pass |
| Target checks | `moon run iot:check-host` / `check-s3` / `check-c6` all pass |
| Golden | Not re-recorded: the 32 rows' pixels and both `Planner` fingerprints are unchanged |
| Images | S3 **1,980,992 / 6,291,456 B** (31.49%); C6 **1,763,328 / 6,291,456 B** (28.03%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd26f8 = 94,232 B`; serial `[DISPLAY] stack peak 15016 B of 94232 B` |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` and C6 `/dev/cu.usbmodem14201`; both serial logs print `this boot is healthy` |

## Input ownership: component tags, `Target` and one dispatch (2026-11-29)

> Later the same day: `services/gallery.rs` is gone and `GalleryPage`/`GesturePage` folded into `LocalPage`'s default methods (next section). This one keeps the shape of the time.


- **Problem**: the six gallery pages each wrote the same order — an overlay takes the tap first, a finger already owned by a control goes next, and only an unclaimed event asks the scroll box — so a page's `bind` spelled the order again and a change meant editing six files. A widget family's tag also lived in the page: each family took one `Action` variant, the page turned a point into `(tag, value)`, and the component only knew its rectangle.
- **Order**: `GesturePage::route` in `services/gallery.rs` dispatches on `Stage`: `Modal` (an overlay owns the panel) → `Held` (a finger already belongs to a control) → `Fresh` (ask `fresh_bind`, fall to `Scroller::bind` only on a miss). `Held` never falls through to the scroll box, so a drag's lift is not also read as a scroll; a `Fresh` page guards with `!scroll.dragging()` so the lift after a drag picks nothing. A page's `bind` is just `self.route(op, &Target::new(layout, &op.event))`.
- **Pre-hit**: `shared/ui/target.rs` hits the `Layout` once at the input boundary. `Press` / `Tap` carry a point, so they are hit before the page sees them and the result travels down; `Drag` / `Swipe` carry only a finger, because the hit already belongs to the owner. `Target::control(tag)` yields a `Hit` only when that control is the one under the point, so a page no longer reads a rectangle and checks containment itself.
- **Tags belong to components**: `table` / `chart` / `gauge` / `heatmap` / `pager` / `carousel` / `dots` / `reorderable_list` / `keypad` / `keyboard` / `picker` / `dialog` / `popup_menu` / `sheet` / `tree_view` / `timeline` each export `TAG` (plus `CARD` / `ROW` / `ITEM` / `OK` / `CANCEL` / `PREV` / `NEXT` / `DAY`) and the function that turns a point into `(tag, value)`. A page's `Action` therefore holds only the buttons it draws itself: `planner` 4, `data` 6, `advanced` 13, `extended` 7, `feedback` 4, and `records` none at all.
- **Not done**: a `Control` table / retained component registry. It needs stateful components and the page to hand out `&mut` slices, while components today are stateless declarations over page-owned records; a registry would rework the `Ui` lifetime, the `&mut` split and the eight-cell painter side table to save one `match` per page. The safety net is each page's explicit `tags()` list test: a repeat within a page fails `assert_eq!(drawn, expected)`, and a repeat across pages is separated by the `Layout`'s page stamp.
- **Unchanged**: the `GalleryIntent` wire shape, the `area` field, `text`'s two regions plus width pass, `list` / `Feed` virtual rows, the 32 golden rows and both `Planner` fingerprints.

### Measurements (2026-11-29)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: core **594** + `aec_erle` **10** + app **677**, 0 failed |
| Format / lint | `cargo fmt --all -- --check` clean; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` passes (the four existing `--all-targets` warnings remain in untouched `i18n/lang.rs`, `render/engine/test_support.rs`, `render/screen/painter.rs` and `services/tests.rs`) |
| Target checks | `moon run iot:check-host` / `check-s3` / `check-c6` all pass |
| Golden | Not re-recorded: the 32 rows' pixels and both `Planner` fingerprints are unchanged |
| Images | S3 **1,950,608 / 6,291,456 B** (31.00%); C6 **1,745,376 / 6,291,456 B** (27.74%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd26f8 = 94,232 B`, **36,888 B** left above the 57,344 B floor; serial `main stack 94232 B`, this boot's peak **40,488 B** |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` and C6 `/dev/cu.usbmodem14201`; both serial logs print `this boot is healthy` |

The peak is higher than the previous record's 15,016 B: `Scroller::measured` runs one headless layout per page at construction (a `Ui` of about 13 KB plus the page's `view` locals), and the peak is the maximum over the whole boot. A/B measurement: a separate tree at HEAD (`356b74ed`, which has `measured` but not this round) flashed to the same S3 also peaks at **40,488 B**, so this round does not change it; 40,488 B is still below the 57,344 B main-stack floor, with 53,744 B to spare.

## Pages and services split apart: `services/` keeps two kinds of module (2026-11-29)

- **Problem**: `services/gallery.rs` was the input scaffolding the six gallery pages shared; `GalleryPage::PAGE` made every page compare its own wire code, and each page still carried its own copy of `gallery_intent` beside `GesturePage::route`. `Service::apply` took a `&Layout`, so the business half read geometry too: the lighting sliders, the widgets track, planner's wheel and swatch, the records list and data's menu anchor all called `layout.rect` inside `apply`.
- **Rule**: `services/` holds only Pages (`impl LocalPage`: layout, widgets, gesture translation) and Services (`impl Service`: business); neither calls the other, cross-page talk goes through `BusinessIntent` alone, a cross-page input skeleton is not built here, dispatch lives only in `services/mod.rs`, and `apply` touches no layout because boxes are measured in `remeasure`.
- **How it landed**:
  - `services/gallery.rs` is gone. `route`/`scroll_bind`/`fresh_bind`/`modal`/`held`/`action_tap` became `LocalPage` default methods, and `Stage` plus the `PAGE` constant went with it (an associated constant would break `&dyn LocalPage`).
  - `Service::apply(&BusinessIntent, &mut DeviceState)` lost its `&Layout`. A page's own gesture vocabulary goes through the new `Service::gallery(GalleryIntent, &mut DeviceState)`: the `Gallery { wire, intent }` arm of `Services::apply` resolves `PageId::from_code` and calls that page, so the six `gallery_intent` copies and the per-page `wire` comparisons both disappeared.
  - New `LocalPage::remeasure(&mut self, &Layout)`: the framework calls it each frame before any intent, and the page keeps the boxes `apply` needs (planner's wheel and swatch, advanced's pager and carousel, data's menu anchor, the records list, the lighting and widgets slider tracks).
  - `Scroller::bind` no longer answers a `Tap` on the page's behalf (that was the bottom layer dispatching page buttons); the buttons a page draws claim their own with `LocalPage::action_tap::<Action>(target)`. `GalleryIntent::Drag` carries a `tag`, `Scroller::apply` moves only `tag == 0` drags, and records' `handled` flag could go.
  - A slider coordinate never enters an intent: `LightingIntent::{Slide,Tap}` and `WidgetsIntent::Slide` carry `pct`, `bind` converts against the frame's `Layout`, and `apply` only writes the value.
  - Tags moved into one value space: `shared/ui/tag.rs` declares `#[repr(u16)] enum Slot` plus a `Tag` trait, all sixteen widget families' `TAG` became `Slot::X as u16`, and `tree_view`'s 100 (which collided with `calendar`) became 101. `a_page_never_draws_one_tag_twice` pins it.
  - A cross-domain write returns to its record: `settings` no longer calls `clicks().set()` itself; `Effects` gained `clicks: Option<(ClickPattern, u16)>`, installed by `write.rs::apply_effects`. `outage_announced` moved from `NetworkState` to `DeviceState` (`note_outage_once()`), and `NetworkState::apply`/`report` take `&mut bool`.
- **Boundary tests**: `every_service_module_is_a_page_or_a_service` (a top-level module under `services/` must be one of the two; a service's own submodules are allowed) and `apply_never_reads_the_layout` (`apply` takes exactly three parameters and never names `Layout`); `a_service_does_not_import_another_service` now reads shipping code only (it used to scan a page's test fixtures). `shared/` is nine buckets now, with `scroll` added to `the_shared_buckets_are_the_nine_the_taxonomy_names` and `every_shared_bucket_has_two_product_readers`.
- **Unchanged**: the wire shape of `GalleryIntent`, the 32-row golden table, `Scroller`'s scroll and bounce, `text`'s two regions, and the virtual rows of `list`/`Feed`.

### Measurements (2026-11-29)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test` green: core **594** + app **679**, 0 failed |
| Tool tests | `cargo test -p iot-tool`: **47 passed** (`module_boundaries` **33**) |
| Format / lint | `cargo fmt --all -- --check` silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-s3` / `check-c6` all pass |
| Golden images | Not re-recorded: the 32 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,956,432 / 6,291,456 B** (31.10%); C6 **1,752,224 / 6,291,456 B** (27.85%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd26f8 = 94,232 B`, **36,888 B** left above the 57,344 B floor; serial `main stack 94232 B`, this boot's peak **40,568 B** |
| Flashing | One write each to S3 and C6 (with `IOT_PORT` given explicitly); both serial logs print `this boot is healthy` |

## The input stage moves into `bind`: the planner emits settled records (2026-11-29)

- **Problem**: the previous round took `&Layout` out of `apply`, but the planner's `bind` still only ran `GestureLayers::route` and handed `BusinessIntent::Gesture { tag, value }` to `apply`. The control state machines (the picker's press/cancel, the dialog's wheel arbitration, the inline time wheel) and tag decoding therefore stayed in the business half: `apply` held `settle`/`action` and compared `calendar::TAG` and `rating::TAG`, and `BusinessIntent` had become a general UI envelope.
- **Rule**: `apply` takes only a settled business value ("day 15 is chosen"); the intermediate process belongs to `bind`. A page's input stage may advance its own controls, and `BusinessIntent` carries no tag, `rect` or `value` — no control vocabulary.
- **How it landed**:
  - `GestureLayers::sample` answers the sample (`GestureIntent`) and `route` wrapped it as `BusinessIntent::Gesture`; five pure-logic pages still used `route` and only changed `fn bind(&self)` to `&mut self`.
  - `LocalPage::bind(&mut self)`; `Services::bind(&mut self)` uses `get_mut(here)`. `write.rs` runs `bind` then `apply_business` in one `apply_intent`, with no frame between them, so the timing stayed bit-for-bit.
  - The planner's `bind` is only `sample` → `deliver`: `deliver` hands the sample to `scroll`, `picker`, `dialog`/`inline`, and `tap` decodes the tag and returns `Option<PlannerIntent>`. `apply` matches only the five arms of `BusinessIntent::Planner`: `TurnMonth(i8)`, `PickDay(u8)`, `Rate(u8)`, `SetDate{year,month,day}`, `SetTime{hour,minute,second}`; `settle` and `action` are gone.
  - `picker::Dialog::apply(tag, value) -> Option<Answer>` (`Handled` / `Commit`) stays as a control-internal API; `date_picker::MonthDay::pick` became `set_day` (it writes a value); `rating::apply` is gone (the page writes `rating` directly).
  - `Scroller::bind` split into `sample` plus a thin `bind` wrapper, so the scroll tests still speak `BusinessIntent`.
  - Test side: `support::translate` takes `&mut Services`; `DeviceManager::translate(&mut self, op)` is the `#[cfg(test)]` input entry, and the eight `manager.services()` translation calls use it; the planner fixture calls `tap(tag, value)` on the page and then `apply`s the returned `Some`.
- **Boundary test**: `the_planner_settles_records_without_reading_the_gesture` asserted the planner's `impl Service` body names no `GestureIntent`/`tag`/`rect`/`value` (comments and tests stripped, cut by `item_end`).
- **Unchanged**: `GestureIntent` stays the page's sampling vocabulary (tag/`rect` at that layer); the `GalleryIntent` wire shape; the 32 golden rows and both `Planner` fingerprints (`0x60b8ab8a` / `0x3371ef3a`).

### Measurements (2026-11-29)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test` green: core **594** + app **681**, 0 failed |
| Tool tests | `cargo test -p iot-tool`: **50 passed** (`module_boundaries` **36**, +1 this round) |
| Format / lint | `cargo fmt --all -- --check` silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-s3` / `check-c6` all pass |
| Golden | Not re-recorded: the 32 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,952,224 / 6,291,456 B** (31.03%); C6 **1,747,072 / 6,291,456 B** (27.77%) |
| S3 main stack | serial `main stack 94232 B`, this boot's peak **40,488 B** (the same as the previous A/B baseline; unchanged this round) |
| Flashing | One write each to S3 (`/dev/cu.usbmodem1442301`) and C6 (`/dev/cu.usbmodem14201`); both print `this boot is healthy`; C6 lands on `Headless`, S3 on `Menu` |

## Demo pages stay UI-only: page state returns to the page, components take their state with them (2026-11-30)

- **Problem**: the nine `SectionUi` demo pages still sent their verbs through `BusinessIntent` into `apply` and wrote records there; a page's scroll, paging, reorder, reveal and field state was split between the page and `shared/snapshot.rs`, and one state machine (pager / carousel / reorder / reveal / field) was written again per page. The glass breath hung off the page snapshot, and date/time travelled as bare fields between the planner and the pickers.
- **Rule**: a demo page is a pure UI example — it consumes its verbs in `bind`, `impl Service` is empty, and `apply` takes no page gesture; page-private records stay in the page module, and only state more than one page reads enters `DeviceState`; a reusable component takes its input logic, conversion and state with it.
- **How it landed**:
  - `BusinessIntent::{Gesture, Planner, Widgets, List, Text}` and their dispatch arms are gone; `WidgetsIntent` / `ListIntent` / `TextIntent` moved into their page modules, `GestureLayers::route` and `Scroller::bind` are deleted, and pages keep only `sample`.
  - The nine demo pages leave `apply` empty; `AdvancedState` / `FeedbackState` / `ExtendedState` / `DataState` / `RecordsState` / `WidgetsState` / `TextContent` live in their page modules again, and `snapshot()` composes the flat published snapshot.
  - New `PagerState` / `CarouselState` / `ReorderState<N>` / `Reveal` / `keyboard::Field<N>` / `slider::pct_at`; Advanced, Records, Data, List, Widgets and Extended use them. The slider's inverse is knob-centre based, so the widgets right-edge expectation moved from 99 to 100.
  - P2: `Glow { scope, breath }` enters `DeviceState`; Lighting writes `state.glow` and the projection reads the same record; `LightingSnapshot` and `PageSnapshot.lighting` are gone.
  - P3: `MonthDay` / `TimeOfDay` enter `shared/model/time.rs`, `picker::Commit::{Date(MonthDay), Time(TimeOfDay)}`, and the planner snapshot and view share the value types; `calendar`'s `days_in_month` / `first_weekday` moved to `time.rs`.
- **Boundary test**: `the_section_ui_demos_leave_apply_empty` asserts that all nine demo pages' `impl Service` bodies are empty, replacing the old planner `apply` assertion.
- **Unchanged**: the 32 golden rows and both `Planner` fingerprints (`0x60b8ab8a` / `0x3371ef3a`).

### Measurements (2026-11-30)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: core **594** + `aec_erle` **10** + app **681**, 0 failed |
| Tool tests | `cargo test -p iot-tool`: **50 passed** (`module_boundaries` **36**) |
| Format / lint | `cargo fmt --all -- --check` silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 32 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,951,072 / 6,291,456 B** (31.01%); C6 **1,744,816 / 6,291,456 B** (27.73%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd25b8 = 94,552 B`, **37,208 B** left above the 57,344 B floor; serial `main stack 94552 B`, this boot's peak **39,192 B** |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` and C6 `/dev/cu.usbmodem14201` (explicit `IOT_PORT`); both serial logs print `this boot is healthy` |

## Page/scroll refactor: `PageBody` / `ScrollPage` / one `ScrollFrame` (2026-12-01)

- **Problem**: the ten scrolling pages each wrote out `scroll: Scroll<N>`, a copy of their regions in `publish`, `area`/`moving` snapshot fields and the `LocalPage` members; every page record held its own scroll view, `PageSnapshot::scroll(page)` picked it back out per page, and `FrameSnapshot::animating()` repeated the page match. Page vocabulary also mixed `Descriptor`, `bind`, `on_show`/`on_hide` with business verbs.
- **Rule**: the scroll-free half of a scrolling page is `PageBody` (`view`/`publish`/`claim`/`handle`/`remeasure`/`tick`/`on_enter`/`on_leave`), and `ScrollPage<B, N>` adds only `B` and `Scroll<N>`: `on_input` asks `B::claim`, hands the rest to `Scroll::feed`, and returns the box's leftover intent to `B::handle`; `on_leave` resets the scroll before forwarding to the body. A frame carries one `ScrollFrame` (`PageSnapshot.scroll`), filled once by `Services::snapshot(page)`'s `scroll_frame(page)` from the shown page's host; page records no longer keep `area`/`moving`.
- **How it landed**:
  - Vocabulary: `Descriptor` → `PageDescriptor`, `LocalPage::bind` → `on_input`, `on_show`/`on_hide` → `on_enter`/`on_leave`, `publish(out)` → `publish(pages)`; page aliases keep their public names such as `FeedbackPage`.
  - The eight single-region pages (menu/widgets/data/extended/advanced/feedback/records/planner) move to `ScrollPage<PageBody, 1>`; `text`/`list` keep their own hosts but each writes `frame()` to fill the `ScrollFrame` (text with header/gutter, list with no thumb).
  - `ScrollFrame::{of,new,views,first,settled}`; the default `count` is `MAX_SCROLL_AREAS`, so reading `first()` during construction cannot go out of bounds. `shift()`, `PageSnapshot::settled()` and `FrameSnapshot::animating()` read that one frame; `animating` only adds `widgets.spinning`, `advanced.autoplay` and `planner.dialog.moving`.
  - Tests and boundaries: `layout_of`/`layout_at` are generic over `ScrollPage<B, N>`; `module_boundaries` allows a page's `crate::services::{ScrollPage, PageBody}` and accepts `impl PageBody`; the empty-`apply` demo guard accepts the body shape too.
- **Unchanged**: the 38 golden rows and both `Planner` fingerprints.

### Measurements (2026-12-01)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: app **713 passed**, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **53 passed** (`module_boundaries` **39**, `page_table` **4**) |
| Format / lint | `cargo fmt --all -- --check` (root and `apps/iot`) silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,951,360 / 6,291,456 B** (31.02%); C6 **1,749,120 / 6,291,456 B** (27.80%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`, **34,776 B** left above the 57,344 B floor; serial `main stack 92120 B`, this boot's peak **38,024 B** |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset) and C6 `/dev/cu.usbmodem14201` (hard reset); both serial logs print `this boot is healthy` |

## Raw input belongs to the component: `feed::Host` absorbs the finger and the edges (2026-12-02)

- **Problem**: the List page still kept seven states of its own — press, horizontal reveal, selection, edge wait — and `on_input` matched `GestureEvent` for coordinates, handed them to `press`/`drag_to`/`release`/`tap` through a `ListIntent` that only forwarded. `Feed` owned the scroll and the two latches, so "the gesture of one list" was split in half between page and component: the component knew no finger, the page knew `ROW_H`, `REVEAL_MAX` and the edge clock. Migrating any widget meant copying that skeleton again.
- **Rule**: a stateful component owns its raw input. `feed::Host` absorbs `Press`/`Drag`/`Tap`/`Swipe`/`LongPress` and the edges' fake work; the page only calls `consume`/`tick`, receives an `Event`, and turns it into a data change. The page no longer matches `GestureEvent` and never sees a coordinate. A component publishes the finger's effect (`feed::View`) and its own copy, while the page still supplies the rows (`Source`).
- **How it landed**:
  - `Feed` merged into `Host`: scroll, the refresh/more latches, `Drag`/`Finger`, `Reveal`, selection and the edge wait now share one record; `Host::consume(&InputIntent) -> Option<Event>` and `Host::tick -> Option<Event>`, and `moving()` counts an edge in flight itself.
  - `feed::Event { Select(Option<u16>), Delete(u16), Edge(Edge) }`: a delete reports the visible row only, and the page removes the data then calls `Host::removed(rows)`; a refresh answers with `reloaded` (closing the reveal and clearing the selection), a page with `loaded(rows, end)`, a failure with `failed`.
  - `feed::View { pull, refresh, more, selected, reveal }` enters `ListSnapshot`, which now holds only `feed + loaded + removed`; `draw` takes `(&View, &dyn Source, offset, &Words, …)`, and the offset still comes from the one `ScrollFrame`.
  - `LocalPage::frame()` defaults to an empty frame; `ScrollPage` uses `ScrollFrame::of`, and `text`/`list` override it. `Services::snapshot` calls `self.get(page).frame()`, `service_mut`'s twenty page arms delegate to `get_mut(page)`, and `scroll_frame` is gone.
  - A page's record is its snapshot: the `XxxState` types in widgets/extended/feedback are gone, and `publish` fills the keyboard's `focus`/`text` through `..self.view` instead of a field-by-field `snapshot()`.
- **Boundary**: `shared/ui` may not depend on `shared/snapshot`, so `Host` does not produce a `ScrollFrame`; the page's `frame()` assembles it. `module_boundaries`' `the_ui_stays_below_frame_data` caught the single `use crate::shared::snapshot` line in `feed.rs` at once; that edge has no exemption.
- **Unchanged**: the 38 golden rows and both `Planner` fingerprints were not re-recorded.
- **Next round**: done in the next section (multi-finger `Scroll<N>`, `Grip`, demo row tables).

### Measurements (2026-12-02)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: app **715 passed** (core 583 and `aec_erle` 10 green in the same run), 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **53 passed** (`module_boundaries` **39**, `page_table` **4**) |
| Format / lint | `cargo fmt --all -- --check` (root and `apps/iot`) silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,952,416 / 6,291,456 B** (31.03%); C6 **1,751,360 / 6,291,456 B** (27.84%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`, **34,776 B** left above the 57,344 B floor; serial `main stack 92120 B`, this boot's peak **38,024 B** |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset) and C6 `/dev/cu.usbmodem14201` (merged.bin at `0x0`, hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## Multi-finger scroll, `Grip`, and demo row tables (2026-12-02)

- **Problem**: `Scroll<N>` had a single `Option<Drag>` slot, so Text's two regions could only be dragged in turn; Text therefore kept `TextIntent`, `claim`/`tracked`/`sample`/`handle`, and its own drag slots on the page, and its tests read page-private fields. Lighting's `grab: Option<(u8, LightingControl)>` was the same finger recorded a second time in the page. Records kept four parallel arrays for its samples, and Widgets wrote its three buttons, two chips and three radios out one `ui.add` at a time, so changing one sample meant touching several places.
- **Rule**: one drag slot per finger. `Scroll<N>`'s `drag` becomes `[Option<Drag>; MAX_LEASES]`: `claim` refuses only "this finger already holds a region" or "this region already has a finger", `release` finds the finger's own slot, and a `Drag` lands in a free one; a held region keeps its finger, and another finger may drag another region. Text moves to `Scroll<TEXT_AREAS>`; `TextIntent` and all page-level gesture matching are gone, and `on_input` is one `feed`. Lighting's `grab` moves into `shared/ui/grip.rs`'s `Grip`: a press binds `(id, tag)`, only that finger may slide or lift it, and another finger or leaving the page clears it.
- **Demo row tables**: Records' tree and timeline become `TreeDemo`/`EntryDemo` row tables, and the reorder list's detail is the one `Msg::Detail` it already was; Widgets' `ACTIONS`/`CHIPS`/`RADIOS` are tables. Declaration order and node count are unchanged, so the golden table is untouched.
- **Unchanged**: the 38 golden rows and both `Planner` fingerprints were not re-recorded.
- **Tests**: Text's 30 cases now use the `on_input` semantic entry (multi-finger, fling, hold, tap, third finger, leave); the existing table assertions in Records/Widgets cover the new tables directly.

### Measurements (2026-12-02)

| Item | Result |
| --- | --- |
| Host tests | `moon run iot:test`: core **583** + `aec_erle` **10** + app **718**, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **53 passed** (`module_boundaries` **39**, `page_table` **4**) |
| Format / lint | `cargo fmt --all -- --check` (root and `apps/iot`) silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,957,088 / 6,291,456 B** (31.11%); C6 **1,755,664 / 6,291,456 B** (27.91%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`, **34,776 B** left above the 57,344 B floor; serial `main stack 92120 B` |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset) and C6 `/dev/cu.usbmodem14201` (merged.bin at `0x0`, hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## Page idiom convergence: default `claim`, `paint`, and page furniture (2026-12-02)

- **Problem**: the eight scrolling pages each wrote a `fn claim` (always `gesture::sample(self, …)`) and an inherent `handle` forwarded by `impl PageBody::handle`; every `fresh` repeated "take the Tap → `target.hit()` → convert coordinates"; painters repeated `Theme::of(screen.theme)`; `data`'s three overlays each wrote `if open { tag + z } else { at }` plus `custom`; the field + keyboard block in `extended` and `widgets` was nearly identical; `widgets` still kept local `section`/`caption`, `Slider` had a `theme` field nobody set, and `TextPage::frame` hand-assembled the header and gutter.
- **Rule**:
  - `PageBody::claim` gets a default, `where Self: GestureSource + Sized`, that calls `gesture::sample(self, …)`; single-source pages stop writing `claim`, and only `planner` overrides it with `gesture::sample_layers` (four layers).
  - `handle` exists only in `impl PageBody`; the inherent `handle` plus forwarding is gone.
  - `gesture::tap_point(target, op)` returns `(Hit, x, y)` in one read, removing every `fresh` preamble.
  - `widgets::paint` / `paint_state` are palette versions of `Ui::custom` / `custom_state`: `Theme::of` is looked up once, the painter takes `&'static Theme`, and page declarations use `page::theme(snapshot)`.
  - `page::overlay(ui, open, z, tag, draw)` owns an overlay's open state, layer and tag; `page::typing(ui, focus, field, text)` owns the field + keyboard block and returns the keyboard node.
  - `ScrollAreaViewData::with_header(of, bar, header_px, gutter_px)` owns the text page's hand-built view; `Slider::theme` and the local `section`/`caption` are deleted (pages use `page::section` / `page::caption`).
- **Boundary (`module_boundaries`)**:
  - `the_gesture_order_is_written_once`: only `planner` contains `gesture::sample_layers(`; `services/mod.rs` contains `gesture::sample(` exactly once (the default `claim`).
  - `a_page_body_translates_gestures_in_its_source`: for a page with `impl PageBody`, `GestureEvent::` may not appear outside `impl GestureSource`.
  - `a_page_reads_its_theme_through_the_furniture`: `services/**` may not use `Theme::of(`; native `ui.custom(` is allowed only in `audio` (its painter needs `screen.probe` for the stack probe, not a palette lookup).
- **Unchanged**: the 38 golden rows and both `Planner` fingerprints were not re-recorded.

### Measurements (2026-12-02)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **718 passed**, 0 failed |
| Tool tests | `cargo test -p iot-tool`: **55 passed** (`module_boundaries` **41**, `page_table` **4**, 10 others) |
| Format / lint | `cargo fmt --check` silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,956,960 / 6,291,456 B** (31.11%); C6 **1,755,808 / 6,291,456 B** (27.91%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`, **34,776 B** left above the 57,344 B floor; serial `stack peak 38120 B of 92120 B` |
| Flashing | One write each to S3 (watchdog reset) and C6 (merged.bin at `0x0`, hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## Page records stored directly, `Grip` absorbed, and a third form (2026-12-02)

- **Problem**: `advanced` / `data` / `records` each had a page-private `*State` plus a `snapshot()` that copied fields into the published record one at a time, so a forgotten field silently dropped state; `color_picker::Touch` hand-wrote `Option<u8>` capture even though `Grip` was already the generic primitive. `development/iot/widgets.md` still said components had only Widget / Cell forms, leaving interactive controls that hold a finger and local state unnamed, so every new one had to invent a capture protocol again.
- **Rule**: a page holds its published record directly (`view: AdvancedSnapshot` and so on), and `publish` fills only the fields a component computes (pager / carousel / reveal / menu_anchor / reorder); `*State` and the field-by-field mirrors are deleted. `Grip` gains `const fn new()`, `color_picker::Touch` uses it, and `held` / `cancel` / `press` keep their semantics. The docs add a third form, **Controller**: holds a finger plus its own view state, does not read `DeviceState` and takes no page record. Placement is judged by "what it needs to know": geometry plus one view value goes to Widget / Cell, a finger plus local state to Controller, and reading/writing the page record or composing controls to the page. Add names, not abstractions: no registry, unified trait or macro.
- **Unchanged**: the 38 golden rows and both `Planner` fingerprints were not re-recorded; every page's tag-list test is untouched.

### Measurements (2026-12-02)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **718 passed**, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **55 passed** (`module_boundaries` **41**, `page_table` **4**, 10 others) |
| Format / lint | `cargo fmt --all -- --check` silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,957,088 / 6,291,456 B** (31.11%); C6 **1,756,032 / 6,291,456 B** (27.91%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`, **34,776 B** left above the 57,344 B floor; serial `stack peak 38120 B of 92120 B` |
| Flashing | One write each to S3 (watchdog reset) and C6 (merged.bin at `0x0`, hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## Raw input belongs to shared sources: `PageBody::layer` takes the pages' gestures (2026-12-02)

- **Problem**: the eight `PageBody` pages each wrote `impl GestureSource`, matched `GestureEvent` in the page and converted coordinates themselves; `fresh` in `widgets` / `extended` / `advanced` / `data` was the same "take the Tap → find the control → convert" block; `planner` also hand-wrote `claim` to override a four-layer order. A widget wrote drawing and hit testing once, and the page added a third copy.
- **Rule**: `PageBody` declares only the order of its input layers, `fn layer(&self) -> impl GestureSource + '_`; the default `claim` calls `gesture::sample(&self.layer(), …)` once. Widget modules implement `GestureSource` themselves: `keyboard::Field<N>`, `keypad::Pad`, `dots::Dots`, `PagerState`, `CarouselState`, `table::Rows`, `chart::Columns`, `tree_view::Rows`, `timeline::Rows`, `heatmap::Grid`, `calendar::Days`, `rating::Stars`, `ReorderState<N>`, `popup_menu::MenuSource`, `sheet::SheetSource`, `dialog::DialogSource`. `shared/ui/source.rs` holds `tap_point` / `tap_on`, `AnyTag`, `Tags<A>`, `Single`, and tuple and `&T` composition: `held` asks only the layer holding that finger, `fresh` short-circuits in order. `services/gesture.rs` keeps only `sample` / `sample_layers`.
- **Pages**: `menu` is `AnyTag`; `feedback` / `widgets` / `extended` / `advanced` / `data` / `planner` arrange widget sources and `Tags<Action>` in a tuple; `records` is `&ReorderState` plus tree, timeline and heatmap sources. The eight pages no longer import `GestureEvent` / `InputEvent` / `Target`.
- **Boundary (`module_boundaries`)**: every `impl PageBody` under `services/**` must have `fn layer(`, and may contain neither `GestureEvent::` nor `impl GestureSource for`; `the_gesture_order_is_written_once` now forbids a page from writing `gesture::sample_layers(` directly; `services/mod.rs` still contains `gesture::sample(` exactly once.
- **Unchanged**: the 38 golden rows and both `Planner` fingerprints were not re-recorded.

### Measurements (2026-12-02)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **721 passed**, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **55 passed** (`module_boundaries` **41**, `page_table` **4**, 10 others) |
| Format / lint | `cargo fmt --all -- --check` silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,957,968 / 6,291,456 B** (31.12%); C6 **1,756,256 / 6,291,456 B** (27.91%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`, **34,776 B** left above the 57,344 B floor; serial `stack peak 38120 B of 92120 B` |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset) and C6 `/dev/cu.usbmodem14201` (merged.bin at `0x0`, hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## Input grows out of the frame: `GestureSource` and `layer()` are gone (2026-12-02)

- **Problem**: a page's `layer()` listed its controls a second time, copying the frame's tree; every widget implemented `GestureSource`, and the page still wrote `fresh` per layer. Multi-instance widgets shared a module-level `TAG`, so a held finger could not tell them apart. Adding one control meant editing the widget, the source list and the page.
- **Rule**: the node carries its own interaction role — core's `Style::interact(role, a, b)` stores an opaque `Interaction { role, a, b }`, `Layout::path(x, y)` yields the hit chain topmost first by `(z_index, declaration order)`, and `Layout::by_tag(tag)` gives a held finger its landing spot back. The app's role constants live in `shared/ui/role.rs`, and only `services/gesture.rs::claim` reads their meaning: it walks `path`, takes the first tagged hit and turns it by role — `day_at` / `star_at` / `row_at` / `column_at` become a `Tap`'s `value`, while the box and coordinates go into `Wheel` / `WheelEnd` / `Point`; an untagged high-z backdrop makes `claim` answer `None`. A nonzero tag with `role == 0` is a plain `Tap`.
- **Held fingers**: `Pointers` binds each finger to the tag it landed on; `Services::on_input` reads `Pointers::tag` before `observe` takes the lease, and `Target::with_held` sends later events back to the same control, so no page pairs them itself.
- **Declaration sites**: a widget marks its role in its own `build` (`calendar`, `rating`, `wheel`, `color_picker`, `picker::Dialog`), while a page marks the canvases it draws in the `view` declaration (`table`, `chart`, `tree_view`, `timeline`, `heatmap`, `reorderable_list`, `pager`, `dots`, `carousel`) and its overlays (`MENU` / `SHEET` / `DIALOG`). Multi-instance widgets take a tag parameter instead of sharing a module-level `TAG`.
- **Removed**: `GestureSource`, `layer()`, `sample`, `sample_layers`, the tuple-composition macro, and every widget's `impl GestureSource`; `shared/ui/source.rs` became `shared/ui/role.rs`, flattened to module-level constants.
- **Boundary (`module_boundaries`)**: `the_gesture_order_is_written_once` requires no `fn layer(` / `gesture::sample` under `services/**`, exactly one `gesture::claim(` in `services/mod.rs` and one `pub fn claim(` in `services/gesture.rs`; `a_page_body_reads_no_raw_event` requires an `impl PageBody` page to contain neither `GestureEvent::` nor `impl GestureSource for`; `a_float_is_ordered_by_its_z_index` now reads `shared/ui/role.rs`.
- **Unchanged**: the 38 golden rows and the two `Planner` fingerprints were not re-recorded.

### Measured (2026-12-02)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **723 passed**, 0 failed |
| Core tests | `cargo test -p iot-core`: **583 + 10** passed, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **55 passed** (`module_boundaries` **41**, `page_table` **4**, 10 more) |
| Format / lint | `cargo fmt --all -- --check` silent; `cargo clippy -p iot-core --all-targets`, `-p iot-app --lib`, `-p iot-app --bin host-smoke` (host) all pass with `-D warnings` |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass; `moon run iot:build-s3` completes |
| Golden | Not re-recorded: 38 pixel rows and two `Planner` fingerprints unchanged |
| Images | S3 **1,963,648 / 6,291,456 B** (31.21%); C6 **1,763,504 / 6,291,456 B** (28.03%) |
| S3 main stack | `nm`: `_stack_start_cpu0 0x3fce9710 − _stack_end_cpu0 0x3fcd2f38 = 92,120 B`, **34,776 B** left above the 57,344 B floor; serial `stack peak 38168 B of 92120 B` |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset) and C6 `/dev/cu.usbmodem14201` (merged.bin at `0x0`, hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## Widgets declare themselves and resolve their own input: `gesture.rs` is a manifest (2026-12-02)

- **Problem**: the role was on the node, but the declaration was still scattered across pages — `table` / `chart` / `tree_view` / `timeline` / `heatmap` / `reorderable_list` / `pager` / `dots` / `carousel` had their tag, role, box and painter assembled by the page before calling `paint`; `services/gesture.rs` repeated every role's geometry in 21 `match` arms. Adding a widget meant touching the widget, the page and `gesture.rs`.
- **Rule**: a shared widget implements `Widget` and owns its box, tag, role and painter in `build`; the page writes only `ui.add(Widget::new(...).width(..).tag(..))`. Row-list widgets (`TreeView` / `Timeline` / `ReorderableList` / `Pager` / `Carousel`) carry fixed-length arrays so the data moves into the closure — a borrowed slice would pin `'s` to the caller.
- **Resolving**: each role module exports `resolve(hit, gesture) -> Option<GestureIntent>` and keeps its geometry (`row_at` / `day_at` / `star_at` / `column_at` / `key_at` / `cell_at`) in its own file; `services/gesture.rs` keeps only the hit-path walk in `claim` and a `role -> fn` manifest, with no geometry and no 21-arm `match`.
- **Layers**: `OVERLAY` and `layer(open, z, tag, role, a, b)` move from `shared/page.rs` to `shared/ui/widgets` (`shared/ui` cannot depend on `page` in reverse); `PopupMenu` / `Sheet` / `Dialog` own `open` / `anchor` / `edge` / `dismiss`, and a closed layer draws only a backdrop that answers no hit.
- **Keyboard**: `page::typing` now returns `bool`, and `keyboard::Keyboard` declares its own width, height, layer and role; the page no longer assembles a `Style`.
- **Boundary**: a new `a_page_does_not_wire_a_component_by_hand` forbids `role::` or `.interact(` under `services/**` (except `gesture.rs`); page-private canvases (`attitude` dial, `network` views, `list` feed) still use `paint` but carry no role and are not part of the shared vocabulary.
- **Unchanged**: 38 golden rows and two `Planner` fingerprints were not re-recorded; `Widget::build`'s signature and `Ui::add`'s lifetime bounds are untouched, so container closures still require `'static`.

### Measured (2026-12-02)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **723 passed**, 0 failed |
| Core tests | `cargo test -p iot-core`: **583 + 10** passed, 0 failed |
| Target checks | `moon run iot:check-host` / `check-s3` / `check-c6` all pass |
| Golden | Not re-recorded: 38 pixel rows and two `Planner` fingerprints unchanged |
| Images | S3 **1,961,200 / 6,291,456 B** (31.17%); C6 **1,763,824 / 6,291,456 B** (28.04%) |
| S3 main stack | Serial `main stack 91960 B`, `stack peak 38168 B of 91960 B` |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset) and C6 `/dev/cu.usbmodem14201` (hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## Gestures belong to the widgets; pages keep only their gaps: `handle_tap` / `handle_other` / `settle` (2026-12-03)

- **Problem**: `PageBody`'s default `handle_event` knew only `Tap`, so eight pages each wrote `handle_event` to take `Slide` / `SlideEnd` / `Key` / `Pad`; those branches were the same fact as the widget's own `TAG`, yet `PagerState` / `CarouselState` / `ReorderState` / `keyboard::Field` were still advanced by the page. `planner` overrode the whole method just to take one dialog commit after the controllers, and `on_leave` repeated `blur` / `close` / `reset` per page.
- **Rule**: the four controls implement `Controller` themselves (`handle_event` / `tick` / `reset`) and the page composes them through `controllers()`; `PageBody`'s default order is fixed as controllers → `handle_tap` / `handle_other` → `settle`, and a controller's `Handled` answer runs only `settle`. `handle_tap` gains a `rect` (the menu anchor comes from the touched frame, while `apply` still reads no layout), `handle_other` takes every non-Tap gesture, and `settle` is the hook that runs after the controllers whatever answered. The default `on_leave` became `controllers().reset()`.
- **Pages**: `advanced` keeps only `(pager, carousel)` plus the `Action` tap and drops `tick` / `on_leave`; `records` keeps only `reorder`; `widgets` / `extended` keep only `field`, with the slider and keypad moved into `handle_other`; `data` moves `Slide` / `SlideEnd` into `handle_other` and takes the `MenuOpen` anchor from `rect.bottom()`; `planner` moves the dialog commit from `handle_event` into `settle`. `menu` / `feedback` change signatures only.
- **Canvas pages**: `lighting`'s raw `GestureEvent` match, `Grip` read and `travel` move into `services/lighting/controller.rs::bind`; the page still owns the `Grip`, and `apply` remains the only place business state changes.
- **Small cleanups**: `text.publish` calls `self.text.published()`; `WidgetsAction` moves from `shared/intent/action.rs` back into `services/widgets`; the scroll-only `Text` / `List` use `PageDescriptor::scrolling(view)`; the four absolute layers on `network` go through `page::band`.
- **Unchanged**: no macros and no new abstraction layer; the 38 golden rows and both `Planner` fingerprints were not re-recorded.

### Measured (2026-12-03)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **730 passed**, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **58 passed** (`module_boundaries` **44**, `page_table` **4**, 10 others) |
| Format / lint | `cargo fmt --check` (root and `apps/iot`) silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 pixel rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,962,288 / 6,291,456 B** (31.19%); C6 **1,764,576 / 6,291,456 B** (28.05%) |
| S3 main stack | Byte-identical to a `git stash -u` build at the same HEAD: `_stack_end_cpu0 0x3fcd2fd8`, `_stack_start_cpu0 0x3fce9710` = **91,960 B**, **34,616 B** left above the 57,344 B floor; this round adds **0 B** of statics; serial `stack peak 38152 B of 91960 B` |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset) and C6 `/dev/cu.usbmodem14201` (hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## One event hook per page: `on_action` and a shared overlay state (2026-12-03)

- **Problem**: the previous round moved control gestures into `Controller`, but a page still had three event gaps: `handle_tap` for taps, `handle_other` for every other gesture, and `settle` for whatever ran after the controllers. `data` also kept its own menu anchor, closed each overlay by hand and closed them again in `on_leave`; `planner` had OK/CANCEL swallowed into `pending_commit` inside `picker` and pulled back with `take_commit`; the slider, keypad and reveal animation still had their non-tap gestures interpreted by the page.
- **Rule**: a page now has one event entry, `on_action(tag, value, state) -> Option<BusinessIntent>`. `PageBody::handle_event` does two steps only: ask `controllers()` first and stop at any `Handled`; only an unclaimed `Tap` reaches `on_action`, and every other gesture stops at the page. `handle_other` and `settle` are gone. Overlays share `overlay::State` (trigger / dismiss tag, open, anchor): the trigger's `rect.bottom()` becomes the anchor directly, and `dismiss` is claimed only while `open`, so the first closed overlay cannot steal the shared tag. `slider::SliderState`, `keypad::KeypadState` and `swipe_action::Reveal` implement `Controller`.
- **Pages**: `widgets` / `extended` each add one state controller and publish only its value; `data` switches to three `overlay::State` values plus `Reveal` and drops the `anchor` field, `close_overlays` and `on_leave`; `planner` handles `picker::OK` / `CANCEL` in `on_action` and calls `commit()` / `cancel()` itself; `menu` / `records` / `advanced` only rename the method and drop the `Rect` parameter.
- **Picker**: `pending_commit` / `take_commit` are deleted, `apply` keeps only PREV / NEXT / DAY, and OK and CANCEL arrive at the page as ordinary taps; the page remains the only place a record changes.
- **Unchanged**: no macros and no new abstraction layer; the 38 golden rows and both `Planner` fingerprints were not re-recorded; `list` and `lighting` stay outside `PageBody`.

### Measured (2026-12-03)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **733 passed**, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **58 passed** (`module_boundaries` **44**, `page_table` **4**, 10 others) |
| Format / lint | `cargo fmt --check` (root and `apps/iot`) silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 pixel rows and both `Planner` fingerprints are unchanged |
| Images | S3 **1,962,544 / 6,291,456 B** (31.19%); C6 **1,764,688 / 6,291,456 B** (28.05%) |
| S3 main stack | `_stack_end_cpu0 0x3fcd2fd8`, `_stack_start_cpu0 0x3fce9710` = **91,960 B**, **34,616 B** left above the 57,344 B floor; serial `stack peak 38152 B of 91960 B` |
| Flashing | S3 `/dev/cu.usbmodem1442301` (watchdog reset, `iot:flash-s3`) and C6 `/dev/cu.usbmodem14201` (`espflash write-bin` of merged.bin at `0x0`, hard reset), one write each; both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |

## One trait per page: `PageBody` merges into `LocalPage` (2026-12-03)

- **Problem**: `PageBody` and `LocalPage` each held half a page's face: `view`/`publish`/`controllers`/`on_action`/`on_tick`/`on_enter`/`on_leave` on the body, `on_input`/`frame`/`remeasure`/`descriptor` on the host. The eight scrolling pages therefore wrote two `impl`s (and `impl Service` was empty), while `on_tick` and `tick` shared a name with different meanings; `ScrollPage::tick` forwarded only `body.tick`, so after the previous round took `Scroll::tick` off the page, the eight hosted pages never advanced a glide (`text`/`list` keep their own host and were unaffected).
- **Rule**: `LocalPage: Service` absorbs `PageBody`, and `view` is the one required method; `publish`/`controllers`/`on_action`/`handle_event`/`on_tick`/`on_enter`/`on_leave`/`on_input`/`on_target`/`frame`/`remeasure`/`descriptor`/`tick` all default. `controllers` and `handle_event` carry `where Self: Sized`, so `&dyn LocalPage` still serves the input table. A scrolling page is a concrete `impl Service` + `impl LocalPage`, and `ScrollPage<B, N>` writes only the scroll half: seven forwards, plus `on_input`/`on_target` (`gesture::claim` → `Scroll::feed` → `handle_event`), `frame`, `remeasure`, `descriptor` (`scrolling`) and `tick` (advance the scroll, then the controllers, then `on_tick`); `on_leave` resets the scroll, resets the controllers and forwards to the page. `impl Service for ScrollPage` forwards `apply` to the body instead of staying empty.
- **Pages**: `planner` migrates first and the other seven scrolling pages follow the same shape; `widgets` moves its animation from `tick` to `on_tick` and no longer advances its controllers itself; `text`/`list`/`network`/`audio` keep their own input and only gain `impl Service`.
- **Boundary**: `module_boundaries` recognises `LocalPage` instead of `PageBody`; `a_page_reads_no_raw_event` and "boxes arrive with the intent" skip pages that implement `on_input`/`on_target`; `the_gesture_order_is_written_once` still requires exactly one `gesture::claim(` in `services/mod.rs`.
- **Tests**: `planner` gains `a_fling_advances_on_the_page_clock` (`fling` → `tick(16)` → `offset > 0`).
- **Unchanged**: no new trait, no macros and no new dependency; the 38 golden rows and both `Planner` fingerprints were not re-recorded.

### Measured (2026-12-03)

| Item | Result |
| --- | --- |
| Host tests | `cargo test -p iot-app --lib --no-default-features --features host`: **734 passed**, 0 failed |
| Tool tests | `cargo test -p iot-tool --no-default-features`: **58 passed** (`module_boundaries` **44**, `page_table` **4**, 10 others) |
| Format / lint | `cargo fmt --check` (root and `apps/iot`) silent; `cargo clippy -p iot-app --lib --no-default-features --features host -- -D warnings` clean |
| Target checks | `moon run iot:check-host` / `check-c6` / `check-s3` all pass |
| Golden | Not re-recorded: the 38 pixel rows and both `Planner` fingerprints are unchanged (no snapshot file in the diff; the golden tests pass) |
| Images | S3 **1,963,584 / 6,291,456 B** (31.21%); C6 **1,766,800 / 6,291,456 B** (28.08%) |
| S3 main stack | `_stack_end_cpu0 0x3fcd2fd8`, `_stack_start_cpu0 0x3fce9710` = **91,960 B**, **34,616 B** left above the 57,344 B floor; serial `stack peak 38152 B of 91960 B` |
| Flashing | One write each to S3 `/dev/cu.usbmodem1442301` (watchdog reset, `iot:flash-s3`) and C6 `/dev/cu.usbmodem14201` (`espflash write-bin` of merged.bin at `0x0`, hard reset); both serial logs print `this boot is healthy`, boot pages `Menu` on S3 and `Headless` on C6 |
