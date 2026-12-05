+++
title = "Advanced widgets and Feed"
description = "Component/page layering, gesture ownership, scrolling and Feed, rejected abstractions."
weight = 70
sort_by = "weight"

[extra]
source_file_hash = "23521de20a82291dfe5abd1075528a9746f24789"
translated_at = "2026-12-05T16:36:34Z"
+++

<!-- doc-audience: ai -->

# Advanced widgets and Feed

Every widget on the list in `docs/content/development/iot/widgets.md` has landed, plus `Feed` (list + pull-to-refresh + load-more). This note records only the current structure, the traps that fail silently, and the rejected abstractions; the size of each round's change belongs to `git log`.

> The vector face has been removed entirely; the only sizes left are the 12 / 24 px bitmap (`ui12.bin` magnified by a whole factor). `vector.bin` and `iot-tool outline` are history.

## Layering

Generic mechanisms go back to `iot-core`; page and feature knowledge go back to their own modules.

- **`services/` holds only two kinds of module**: Page (`impl LocalPage`: layout, widget filling, gesture translation) and Service (`impl Service`: business). Neither calls the other; cross-page traffic goes only through `BusinessIntent`; dispatch lives only in `services/mod.rs`; `apply` touches no layout, because boxes are measured in `remeasure`.
- **A page does only four things**: layout (`root` returns the value tree), widget filling, event translation, business handling.
- **A shared widget declares its own** tag, role, box and painter; the role-to-geometry conversion (`row_at` / `day_at` / `star_at` / `column_at` / `key_at` / `cell_at`) stays in the widget's file. `services/gesture.rs` keeps only the hit-chain walk and one `role -> fn` list.
- **A page-private canvas** (the `attitude` compass, the `network` view, the `list` list) may still `paint`, but it has no role and does not enter the shared vocabulary.
- `shared/` is nine buckets; `shared/ui` must not depend on `shared/snapshot` in reverse.

The boundary tests (`module_boundaries` in `iot-tool`) pin these down: `a_page_does_not_wire_a_component_by_hand` (`services/**` except `gesture.rs` must not contain `role::` or `.interact(`), `a_page_reads_no_raw_event`, `the_gesture_order_is_written_once` (`gesture::claim(` appears exactly once in `services/mod.rs`).

## The page's only trait: `LocalPage`

`LocalPage: Service`'s `root` is the only required item; `view` has a default (`PageContext` → `focus` → `root`), and `publish` / `controllers` / `on_action` / `handle_event` / `on_tick` / `on_enter` / `on_leave` / `on_input` / `on_target` / `frame` / `remeasure` / `descriptor` / `tick` all have defaults.

- The page's only event entry is `on_action(tag, value, state) -> Option<BusinessIntent>`. `handle_event` first asks `controllers()`, and any `Handled` stops there; only a `Tap` nobody claimed reaches `on_action`, and every other gesture stops at the page.
- `controllers()` and `handle_event` carry `where Self: Sized`, so `&dyn LocalPage` can still be an input table.
- A scrolling page is written as `impl Service` + `impl LocalPage`, and `ScrollPage<B, N>` writes only the scrolling half: it forwards `root` / `view` / `focus` / `publish` / `controllers` / `on_action` / `on_tick` / `on_enter` / `on_leave`, plus `on_input` / `on_target` (`gesture::claim` → `Scroll::feed` → the page's `on_target` → `handle_event`), `frame`, `remeasure`, `descriptor` (`scrolling`), `tick` (`scroll.tick` first, then controllers, then `on_tick`).
- `on_leave` defaults to `controllers().reset()`; `ScrollPage` first zeroes the scroll and resets controllers, then forwards to the page.

## The declaration layer is a value tree

Pages used to nest closures: `page::body(ui, |ui| { ... ui.row(style, |ui| { ... }) })`. Adding a wrapper, a condition or a loop meant moving closure boundaries; an early `return` inside an `if` had to cross a closure; and enough siblings produced a mix of `ui.row(... |ui| { for .. { ui.add(..) } })` and value types. Flutter / SwiftUI source reads as a tree; this read as a call stack. The difference is not syntax sugar but whether the structure can be composed from outside.

`Widget` still describes one node; composition now goes through `Children` next to `core::ui::widget`:

| Form | Meaning | Implementation |
| --- | --- | --- |
| `W: Widget` | one child | blanket `impl<W: Widget> Children for W` |
| tuple / `()` | siblings / empty | up to 24 (the `data` page is the longest) |
| `Option<W>` | `if` without `else` | the untaken arm declares nothing |
| `Either<A, B>` | `if`/`else`, two-arm `match` | `Either::new(cond, left, right)` |
| `Each<I, F>` | `for` | `I: IntoIterator`; the closure returns `Children` |

The containers `Column` / `Row` / `Stack` / `Wrap` / `ScrollView` and the leaves `Text` / `Node` / `Spacer` only forward their arguments to the existing `ui.column` / `ui.row` / ...; **the node count matches the closure form one for one**. The closure API was not removed: it is the engine; pages no longer call it directly.

The value tree deliberately omits: **keys** (the tree is rebuilt every frame; state lives in the snapshot, a page record or a Controller, and node identity carries no state); **`Visibility`** (`Option` keeps the subtree out of the declaration, so the node budget counts only what is on screen); **Environment / InheritedWidget** (`Theme` and the snapshot are passed explicitly); **lazy lists** (`Each` is for a fixed or budget-bounded set of rows, while a long list stays a Cell). These are consequences of the panel budget and pure per-frame declaration, not missing features.

Only the declaration layer moved. The page skeleton became `Body` / `Title` / `Caption` / `Section` / `Scroller` / `Scaffold`, and `Section` implements `Children` rather than `Widget` so it does not overlap the blanket impl. `Either::new` takes both arms directly, and `Left` and `Right` keep their own types.

**Reading rows and self-painted leaves are values too.** The formatters (`format_u16` / `format_i32` / `format_tenths` / `format_pair`, ...) return an owned `Fmt<N>` (`Deref<Target = [u8]>` + `AsRef<[u8]>`), so the call site prepares no stack buffer and a reading row is `Row::new(page::FIELD, (Text::new(label, page::RUN), Text::new(value, page::RUN)))`. `page::FIELD` is an 84 px fixed width (14 ASCII cells) with `between()`, `page::RUN` is `nowrap`, and the value slot `page::VALUE` is 66 px (11 cells) right-aligned, so a change in digit count never shifts the columns. A self-painted leaf is a `Paint<F>` (`Fn(&mut Canvas, Rect, Screen) + 'static`) value; `page::band` returns one, which replaced the `Mount` that threaded the `Ui` through a closure.

`Mount` is gone: it only served snippets that needed the `Ui` itself, and those are all expressible as `Widget` / `Children` values now (reading rows, `Either::new`, `Paint`, `Each`). `page::typing` went with it; the focused state is `Either::new(focus, (field, keyboard::Keyboard::new(text)), rest)`.

The node budget therefore rose from 64 to `MAX_NODES = 128`: one reading row went from a single `Mount` node to a `Row` plus two `Text`s, and the Attitude page's 33 rows still fit one declaration. `Ui` is heap-allocated by `Ui::boxed_with_height`, so doubling the nodes touches the heap (23,928 B, about 23.4 KiB), not the main stack. The one measurement a page does at construction is boxed the same way (`Ui::boxed_headless`): with twice the nodes, `Ui::headless` on the stack made the S3 panic at boot (`esp-rtos` task stack overflow).

### The page authoring entry: `root` + `PageContext`

`LocalPage` now requires only `root(&PageContext<'_>) -> impl Children`: a page returns its value tree directly. `PageDescriptor` still stores the `view` function pointer, and its default implementation first calls `PageContext::capture` to read the canvas once (`ground` and the camera-frame fingerprint), hands `LocalPage::focus` to `Ui::focus`, then calls `root(&ctx).build(ui)`. `PageContext` carries `snapshot` / `screen` / `ground` / `frame`, so a page never borrows `Ui` for `ui.screen()` or `canvas.ground()`; `focus` defaults to `0`, overridden by `widgets` / `extended`. All 20 pages now use `root`, and `ui.add(` no longer appears in a page; `ScrollPage` only forwards `root` / `focus` / `view`.

`Style` also gained `width_len` / `height_len` / `size_len` / `min_width_len` / `max_width_len` / `basis_len`, taking `Length` (`Px` / `Percent` / `Dp` / `Rem`) and otherwise identical to the pixel setters.

Sizes derive from `panel::{LINE, GLYPH, TOUCH_MIN}`, and a `const assert!` beside each constant pins the result on the current panel: `FIELD_W = 14 * GLYPH = 84`, `VALUE_W = 11 * GLYPH = 66`, menu `BUTTON_W = (CONTENT_W - 2 * GAP) / 3 = 98`, dial `DIAL = 8 * LINE = 96`, lighting row `CONTENT_W = page::CONTENT_W = 306` (label and value slot `6 * GLYPH = 36` each, slider `222`); the dialog `CARD_W = PANEL_COLUMNS * 3 / 4 = 240`, sheet `WIDTH = PANEL_COLUMNS * 11 / 16 = 220`, colour square `11 * LINE = 132`, wheel `56 × 132`, date-picker header `32`, avatar `24`, rating slot `44`, network dialog `256 × 118` and Text header `13` are derived too. Touch targets are filled out to `TOUCH_MIN = 44`: `Switch` / `Checkbox` / `Radio` wrap their original visual size in a 44×44 hit area, `Slider` is 44 high, `TreeView` rows are 44, keyboard keys 44, the `Accordion` header 44, calendar cell height 44, and `Wheel`'s minimum row height is 44; the lighting page therefore became `ScrollPage<LightingBody, 1>`, so its 44 px slider rows still scroll. Tests assert the interactive rectangles directly, and the golden fingerprints were re-recorded with the pixels.

## Gesture ownership

A node carries its own interaction role: core's `Style::interact(role, a, b)` stores `Interaction { role, a, b }`, `Layout::path(x, y)` hands the hit chain from the topmost layer down by `(z_index, declaration order)`, and `Layout::by_tag(tag)` lets a held finger fetch its landing point back. The app's role constants are gathered in `shared/ui/foundation/role.rs`, and their meaning is unwrapped in exactly one place, `services/gesture.rs::claim`.

- Walk `path` and take the first tagged hit, turn it by role into `Tap`'s `value`, or write the box and coordinates into `Wheel` / `WheelEnd` / `Point`; an untagged high-z backdrop makes `claim` answer `None` directly. A non-zero tag with `role == 0` is a plain `Tap`.
- `Pointers` binds each finger to its landing tag; `Services::on_input` reads `Pointers::tag` first, and `Target::with_held` returns later events to the same control.
- **Overlays follow z order**: `Style::z_index(u8)` + `Hit.z_index`; `Layout::hit` takes the hit with the largest `(z_index, declaration order)`. `overlay::State` unifies trigger / dismiss tag, open and anchor: the triggering control's `rect.bottom()` becomes the anchor directly, and `dismiss` is claimed only while `open`.
- **A backdrop must block the scroll region beneath it**: `Layout::blocked(x, y)` answers "is the topmost hit a backdrop", and under a backdrop `Scroll::feed` / `sample` neither records a press nor claims a drag. Otherwise the date dialog's OK gets stolen as a drag by the page's scroll region below.
- **The hand that stops a glide clicks whatever tag it pressed**: a click reads the press frame and press point, not the row the finger slid over; only a received `Drag` loses click eligibility.
- **Controllers**: `Controller` (`handle_event` / `tick` / `reset`) holds the finger plus its own view state, reads no `DeviceState` and takes no page record. `PagerState` / `CarouselState` / `ReorderState` / `keyboard::Field` / `slider::SliderState` / `keypad::KeypadState` / `swipe_action::Reveal` all implement it. Where it goes follows "what it needs to know": geometry + one view value goes into a Widget / Cell, finger + local state goes into a Controller, reading/writing a page record or composing controls goes into the page. **The criterion adds names, not abstractions**: the value tree unifies through `Children` alone, with no registry or macro.

## Scrolling and Feed

- **One finger, one drag slot**. `Scroll<N>`'s `drag` is `[Option<Drag>; MAX_LEASES]`: `claim` only refuses "this finger already has a region" or "this region already has a finger", and `release` finds its own slot by finger; once a region is held it belongs to its finger, and another finger can drag another region at the same time. The `text` page therefore migrated to `Scroll<TEXT_AREAS>` and no longer holds a gesture of its own.
- `Scroll` has one entry, `feed(op, layout, claimed) -> Option<GestureIntent>`: a finger already owned by a box (`owns(id)`) belongs to the box first, otherwise a page-sourced `claimed` wins, then it falls to the box taking it by tag and region. A page's `on_input` is fixed two-part: `gesture::claim` first, then `scroll.feed`.
- A press during a glide first calls `stop(id)` and remembers this hand: if the finger does not move again, the lift still counts as a click at the press frame's coordinates; once a `Drag` arrives, this finger only counts as scrolling.
- **`Feed` takes raw input into `feed::Host`**: scrolling, the refresh/more latches, `Drag`/`Finger`, `Reveal`, selection and the edges' fake work all live in one record. `Host::consume(&InputIntent) -> Option<Event>`, `Host::tick -> Option<Event>`; the page only translates an `Event` (`Select` / `Delete` / `Edge`) into a data change, no longer `match`es `GestureEvent` and no longer takes coordinates. Row contents still come from the page (`Source`).
- Pull `PULL_MIN = 28 px`, load `LOAD_AHEAD = 24 px`, footer `FOOTER_H = 26` is always counted in the content, and after `More::End` nothing is requested. The same row count is asked only once.

## Traps that fail silently

- **A canvas slot has no tag, so a tap is read as a drag**: the press point's `tag_at` yields 0, `Scroller::apply(Press)` claims the gesture as a drag, `dragging()` is true on the lift, and the page's Tap branch is skipped entirely. Tagged buttons work, so only the rows, bars, dials and cells inside self-drawn slots are all unclickable. A test must send `Press` before `Tap`; `Tap` alone cannot see this path.
- **An `absolute` child on the root is never measured**: flex / wrap / scroll place only in-flow children, an out-of-flow child is never measured by `layout_node`, and `paint_rect` returns `0×0`; `stack` is the only place that lays them out. `place_absolute` makes all four flows lay out out-of-flow children.
- **A scroll body with `grow(1) + basis(0)` measures zero wide**, and its labels are clipped to nothing; the scroll body and the `Tabs` / `Segmented` / `Stepper` / `NavigationBar` / `FilterChips` rows all need `stretch`.
- **The lift after a drag is still a `Tap`**: table rows, key cells and cards each select something when a drag ends. The page's Tap branch asks `Scroller::dragging()` first.
- **Wrapping `Dialog` in `ui.stack(grow(1).basis(0))` gives the scroll region zero height**: a stack is not a flex, so the in-flow `Scroller` row does not stretch. Keep the scroller in the normal flow and lay the Dialog over it as a sibling `absolute`.
- **Multi-instance widgets must not share a module-level `TAG`**: a held finger cannot tell which one it holds; the tag is passed in by the caller.
- **A scrolling page must have `ScrollPage::tick` call `scroll.tick` first**, otherwise the eight host pages' glides stop advancing.
- **A scrolling page that translates gestures itself must go through `on_target`**: `ScrollPage::on_target` settles `feed` first, then asks `body.on_target`; a body that only implements `on_input` (Lighting) therefore still sees Press / Drag / Tap. A lift the box swallowed never reaches the page, while the page's own claimed `Tap` and a slider lift still do.
- **A scrolling page's row width is `page::CONTENT_W`, not `PANEL_COLUMNS - MARGIN`**: the scroll region keeps 2 px of bar plus a 2 px gap on the right, so the panel-derived 310 clips the right-aligned value by 4 px; the lighting row pins `LABEL_W + SLIDER_W + VALUE_W + 2 * GAP == CONTENT_W` at 306 with a `const assert!`.
- **A slider lift must not snap the value back to the press point**: the recogniser reports `Tap` at the press point, so a slider that already followed this finger only clears its grip on the lift.
- **`Ui::custom_state`'s painter gets at most 10 small `Box`es per frame** (`PAINTS = 10`), and exceeding it hits an assertion.

## When a companion value is legal

Both rounds dealt with "should this bundle of values be packed", and the criterion was fixed first; miss one and it is just "the parameters" under a new name:

1. There is a single owner, and exactly one construction site;
2. The fields are determined a priori by the boundary it crosses, not assembled by one call;
3. It outlives a signature — across tasks, across frames, or still needed after the boundary;
4. The contents come from the receiver or the owner, not from something only the caller has at that moment;
5. The name is a domain noun, not a container name like `Args` / `Params` / `Frame`;
6. It really reduces dependencies, or crosses a boundary the signature itself cannot cross;
7. It contains no "optional, rarely used" fields.

The sources agree: Fowler's *Data Clump* and *Flag Argument*, J2EE's Context Object, Go `context`'s three uses, ISP. clippy's `too_many_arguments` threshold is 7, so "too many arguments" is not a reason by itself.

- **Legal companion values**: `Wiring`, `Io`, `NetCtx`, `ScreenContext`, `BootFacts`. `BootFacts` is the fact shared by safe mode's two sessions and unchanged across four items after boot; `heap_free` stays `fn() -> usize` because which heap boot got is only known after `run`. Two fences: `context_types_live_only_at_boundaries` (types ending in `Ctx` / `Context` must be exactly `NetCtx` and `ScreenContext`) and `a_bundle_is_built_where_it_is_owned` (the five companion values are constructed only in their owner's file and at the entry point).
- **A rejected bundle**: `Frame { bus, capture, network, dropped, readiness }` — the five fields share no concept, they were bundled only because `run_loop` uses them together, and the signature no longer says what it reads. `run_loop` now takes seven named parameters, exactly at clippy's threshold. `scan(ring, dropped)`, `hold(deadline, pause)` and `(mac, aps)` are likewise not bundled.
- **Single values that are not a clump**: `secured: bool`, `Report.station: bool`; changing them would move the driver contract for zero gain. No MAC newtype either: `embassy-net` / `smoltcp` already have `EthernetAddress([u8; 6])`.

## The i18n catalogs

`shared/i18n/msg.rs` keeps only the `Msg` enum, `ALL` (`cfg(test)`) and the dispatch by `Lang`; each language is one file (`en.rs` / `zh_hans.rs` / `zh_hant.rs`), so adding a language is one new file, one dispatch line and one menu chip. `Msg::ALL` is generated by the `messages!` macro from the same list, so there is no second list to drift. A page takes `lang` once at the top of `root` / `declare` and sends static words through the local `let t = move |msg: Msg| msg.bytes(lang);`; `format_*`, `const fn`s and helpers still take `lang` explicitly, and the language is never guessed from the environment.

What still gets assembled by hand, outside `Msg`, is the parameterised network line: `AP <name>`, `PASS <psk>`, `JOINING <name>`, `<verb> "<ssid>"?`. The static prefixes and verbs are in the catalog; the name and quotes are still bytes. A template waits for demand. The phase codes, the key legend, the `SHOW` / `HIDE` and `OPEN` marks, and the header's `AP` / `PSK` / `IP` / `ST ` stay ASCII.

## Rejected abstractions

- **A `Control` table / retained widget registry**: it requires widgets to hold state and pages to hand out `&mut` slices, while widgets today are stateless declarations plus a page-held record; turning that into a registry would rework the `Ui` lifetime, the `&mut` split and the eight-cell painter side table, all to save one `match` per page. The safety net is each page's explicit `tags()` list test.
- **`Ui::env`** (`lang` / `theme` in the declaration context): the local `t` already covers static words, so this would only save the `lang` passed to `format_*`; a purely mechanical swap that saves one argument, while `Ui` already takes 13,048 / 13,312 B.
- **`ROUTES` / `DESCRIPTORS` tables**: `route()` is a `const fn`, and `path()` / `from_path()` also rely on it for const evaluation, so a table would push both to run time; services are owned values, so `get` / `service_mut` cannot look them up in a table either.
- **Making `PageSnapshot` an enum**: only one page is published per frame, so an enum only renames it; wait until a second consumer really exists.
- **Moving the scroll host into `Services`**: reverted. The scroll region belongs to page layout — the region names, the `scroll` declaration and `error` are written only in the page's `view`; with the host in the runtime every page has to borrow `&mut Scroller` from `Services`, `bind` / `publish` each grow a lifetime clause, and all it buys is "the framework knows the offset".

## Current measurements

| Item | Result |
| --- | --- |
| host tests | `cargo test -p iot-core` 592 + 10 doc; `cargo test -p iot-app --lib --no-default-features --features host` 748, 0 failed |
| tool tests | `cargo test -p iot-tool --no-default-features`: 58 passed (`module_boundaries` 44) |
| golden images | 38 rows of pixels and both `Planner` fingerprints re-recorded; both `menu` rows re-recorded with the fifth language chip |
| images | S3 2,018,224 / 6,291,456 B (32.08%); C6 1,817,200 / 6,291,456 B (28.88%) |
| S3 main stack | serial `main stack 85,880 B`; second core `core 1 peak 2,912 B of 12,288 B` |
| flashing | One write each to S3 and C6, both print `this boot is healthy`; boot page S3 `Menu`, C6 `Headless` |
