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

## Current measurements

| Item | Result |
| --- | --- |
| host tests | `cargo test -p iot-core` 592 + 10 doc; `cargo test -p iot-app --lib --no-default-features --features host` 786, 0 failed |
| tool tests | `cargo test -p iot-tool --no-default-features`: 58 passed (`module_boundaries` 44) |
| golden images | All 40 rows unchanged this round: the tree opens both branches by default and Data starts at `reveal = 0` |
| images | S3 2,036,864 / 6,291,456 B (32.38%); C6 1,832,992 / 6,291,456 B (29.13%) |
| S3 main stack | serial `main stack 85,752 B`; second core `core 1 peak 2,912 B of 12,288 B` |
| flashing | One write each to S3 and C6, both print `this boot is healthy`; boot page S3 `Menu`, C6 `Headless` |
