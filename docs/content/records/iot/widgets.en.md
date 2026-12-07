+++
title = "Advanced widgets and Feed"
description = "Component/page layering, gesture ownership, scrolling and Feed, rejected abstractions."
weight = 70
sort_by = "weight"

[extra]
source_file_hash = "f36a376e54a896e88ef0d18f5fd5f3260f52fcf7"
translated_at = "2026-12-06T19:37:18Z"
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
- **A toast or marquee that is not in `animating()` never moves**: `FrameSnapshot::animating()` only knows scrolling, the spinner, autoplay and the picker; `ToastHost` expiry and `Marquee` travel both advance on `tick`, so a page that leaves `toast.open` / `widgets.marquee` out puts the frame loop to sleep right after the notice appears.
- **A toast's `bottom` is relative to the root content box, not the whole panel**: the root is already `CONTENT_BOTTOM` (228), so subtracting `FOOTER_ROWS` lifts the notice by a whole footer; `bottom = MARGIN` lands it in the strip above the footer (measured bottom edge 218).
- **A self-painted leaf can only take `'static` data**: the `paint` / `Ui::custom` painter outlives the widget, so `Marquee` / `Sparkline` may have generic constructors but their `impl Widget` holds only for `'static`; borrowed data goes through declared `ui.text` nodes, not a painter.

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

## Three fixes from the first flashed build

None of the three symptoms was a layout mistake; all were about where the pixels come from:

- **The toast moved with the scroll**: the fast path's `scroll_blit` moves the whole viewport rectangle, and `Toast` is an absolutely positioned overlay drawn along its bottom edge, so its pixels moved too; `scroll_damage` only names the newly exposed rows and the thumb, so nothing repainted it. The fix adds the previous frame's `layout.rect(toast.tag)`, extended upward by `|delta|`, to `repaint` and `ship`, and `draw_all` repaints the overlay and the content under it in tree order. This relies on the board passing a `ScreenTarget.ground` colour every frame (`bsp-esp` runs `fill_pixels` first) so `Canvas::clear` can wipe the leftover to the paper; a host test has to pass a ground too or it cannot see this.
- **The skeleton looked half-drawn**: the placeholder box was `TOUCH * 2` (88 px) tall while three 6 px bars came to 24 px, leaving 64 px empty. The bars are now 12 px with 4 px gaps — 44 px — and the box is `page::TOUCH`; a `const` assertion in `skeleton.rs` pins `3 * BAR + 2 * GAP == TOUCH_MIN`.
- **The marquee did not move**: the sample measured under `CONTENT_W` (306 px), so the painter took the `width <= rect.w` branch and drew it statically; it also walked UTF-8 **bytes**, so once the line really overflowed, CJK would have been split into mojibake. It now walks `font::Chars`, the samples in all three languages are long enough to overflow (pinned by `the_marquee_sample_is_wider_than_its_box_in_every_language`), the box is `page::TOUCH` tall with the line centred, the tap target grows from 14 px to 44 px, and the line runs by default and holds on a tap.

The cost: a running marquee keeps `animating()` true on `Widgets`, and `settled()` only zeroes scroll offsets, so `shift()` never holds while that page scrolls and it falls back to a full diff repaint. A gallery page repaints whole anyway, so this is accepted; moving the offset out of the `settled()` comparison would freeze the line mid-scroll instead.

## Round two: the swipe row and the toast

- **A black strip between the swipe row's content and its action**: `SwipeAction::draw` painted the content at `Rect::new(rect.x - shift, rect.y, rect.w - shift, rect.h)` — x moved left by `shift` and the width shrank by `shift`, so the tile only reached `right - 2*shift` while the action band started at `right - shift`, leaving `shift` px (up to 72) unpainted. The row is selected while `reveal > 0`, so `ListTile` washes it with `selection` and the bare ground reads as a black block. The width now stays `rect.w` and only x moves; `push_clip(rect.w - shift)` still trims what left the box.
- **The same row's text did not follow**: `ListTile`'s title/subtitle and `Slot::Text/Mark` drew with `left.max(0)`, pinning a run at x=0 once it slid negative (half a glyph left at the edge). `Canvas::draw_text_at` now takes a signed `left` and `draw_text_signed` wraps it; those sites use it so the content slides out of the box.
- **Toast colours**: Info was `muted` grey paper with black text, Warn was `accent_pressed` dark blue with black text, and the palette had no green or amber, so the four tones had to borrow blue and grey. The notice is now `surface` paper with `foreground` text, a 1 px tone-coloured edge and a tone-coloured action; `Theme` gains `success` / `warning` (dark `5FD07A` / `F0B450`, light Solarized `859900` / `B58900`).

Two pixel tests pin the row: at `REVEAL_MAX` selected there is no pure ground left of the band, and unselected nothing of the glyphs stays in the visible strip. The toast test pins the shared `surface` paper and four distinct edges.

## Round three: the tree, the keyboard, phantom scrolling and the reorder dead zone

- **The tree never expanded**: `TREE` was a fixed six-row constant, `TreeDemo.open` was baked in, a tap only wrote `view.tree`, and `TreeView` always drew six rows. `RecordsSnapshot` gains an `open: u8` bitmask (default `0b1001`) and `TREE` gains `parent`; the page compacts the visible rows, `TreeView::count(n)` shrinks height, hit testing and drawing together, and `on_action` maps between visible and original indices. A branch tap toggles and selects itself; a leaf tap only selects.
- **The keyboard's last row was clipped**: the focus branch laid out `Title + field + keyboard` in flow, so 8 + 24 + 1 + 44 + 1 + 176 = 254 > 220. `Keyboard` gains `.docked()` (`absolute().left(0).bottom(0)`) and `Title` moves into the non-focus branch; the field's bottom at 52 meets the keyboard's top at 52, and the keyboard ends at 228.
- **Phantom scrolling and shifted frames after focusing**: the focus frame declares no `Scroller`, `remeasure_at(None)` returned early and kept the previous gallery rectangle, so a drag on the keyboard claimed the stale region and `scroll_blit` moved the wrong pixels. `remeasure_at(None)` now clears `id/rect/content/viewport` plus that slot's `velocity/held/bar_ms` while keeping `offset`; `moving()` skips unnamed regions so clearing does not read as an out-of-range spring.
- **The grey band after sliding Data's row**: `SwipeRow` was marked selected while `reveal > 0`, so `ListTile` washed the whole visible strip with `selection`; once round two slid the text out, only the band was left. The page drops `.selected(w.reveal > 0)`: selection means "picked", not "revealed".
- **The reorder dead zone**: the list was one node and `resolve` answered every `Drag`; a press on the label side was never claimed, but the drag was swallowed by the list, and `ReorderState` was not holding, so the scroll never saw it. `ReorderableList` is now a stack: the painted body carries `TAG` and fills with `Percent(100)`, and the 44 px handle is a separate absolute node (`Slot::ReorderHandle = 601` + `role::HANDLE`). `ReorderState` only accepts `HANDLE_TAG`, so a label-side drag falls back to the scroll while the runtime lease keeps a handle drag on the finger.

Tests pin: the tree shrinks 6×44 → 4×44 after a fold, the visible-to-original mapping and leaf-only selection; the focus frame puts the field's bottom on the keyboard's top, ends the keyboard at 228, reports no area id and leaves the offset alone on a keyboard drag; `remeasure_at(None)` clears the box but keeps the offset; the row's left pixels equal the page ground after a 72 px reveal; a label-side drag scrolls with the list on screen while the handle drag still reorders. All 40 golden rows are unchanged (the tree opens both branches by default and Data starts at `reveal = 0`).

## Round four: pinyin input and text selection

- **The pinyin table is generated, not a runtime dictionary**: `iot-tool pinyin --from kMandarin.txt [--freq kHanyuPinlu.txt]` intersects the readings in `mozillazg/pinyin-data` with the CJK coverage of `ui12.bdf`, drops tones and folds `ü→v`, then groups by syllable; the frequency list only puts common characters ahead of rare ones. `assets/pinyin.bin` is a `VLP1` header + 406 groups × 10 B + 14,530 × 2 B = 33,132 B, compiled into rodata with the firmware and never on the stack.
- **The lookup is a prefix search, not T9**: `shared/intent/ime` scans exact syllables first and prefix matches second; five candidates a page, `>` pages, one character per commit. The strip replaces the field while the keyboard stays docked at the bottom; an empty prefix shows nothing.
- **Selection is a UTF-8 byte anchor plus focus**: `keyboard::Text` stores `Selection { anchor, focus }` and takes the smaller/larger as its range; a long press selects all, a drag moves the focus, a press collapses. `offset_at` turns x into a character boundary through the face's advance, so it never cuts inside a UTF-8 sequence. The action bar is two rows of three (copy / cut / paste / select all / cancel), and paste is `DISABLED` while the clipboard is empty.
- **The clipboard lives in RAM only**: `DeviceState.clipboard` is 32 B and `Clipboard`'s `Debug` prints only the length; a copy travels as `BusinessIntent::Clipboard(ClipboardIntent::Copy { bytes, len })` to Settings, and pages read availability from `FrameSnapshot.clipboard`. Cross-page paste is therefore device-level, not page-level.
- **Absolute children collapse**: the candidate strip and the keyboard were both `absolute()`, leaving `Body` with no in-flow child; the keyboard rectangle became 0×0 and every later tap missed. The strip is now in flow (the field's old slot) while the keyboard stays `docked()`.
- **A tagless high-z wrapper blocks the hit**: the strip's outer row carried `z_index(20)` with no tag, so `claim` met it first along `Target::path` and answered `None`; the cells never received a tap. The wrapper has no z now — it does not overlap the keyboard anyway.
- **The first IME tap must start composition**: gating `edit` on `composing()` typed the first letter into the text. The condition is just `letter(face)` (which checks `ime` and the letter layer itself).
- **Backspace removes a character**: the old `len -= 1` could cut a CJK sequence in half; `pop_char` now backs up to the previous start byte.
- **A controller must know its own box**: `Field<N>` stores the tag its page gives it and only handles `Press` / `Drag` / `Hold` when the tag matches; otherwise any long press anywhere would select all.

Tests pin: `zho` / `zhong` both lead with 中, `shi` pages and every candidate is in the face; backspace deletes a whole 中; a reverse selection still yields the same run; a paste that does not fit leaves the text alone; the clipboard truncates at 32 B and `Debug` carries no text; page-level IME (tap `中/EN`, compose `zho`, tap the first candidate) and a cross-page paste.

## Round five: the candidate rail, script switching and read-only selection

- **One rail instead of pages**: the strip moved from five cells plus `>` to a single sliding node. `CandidateStrip` paints the pinned composition on the left and the window on the right through `paint`, and `Style::slide()` makes the scroll layer hand over Press/Drag. `role::CANDIDATE` carries `a` = the window's first cell index and `b` = the count (not pixels, whose offset can exceed `u16`); a tap maps `(x - rect.x - COMPOSE_W) / CELL + a`. On the lift `slide_end` snaps to the nearest cell by `CELL/2` and clamps at both ends; there is no fling this round.
- **VLP3**: `iot-tool pinyin --st/--ts` reads OpenCC `STCharacters` / `TSCharacters`, stores a simplified and a traditional rail per syllable (only characters the face draws; the simplified rail drops traditional-only forms and the traditional rail drops simplified-only ones, each ordered by its own frequency) plus the single-character conversion maps. The file is 75,724 B (14,530 characters / 406 syllables / 11,912 + 12,212 candidates / 2,340 + 2,694 pairs). The old VLP1/VLP2 `>` pages and `Key::Page` are gone with them.
- **The whole field converts 1:1**: a long press on `中/EN` switches script only while Chinese is on, and converts the whole input field. A BMP character is 3 UTF-8 bytes in either script, so the length does not change and caret/selection offsets need no remap. An OpenCC entry with several targets takes the first; a target the face lacks is dropped.
- **A long press selects a word, not all**: `GestureIntent::Hold` now carries x/y, and `Text::select_word` runs the `word_at` rule under the finger. The two handles are untagged absolute children of the field, and `Text` decides a grab by x within ±12 px; **checking the left end first grabbed the wrong end on a short selection** (both ends within 12 px), so the nearer end wins. The grab stores a `Side` of the logical anchor/focus, and the press normalizes to (start, end) first, so crossing the other end does not jump.
- **Read-only selection shares the same core**: `SelectState` (selection + grab + `select_word`) lives in `foundation/selection.rs`; the `Text` page paints each line's share of the block with `SelectableText`, and the handles are untagged absolute leaves inside the scroll content (so they ride the text), with the page grabbing within 12 px. With no selection Press/Drag still go to `Scroll`; with one, a drag moves the focus and the scroll stays put. A tap outside the bar clears; the lift after a handle press only lets go.
- **The 192 B clipboard is a budget**: `CLIP_BYTES` grew from 32 to 192 (not 256) because `Intent` carries `ClipboardIntent::Copy { bytes }` into the intent ring, and `a_capture_window_costs_one_slot_beside_the_ring` requires one ring slot to stay smaller than the audio capture window. A copy truncates at 192. `IntentBus::try_send` returns `Result<(), Full>` with a zero-sized error so clippy's `result_large_err` does not flag the 192 B Err.

Tests pin: the slide's clamps and snap, a tap committing an absolute index, each script showing only its own forms, the field's byte length surviving a conversion, the word under the finger, the ends swapping when one crosses the other, the nearer end winning on a short selection, bytes copied across a line break, the scroll staying still while a selection grows, and the Copy / All / Cancel actions.

## Round six: empty candidate slots, idle long presses and the action bar

- **The tofu after a short syllable was a paint bug, not a missing glyph**: `CandidateStrip::draw` always painted `WINDOW` (8) cells, and an unused slot held `0`; `char::from_u32(0)` is NUL, whose glyph falls back to `MISSING` (U+25A1). `a` / `ang` / `de` showed it worst. The strip now paints `min(count.saturating_sub(start), WINDOW)` cells: `count` is the whole rail, `start` is the window's first absolute index, and `start` may exceed `count`.
- **An idle field answered only a Tap**: the plain-tag resolver turned only `Tap` into an intent, so a long press on an unfocused field was `None`; `ScrollPage` then remembered that Press for itself (`owns` counts a drag, a slide or a halt, not a mere press), and the long press was eaten by the scroll layer as a `Release`. `gesture::resolve` now maps a plain tag's `LongPress` to `Hold`, and `keyboard::Field` sets `focused` before `select_word`, so one hold focuses and selects. It is the only consumer of `Hold`.
- **The read-only bar collapsed itself on Press**: a real touch is Press then Tap, and `TextPage`'s Press branch unconditionally ran `select.press(offset_at)`, collapsing the run; the Tap guard `select.active()` was then false and `Copy` / `All` / `Cancel` never ran. The bar's strip is now the union of its three action rects, gaps included: Press / Drag on it only set `bar_press`, leaving the selection and the scroll alone; Tap checks the buttons first, a tap in a gap keeps the selection, and only a tap outside collapses or lets a handle go. `copy(&mut self)` clears the selection after a successful read, so the read-only bar closes once the copy is done.
- **The bar was transparent**: `CopyBar` / `SelectionBar` were absolute containers with no paper, so the page text showed through the `Outlined` / `Text` buttons. Both now fill the whole strip with `theme.surface`; button geometry is unchanged.

Tests pin: the four window sizes (short rail, full window, rail tail, past the rail); a plain tag's hold becoming `Hold`; an idle field focused and selected by one hold; a real Press + Tap on the field bar copying; real Press + Tap Copy / All / Cancel on the `Text` page, the bar gone after a copy, a gap keeping the selection and a drag from the bar never moving the ends; and the gap pixel equal to `theme.surface` in RGB565.

## Round seven: selection as a component, whole-page GLYPHS and paste capacity

- **Selection is one `SelectSession`**: `foundation/select.rs` holds the `SelectState`, the drag point, the edge timer and the bar claim; a page only supplies `doc` / `offset_at` / `point_of` / `line_px`. `begin` / `select_word` / `press` / `track` / `drag` / `lift` / `select_all` / `selected` / `edge_step` are its whole surface; the handles moved to `widgets::SelectionHandles`, and the three copied 8-line clipboard writes became `intent::copy_intent`. `Widgets` / `Extended` keep using `keyboard::Text` instead of re-implementing.
- **GLYPHS is one document**: the 18 rows are joined by `\n` into `GLYPH_DOC`, and `GLYPH_BASES[i]` is each row's first byte (`sum(len + 1)`, no trailing break), so `SelectState` works unchanged. A selection across rows copies the breaks, while each row still intersects its own `base` with the range for painting. `TextSnapshot.active` (0 paragraph / 1 rows) lets the declaration paint the selection and handles in the owning region only; pressing the other region clears the old selection and moves the owner, so there is never more than one.
- **Dragging to the edge auto-scrolls**: `SelectSession::edge_step` asks for one line every 48 ms within 12 px of the region's top or bottom; the page clamps the target offset to `[0, max]` and moves `Scroll::drag` by the difference, so the last line parks exactly at `max` instead of being carried out by `bounce`. The same screen point is then remapped to an offset, so the focus follows the new line.
- **Paste is enabled by capacity**: `Text::room_for` measures `len - selected + clip` (the selection counts as freed), and `SelectionBar` draws Paste only when it fits; an unavailable button has `tag = 0` and leaves the hit test entirely, so greyed text cannot still answer a tap. `on_action` checks again, refusing a clipboard that does not fit whole and leaving the field untouched.

Tests pin: a hold in GLYPHS selects a word from the whole document, bytes across rows copy as `b"Z\nabc"` with the break, pressing the other region clears the old selection and moves the owner, resting at the edge for 48 ms steps one line and parks at `max`, `room_for` counts the selection as space, the paste button appears and disappears with capacity, and a clipboard that does not fit is refused whole.

## Round eight: hold-to-select, the nearer handle and paste on an empty field

- **A hold selects while it is still down**: `TextPage` counts a pending press in `tick` up to `LONG_PRESS_MS`; at the threshold it calls `Scroll::let_go` (drops the press / drag / halt and clears `held`, with no fling or line step), moves the owner and `begin`s the word at the down point, so the rest of the same gesture extends it live. A `Drag` inside `DRAG_SLOP` is withheld and the content stays still; past it the press gives up the timer and scrolls. The finger's release (`Tap` / `LongPress` / `Swipe`) is absorbed by `live`, so a lift never re-selects at the down point or scrolls a screen; `on_leave` clears both.
- **The handle picks the nearer end**: `handle_at` measures each end's distance to its drawn segment (12 px across, 8 px above and below the line, symmetric) and takes the nearer one; a short run no longer always grabs the left end.
- **An empty field's hold leaves a caret**: `Text::select_word` returns whether it found a word, and the field's `Hold` falls back to `Text::caret_at` (a collapsed selection plus the caret). `SelectionBar::new` takes `copy` and `paste`; with no bytes Copy / Cut are disabled with `tag = 0`, while Paste still follows the clipboard and capacity.

Tests pin: the 599 / 600 ms boundary, a hold-then-drag that only grows the run without scrolling, the lift being absorbed (the dragged range stays, nothing flings), a press that travels still scrolling, a short run's nearer handle, the handle's ±8 px slop, and an empty field's hold leaving a caret with Paste drawn and Copy / Cut absent.

## Round nine: paste prefix, handle release and scrolling under a run

- **Paste could not be pressed**: `room_for` demanded that the whole clipboard fit; a 192 B clipboard copied from a wrapped paragraph never entered a 24 B field, so Paste was dropped by `tag = 0`. `Text::fitting` now measures the longest prefix that fits on a UTF-8 character boundary (the selection counts as freed), `room_for = fitting > 0`, and `paste` inserts that prefix; the button appears while the first character fits, and a paragraph is never refused whole.
- **The handle jumped or vanished while dragged**: a slow drag's lift is `LongPress`, so `TextPage` fell back to `begin` and re-selected the word under the finger; a fast drag is `Swipe`, which fell to `scroll.feed`, stepped three lines and flung. The field had the same split: `Hold` re-selected the word, and `field::resolve` did not claim `Swipe`, so the page scroll took it.
- **A run froze body scrolling and died on the lift**: `Press` treated every press as `SelectSession::press(at, side)` (collapsing to a caret when no handle was near), `Drag` moved only the focus without feeding the scroll, and `Tap` with no grab `clear`ed. Now `Press` gives only the two handles to `session`; a body press feeds the scroll and arms a `hold`; `Drag` changes an end only for a grabbed handle or the `live` finger that opened the word, and falls through to the scroll otherwise; `Tap` clears only a `hold` that never travelled, so a run that scrolled stays up.
- **The search field answered about 10 px off**: the field read presses from the box's left edge + `FIELD_PAD`, while the search value starts after the `?` mark + 4 px. `search_field::lead()` now feeds the row gap, the handle base and `Field::lead`'s press shift together.
- **A handle lift only lets go**: `LongPress` / `Swipe` / `Tap` on an already grabbed handle only `lift`, keeping the dragged range and never feeding the scroll; the field's `Hold` checks `grab` first the same way.

Tests pin: the longest prefix of an overlong clipboard, an empty clipboard and zero space hiding Paste, a selection freeing space and the three-byte hanzi boundary; a body drag still moving 20 px with a run up and keeping it; a slow handle release keeping the range without scrolling, and a quick one neither stepping nor flinging; a no-travel tap clearing the run while a resting press re-selects the word; `field::resolve` reading `Swipe` as `Tap`; and a hold on the search value selecting the word under the finger.

## Round ten: the input field's insertion point

- **A finger could not move the insertion point**: `keyboard::Text`'s `cursor` already drove typing, backspace and paste, but `Field::handle_event` only took `Press` / `Drag` while a selection existed; a press on a value with no run did nothing.
- **The caret was a text character**: `TextField` / `SearchField` appended a `|` after the value, so the real `cursor` never reached the picture; inserting mid-value still drew it at the end.

A press on a focused value now places the caret at the nearest UTF-8 boundary (`caret_bar = false`, `mode()` stays `Typing`, the keys stay up), and a drag from there extends a run. With a run up, a press within 12 px of an end still grabs the handle; a press elsewhere collapses to the caret and the lift returns the keyboard. A wordless hold still leaves a collapsed caret with the action bar (`caret_bar = true`). The caret is drawn inside the value row as a 1 px × `panel::LINE` bar positioned by `handle_x`, taking no character width; a multi-tap cycle rewinds the letter it just put at the caret (`pop_char`) instead of cutting the field's tail.

Tests pin: a press with no run followed by a key inserting mid-value; a press in the middle of a run collapsing to the caret and inserting there after the lift returns the keys; a caret landing only on character boundaries around a hanzi; a wordless hold staying `Selecting` and its lift returning `Typing`; the cycle keeping the tail; a field press then drag selecting from the landing point; the 1 px caret at `FIELD_PAD + advance("ab")` on `Widgets`, plus `search_field::lead()` on the search box.

## Round eleven: the four tiers of widgets

- **One declaration holds only 10 painter slots**: `PAINTS = 10`, one per `paint` leaf, and going over trips the `debug_assert` in `declare.rs`. Filling `Data` with the polyline, area, sectors, waveform, spectrum, compass, signal, battery, level, clock, tree table and QR at once exhausted them. The new samples are spread across the galleries instead: `Data` keeps the row table / cascade / code block / grid, the charts and audio plots sit on `Extended`, the small meters and the polyline on `Feedback`, the motion and codes on `Widgets`, and every page stays ≤10.
- **`shared/ui` may not reach for a page-layer constant**: `candidates.rs` had been taking `CONTENT_W` from `crate::shared::page`, while `the_ui_stays_below_frame_data` only allows `shared/ui` to depend down to `shared/ui/layout`. Moving the import to `shared::ui::layout::page::CONTENT_W` makes all 44 boundary tests pass.
- **`QrCode` / `Barcode` only draw the bits**: there is no encoder; setup sharing waits for the generating side, and this layer only paints the modules / bit runs the caller supplies into its box.
- **`Markdown` is a line-level subset**: headings / lists / quotes / fenced code / paragraphs, reusing `Text` / `Blockquote` / `CodeBlock`, with no inline parsing.
- **Motion carries a single frame of state**: `Shimmer` / `Typewriter` / `Collapse` / `Slide` / `Fade` / `Scale` / `Ripple` read only the page's `percent` / `dx` / `visible` and never run their own clock; `tick` stays with the page. Page transitions and `Hero` need renderer-level opacity and translation, so they remain in the optional table.
- **`Grid` takes homogeneous children only**: the closure builds one type from each label, so the declaration layer never holds a heterogeneous `Widget` list.

Tests pin: 41 new component tests (chart normalisation and empty samples, code-surface module bounds, the tree table's `row_at` skipping the header, both ends and the midpoint of each motion, every Markdown line kind, and the bounds of the group / pagination / OTP / password / range slider); the 305 `services::` page tests and the golden table all pass.

## Round twelve: the chart page and the gallery regroup

- **Charts have their own page**: `PageId::Chart` and the `chart` route take `ALL` to 21 pages. `Chart` holds the bars / dial / ring / sparkline / line / area / sectors / waveform / spectrum / legend / compass / signal / battery / level / clock in three sections: charts, audio and meters. Bars and the dial share the page's pick (a bar turns the dial too), the line and the area each keep their own column (`role::CHART` + `selected`), and the rest stay read-only.
- **Like sits with like**: `Widgets` gains the button group / split button / floating action / toggle group and the progress ring; `Extended` takes every input (range, password, OTP, multiline, combobox); `Advanced` keeps navigation and composition with a working page strip (previous / page / next); `Data` keeps the tables, cascade, code block, Markdown and overlays; `Feedback` keeps notices only, with `AudioLevel` / `Clock` moved to the chart page.
- **`PAINTS` 10 → 16 and `MAX_TAGS` 24 → 32**: the chart page paints more than ten leaves in one screen, and the 24 live controls on `Widgets` plus the 24 menu buttons already sat on the old cap. `MAX_NODES` stays 128: the regrouped `Widgets` page holds 126 boxes, and moving the duplicate Markdown back to `Data` kept the room (160 was tried and reverted).
- **The overlay and the tree table own their hit boxes**: `ContextMenu` used to resolve through `MENU` and fall into the pop-up menu, so its card was not its own target. `role::CONTEXT_MENU = 25` stands the card at the snapshot anchor under the press, and the scrim closes a tap outside. The tree table was one tag for the whole box; `role::TREE_ROW = 24` runs `tables::resolve_tree`, so a row and the header are separate.
- **Golden**: two new `Chart` rows; `Widgets` / `Data` were recomputed for their first screens, while the other pages changed only below the fold and kept their fingerprints.

Tests pin: 316 `services::` tests (chart 5, data 20, extended 16, widgets 33, advanced 16, feedback 9) and 923 host tests with 0 failed; the page table, order and route-lap tests follow the 21 pages.

## Round thirteen: a picked row hides its words in its own wash

- **What it looked like**: on `Data`, picking the second or fourth row (0-based 1 and 3) of `Table` / `DataTable` turned the whole row into a grey band and the words disappeared; on `TreeTable` the names stayed but the right-hand values vanished the same way.
- **The draw order was not the cause**: all three tables lay `theme.selection` down first and write on top. `FrameDamage`'s doc says "disjoint", but `add()` only appended; `Data` has four closed overlay leaves that are still full-panel `UNKNOWN_PAINT` paints, so any moved frame recorded a full-panel damage each. A selection's diff frame measured `(10,47,306,128) + (10,191,306,37) + (0,0,320,228) ×3`, and `Canvas::for_windows` runs every mark once per intersecting rectangle: white `selection` (`0x30` alpha) composited four times ≈ `0x8C71`, exactly the `muted` of a 0-based odd row (`0x8C51`).
- **The fix**: `FrameDamage::add` now takes the union with every rectangle it meets until the set is disjoint, and only more than seven disjoint rectangles fall back to `FULL`. Opaque ink was always idempotent; only a translucent fill or a `set_color(None)` invert is layered. The wash is back to one composite (`0x3186`), `muted` words read again, and the same overdraw disappears on every other page.
- **The 64-bit mask it uncovered**: `draw_all`'s `covered` kept cover nodes in a `u64` while a tree holds up to 128 nodes; `u64::MAX << (index + 1)` panicked at index 63 in debug and had its shift truncated in release. It is now `u128` with `checked_shl`, an out-of-range shift meaning no later node. The golden table paints full frames and keeps its pixels.

Tests pin: `FrameDamage::add`'s overlap / duplicate / chain merges, touching-but-not-overlapping staying apart, and more than seven rectangles falling back to `FULL`; and a new host regression, "a diff repaint is byte-for-byte the full paint", run for every row of `Table` / `DataTable` / `TreeTable` (it fails without the merge).

## Current measurements

| Item | Result |
| --- | --- |
| host tests | `cargo test -p iot-core` 596 + 10 `aec_erle`; `cargo test -p iot-app --lib --no-default-features --features host` 924, 0 failed |
| pixel regression | a `diff` repaint equals the `full` paint for every row of the three `Data` tables (new in round thirteen) |
| tool tests | `cargo test -p iot-tool --tests`: 62 passed (`module_boundaries` 44, `pinyin` 4) |
| golden images | round twelve: two new `Chart` rows; `Widgets` / `Data` recomputed for their first screens; the rest unchanged |
| images | round twelve: S3 2,264,800 / 6,291,456 B (36.00%); C6 2,035,584 / 6,291,456 B (32.35%) |
| S3 main stack | round twelve `main stack 83960 B` (span 83,960, floor 57,344, slack 26,616); Menu / `Chart` peak 26,392, `Widgets` peak 30,072; second core `core 1 peak 3008 B of 12288 B` |
| flashing | round twelve: one write each to S3 (watchdog reset) and C6 (hard reset), both print `this boot is healthy` |
