+++
title = "UI Widgets"
weight = 80
[extra]
source_file_hash = "321162b7e808cd1feeb3e2923bc81b834cf8f1ba"
translated_at = "2026-12-29T09:59:52Z"
+++

# UI Widgets

The panel's widget vocabulary: three shapes, states and theme, rounded corners, the basic widgets, the pages built from them, cell drawing, i18n and budgets.

> Status: the basic and advanced widgets are in place, shown by the `Widgets` page and the `Advanced` / `Feedback` / `Extended` / `Chart` / `Data` / `Planner` / `Records` galleries; one `Feed` component provides both pull-to-refresh and load-more; text input supports pinyin characters plus select / copy / cut / paste. The optional list is down to `RichTextEditor`, page transitions / `Hero` and a few deliberate omissions.

## Three shapes

A Flutter widget tree means one Widget per row, which does not work here: `Ui` lives on the stack, a frame holds 64 nodes, and a ten-row `ListView` would eat half of them. Widgets therefore come in three shapes:

| Shape | What it is | Fits | Node cost |
| --- | --- | --- | --- |
| **Widget** | `Ui` declares nodes; layout and paint walk one tree | Page headers, forms, dialogs, a few rows | 1–5 |
| **Cell** | `Canvas` draws directly; the leaf owns its painter | Long lists, key grids, charts, gauges, scrollbars | 0 |
| **Controller** | Holds a finger and a view value; the node's role routes it back to the page | Wheels, colour pickers, pagers, keyboard focus | 0 |

The test is whether the row count grows with data. A fixed few rows are Widgets; one to N rows are Cells. A Cell still follows Flutter's slot design (`ListTile`'s `leading`/`title`/`subtitle`/`trailing`); only the drawing lands on `Canvas`.

A Controller is the third shape: it knows only its own box, the finger and a view value (`wheel::Wheel`, `color_picker::Touch`, `feed::Host`, `picker::Dialog`, `PagerState` / `CarouselState` / `ReorderState<N>` / `keyboard::Field<N>` / `slider::SliderState` / `keypad::KeypadState` / `overlay::State`), reads no `DeviceState`, holds no page record and lays out nobody else's boxes. Geometry arrives with the intent: `Tap` / `Press` / `Slide` / `SlideEnd` / `Drag` carry `rect`, while `Wheel` / `WheelEnd` / `Key` / `Pad` carry `tag`; a controller claims its own events in `handle_event` and answers `EventResult::{Handled, Ignored}`, while the page implements only `controllers()` to compose them in order — the default `tick` and `on_leave` already call `tick` / `reset` for it. Where it belongs follows what it needs to know:

| It needs to know | Home |
| --- | --- |
| Geometry plus one view value | a Widget / Cell in `shared/ui` |
| A finger plus its own local state, no page record | a Controller in `shared/ui` |
| A page record, or several widgets composed | the page or one of its submodules |

The third shape adds a name, not an abstraction: a controller joins no registry and implements one `Controller` (`handle_event` / `tick` / `reset`), where `handle_event` answers only `Handled` / `Ignored`; its tags come from its own `TAG` / `CARD` constants, and the page no longer writes the same `match` twice.

Paint belongs to the leaf: `Widget::build` hands `Ui::custom_state(style, state, painter)` a painter, the declaration keeps it in a side table, and the framework calls it in tree order after layout. A page never matches on a slot and exports no `PAINT_SLOT` / `SLOT` / `COLUMN`; `PAINTS = 16` is the number of self-painted leaves per page, numbered internally by the framework and unrelated to geometry.

## The declaration layer: a value tree

A `Widget` describes one node; composition inside a page goes through `Children`: a `Widget` is itself, a tuple is siblings, `()` is empty, `Option<W>` is an `if` without `else`, `Either<A, B>` is `if`/`else` and `match`, and `Each` is `for`.

```rust
pub trait Children {
    fn build(self, ui: &mut Ui<'_, '_>);
}

impl LocalPage for DataPage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let w = &snapshot.pages.data;
        Scaffold::new(
            t(Msg::DataTitle),
            snapshot.pages.scroll.first(),
            (
                Caption::new(t(Msg::CapTable)),
                Table::new(CELLS, ROWS).selected(w.table).width(CONTENT_W),
                Each::new(rows, move |row| ListTile::new(row.label)),
                Either::new(w.dialog, Dialog::new(..), Button::new(..)),
                w.busy.then(|| LoadingOverlay::new(t(Msg::Busy))),
            ),
        )
    }
}
```

The containers follow Flutter / SwiftUI names: `Column` / `Row` / `Stack` / `Wrap` / `ScrollView` are `Widget`s, and `Text` / `Node` / `Spacer` are leaves. They only forward their arguments to the existing `ui.column` / `ui.row` / `ui.stack` / `ui.wrap` / `ui.scroll` / `ui.text` / `ui.node`, so the node count matches the closure form one for one; the closure API stays as the engine and escape hatch. A function returning `impl Children` is a function component: `Section`, `Scaffold` and `Body` are built that way.

A page's authoring entry is `LocalPage::root`: it takes `&PageContext` and returns `impl Children`. `PageContext` gathers the canvas facts one frame may read — `snapshot`, `screen`, `ground` and the camera-frame fingerprint `frame` — so a page never borrows `Ui` just to call `ui.screen()` or `canvas.ground()`. `view` is still the function pointer `PageDescriptor` stores: its default implementation captures the context, hands `LocalPage::focus` to `Ui::focus`, then calls `root(&ctx).build(ui)`; a page writes only `root`, and the runtime entry stays the same. `focus` defaults to `0` and is overridden only by pages such as `widgets` / `extended` that name a first word.

Several edges are deliberate:

- **No keys**: the whole tree is rebuilt every frame; persistent state lives in a `WidgetSnapshot`, a page record or a Controller, not in node identity. `Each` reorders data, not keyed children.
- **No `Visibility`**: `Option` keeps an absent subtree out of the declaration entirely, so the node budget counts only what is on screen.
- **No `InheritedWidget` / Environment**: the snapshot is passed explicitly; the theme comes from the `Ui`'s `Screen`, and a component overrides it with `.theme(..)` only when needed.
- **No lazy list**: `Each` suits a fixed or budget-bounded set of rows; a list that grows with data stays a Cell (see the previous section).

A reading row is the value tree itself, with no dedicated row widget: `Row::new(page::FIELD, (Text::new(label, page::RUN), Text::new(value, page::RUN)))`. `FIELD` is an 84 px fixed width (14 ASCII cells) with the ends apart, the value slot `VALUE` is 66 px (11 cells) right-aligned, and `RUN` never wraps; three reading columns total 252 px and still fit the 306 px content width. The formatters (`format_u16`, `format_i32`, ...) return an owned `Fmt<N>`, so the call site prepares no stack buffer and the whole row stays a value in the tree.

A self-painted leaf that needs a canvas rather than a node is `Paint::new(style, |canvas, rect, screen| ..)`; `page::band` returns one, so a page no longer threads the `Ui` into a sub-layer through a closure.

## Hard limits

| Constant | Value | Source |
| --- | --- | --- |
| Panel | physical default 320×240, content bottom 228; virtual screens dynamic | `ui::panel` |
| Nodes | `MAX_NODES = 128` | `ui::layout` |
| Text | `TEXT_BYTES = 2048` | `ui::declare` |
| Colours | `MAX_COLORS = 16` per declaration | `ui::color` |
| Self-painted leaves | `PAINTS = 16` | `ui::layout` |
| Tags per frame | `MAX_TAGS = 32` | `ui::layout` |
| Scroll areas | `MAX_SCROLL_AREAS = 4` | `ui::layout` |
| Touch floor | `TOUCH_MIN = 44` | `ui::panel` |
| Reading row / value slot | 84 / 66 px | `shared::ui::layout::page` |
| Line / pitch | `LINE = 12` / `ROW_PITCH = 13` | `ui::panel` |
| Margin | `MARGIN = 10` | `ui::panel` |

Two hard rules for widgets: one instance stays within five nodes; `Theme` keeps six to eight colours, and widgets never intern colours of their own.

## Size and touch targets

The key sizes of pages and interactive controls derive from `ui::panel`'s `LINE` / `GLYPH` / `TOUCH_MIN` / `MARGIN`; a value tied to the panel or the face is no longer copied as a pixel, while purely decorative local gaps may stay inline. The reading row is `FIELD_W = 14 * GLYPH`, the value slot `VALUE_W = 11 * GLYPH`, the menu button `(CONTENT_W - 2 * GAP) / 3`, the dial `8 * LINE`, the lighting row `page::CONTENT_W` (label and value slot `6 * GLYPH` each, the slider takes the remaining 222); a `const assert!` beside each derived constant pins the result on the current panel (for example `FIELD_W == 84`, or the lighting row's three parts `== CONTENT_W`), so changing the face or the panel hits the assertion before the layout drifts. Percentages, dp and rem use `Style`'s `width_len` / `height_len` / `size_len` / `min_width_len` / `max_width_len` / `basis_len`, which differ from the pixel setters only in unit.

A tappable box is at least `TOUCH_MIN = 44`: `Switch` / `Checkbox` / `Radio` have a 44×44 hit area (the visual size is unchanged and centred), `Slider` is 44 high (track and knob still draw in the middle), `TreeView` rows are 44, keyboard keys 44, the `Accordion` header 44, calendar cell height 44, and `Wheel`'s minimum row height is 44. A calendar's seven columns may be narrower than 44 because the height already gives the aiming band; tests assert the interactive rectangles directly rather than relying on the eye.

## Layers

| Location | Content |
| --- | --- |
| `core::ui::widget` | `Widget`, `Children`, containers and `Each` / `Option` / `Either`; general vocabulary, knows no page |
| `app::shared::i18n` | `Lang`, `Msg` and the fixed words; words only, no pixels |
| `app::shared::ui::foundation` | The `State` bitset, `Theme`, `Slot`, roles and tags; declares no nodes |
| `app::shared::ui::layout` | Page furniture as values: `Body` / `Title` / `Caption` / `Section`, plus the `FIELD` / `RUN` reading row and `band` drawing |
| `app::shared::ui::widgets` | Every reusable component, flat, one file each |
| `app::shared::ui::draw` | Framed boxes and centred text shared by self-painted canvases |
| `app::shared::ui::interaction` | Controllers, scrolling, pointers and gesture recognition; paints no pixels |
| `app::shared::page` | The frame-aware page skeleton: `Scroller` / `Scaffold`, plus `theme` |
| `app::shared::surface` | `Panel`: lays a declaration out into boxes and paints them |
| `services/<page>` | Composes widgets and binds intents; `LocalPage::root` returns the page tree |

A widget takes props only: it does not read `DeviceState`, take callbacks, or embed user-visible text. The page translates snapshot state into `State` and `&[u8]` before calling.

## States

`State` is a bitset derived by the page every frame:

| Bit | Meaning | Source |
| --- | --- | --- |
| `PRESSED` | A finger is down | Gesture |
| `SELECTED` | Selected / switch on | Page state |
| `DISABLED` | Unavailable | Page state |
| `ERROR` | Validation failed | Page state |
| `DRAGGED` | Slider is being dragged | Gesture |
| `FOCUSED` | Keyboard focus | Button / key navigation |
| `SCROLLED_UNDER` | Covered by scrolled content | Scroll offset |

This mirrors Flutter's `WidgetState` without `hovered` (there is no mouse). Widgets store no state; it is passed again every frame, while persistent flags such as `SELECTED` live in the page or the snapshot.

The state layer is a translucent overlay: `Color::rgba(..., 0x40)` goes through `Canvas` as source-over, with no theme engine.

There is no two-way binding (Slint/QML's `<=>`). Flutter's `TextEditingController` is also a controller plus a rebuild, not a binding; here the snapshot is `Copy` and `root` is pure, so listeners would turn "repaint follows the snapshot diff" into "whoever notifies repaints". Editing state uses controllers instead: `interaction::scroll::ScrollState`, `widgets::keyboard::{Text, Field}` and `widgets::{PagerState, CarouselState, ReorderState, Reveal, slider::SliderState, keypad::KeypadState}`; the `widgets` entries all implement `Controller`, so a page's `controllers()` takes them directly.

## Theme and palette

`Theme` holds `Color` (ARGB32), never `ColorId`. A `ColorId` is an index into *this declaration's* palette, interned by `Ui::color`; saving it across frames would point at another frame's slot.

```rust
pub struct Theme {
    pub ground: Color,
    pub foreground: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_pressed: Color,
    pub on_accent: Color,
    pub danger: Color,
    pub success: Color,
    pub warning: Color,
    pub info: Color,
    pub recording: Color,
    pub playing: Color,
    pub outline: Color,
    pub on_surface: Color,
    pub series: [Color; 4],
    pub selection: Color,
    pub overlay: Color,
    pub surface: Color,
    pub gap: i16,
}

impl Theme {
    pub const PANEL: Self = Self { /* dark, the boot default */ };
    pub const LIGHT: Self = Self { /* Solarized Light */ };
    pub const fn of(id: ThemeId) -> &'static Self { /* ... */ }
}
```

`ThemeId { Dark, Light }` lives in `iot-core::ui::Screen` and travels from `DeviceState.theme` through `FrameSnapshot.theme` to the paint layer; widgets and page furniture (`Caption` / `Section`) default to `Theme::of(ui.screen().theme)`, while a self-painting page uses `page::theme(snapshot)`. `.theme(&Theme)` still overrides a single widget. A switch swaps constant palettes and generates no colours: `ScreenRenderer::present` papers a light page with `ground` and takes the panel backlight only from `Backlight` (0 is dark), `Network` / `Camera` keep their own black ground, and `Lighting` plus an active glass breath force dark. Theme, like language, is runtime state and is not persisted; a build can set the boot value with `IOT_THEME=light`.

The semantic roles converge on `Theme`: `info` for telemetry and link marks, `recording` / `playing` for live capture versus playback, `outline` for rules and borders (non-text marks), `on_surface` for text on `surface`, and `series[4]` for chart and heat-map data series. The colour picker and heat map keep their direct RGB data colours and only take foreground, scale and paper from the theme roles. `every_theme_holds_text_and_marks_above_wcag_after_rgb565` first quantises every role to RGB565 (what the panel actually writes) and then measures contrast: body and semantic text ≥ 4.5:1 on every paper, and marks such as `outline`, icons and `series` ≥ 3:1; `on_accent` is ≥ 4.5:1 on both `accent` and `accent_pressed`.

### The footer status band

The default physical screen's bottom 12 rows are an always-on status band, not page content: after the page declaration `Panel` calls `surface/status.rs` directly, painting with `plot_pixel`/`draw_text` (`fill_rect` would be clipped at `CONTENT_BOTTOM`), and each frame reads only the `Copy`, allocation-free `StatusSnapshot` (recording, camera, playing, muted, upload/download activity, link icon, input and link transient posts with alpha, clock, attitude, the `mic_live`/`speaker_live` live windows, and separate 32-column playback and recording waveforms). The left side keeps `HH:MM` (UTC; RTC first, networked SNTP as fallback, hidden when neither exists), followed by transient posts that fade linearly over three seconds: touch gesture names (`TAP` / `HOLD` / `SWIPE …`), physical button events (`BTN CLICK` / `BTN 2X` / `BTN 3X` / `BTN HOLD`) and remote browser actions (an 8 px remote icon plus `PAGE` / `LIGHT` / `AUDIO` / `PLAY` / `MUTE` / `REC` / `NET` / `REBOOT` / `SET`; only WebSocket/REST `Intent::Remote` paths are marked, local input and worker reports are not) share the latest-input slot, where a new event overwrites and resets the timer; link phase changes (`NET OFF` / `NET JOIN` / `NET UP` / `NET FAIL`) are appended independently and truncated by character before the fixed right slots when space runs out. The right side uses fixed slots, ordered right to left: the debug frame-rate slot (24 px, an 8×8 `PANEL`/`REMOTE` source icon plus a 4 px gap and two fixed digits `00`–`99`; the rate is the device logical screen's output frame rate, with the source icon distinguishing local panel output from remote output: the panel path reports the panel's shipped rate under `PANEL` in `success`, while the offscreen/remote path measures output over a 500 ms window, settles to zero when idle, and shows `REMOTE` in `info`, with the digits kept in the foreground colour), the server slot (`SERVER_W = 13`, immediately left of the frame-rate slot: a server glyph while serving, with a 4-column padlock overlaid in the same slot when TLS is on, `info` for plain HTTP and `success` for TLS, empty when not serving), the download arrow `↓`, the upload arrow `↑`, the link icon, the 10×10 attitude level, `CAM`, `MUTE`, the combined activity icon, and the 64 px dual-channel waveform (visually left to right: the waveform, the activity icon, `MUTE`, `CAM`, attitude…, the traffic arrows, the server slot, the frame-rate slot); every slot stays reserved, so frame-rate digit changes or state toggles never move a neighbour. `MUTE` draws a slashed speaker glyph (distinct from the `PLAY` triangle) in `warning` only while `muted` is latched. The combined activity icon is status-only with no touch action: a live microphone (`mic_live`) alone draws `REC` in `recording`, a live speaker (`speaker_live`) alone draws `PLAY` in `playing`, both responding draws a distinct combined glyph in `info`, and neither leaves the slot empty; it follows the 500 ms live windows regardless of current page or recording/playback phase. Both traffic arrows stay resident in `muted` grey; upload turns `success` while active and download turns `info`. The network task samples driver RX/TX counters every 250 ms and emits `LinkIntent::Traffic` only when the active state changes; a quiet window or a disconnected/failed link clears the bits. `CAM` lights while the local Camera page preview is collecting or a remote video stream asks for `WANT_VIDEO`, not for `WANT_REMOTE` alone. The waveform is one 32-column graph, 2 px per column: the left pixel is the playback peak and the right pixel the microphone envelope; both channels can show at once and are gated independently by their own recent-activity window (`WAVE_LIVE_MS = 500`), regardless of the current page or recording/playback phase. `apply_capture` records `note_mic` for microphone samples, with the envelope coming from `AudioEnvelope::recent_scope::<32>()` (linear peak fractions, oldest to newest); while the mixer output is active `PlaybackSystem` records `observe_playback_peaks` (`note_speaker`), while stopping immediately calls `clear_playback_peaks` to zero them and drop the live bit, with peaks coming from the 32-column peak ring the mixer writes in `fill` for each `MIX_FRAME` block; after expiry `tick` drops the live bit and the snapshot yields zero arrays. When both channels are active each column shows two bars side by side, coloured `playing` and `recording` respectively. Bar heights map the linear peak fraction of full scale (`wave_level`, rounded up over 0–255) proportionally onto 7 px: any non-zero column is at least 1 px, full scale is 7 px, and the usual -3 dBFS playback peak is about 5 px rather than pinned to the ceiling; Off the Audio page, local recording still lifts `DemandKey::AUDIO` to `Continuous` in `DemandSystem`, and `run_loop` stays awake while local recording or either waveform live window is open. The attitude slot drives a 10×10 level from `MotionSample.tilt_deg_x10` roll/pitch: a 1 px frame and centre mark use `outline`, and a 2×2 gravity dot uses `info`; roll moves it horizontally and pitch vertically, integrated yaw is ignored, and the ±45° range quantises in 15° steps to ±3 px inside the frame (about ±7.5° centre dead zone), drawn only for valid samples and not counted in `animating()`; the band's animation test covers recording, playing and both waveform live windows. Transient posts advance alpha every 50 ms, and `status_wake_ms` covers fade steps, expiry, minute boundaries and microphone/speaker liveness expiry so a parked loop wakes on demand instead of running full frames throughout. While the device camera streams to the browser (`WANT_VIDEO`), no page is painted: `ScreenPainter::paint_footer` repaints only the bottom 12 rows over the camera-owned frame buffer and ships only that `footer_damage()`; it paints only on a `Gated` pass after the sensor clock stops, and the active `Running` DMA pass never writes the shared buffer, so the footer cannot be encoded into the JPEG (see `@/records/iot/camera.md`). `AppPainter` compares `FooterPrint` (`status`/`theme`/`overlay`/`fps`/`fps_source`/`ground`), and `overwritten` restores the band on a gated pass even when state did not move because the sensor wrote over the buffer, so `CAM`/activity/waveforms keep updating while the local panel's content rows stay on the user's page. `footer_damage()` counts the whole width×12 band as damage and `footer_changed()` compares the full `StatusSnapshot` and theme before and after, so the painter and repaint predicate redraw this strip whenever the band changes, the theme switches, or the debug switch flips, whether or not the current page has a repaint predicate of its own.

Interning the same colour twice is idempotent; `MAX_COLORS = 16` is shared by the whole page. A new widget first asks whether an existing token fits; only then does it add a colour.

## Rounded corners

`Style::radius(u8)` cuts the node's own paper and outline; `0` is square. The radius is clamped to half the short side and to `MAX_RADIUS = 16`, so a 24×24 `Avatar` written as `12` is a circle. Drawing uses the integer test `(2r-2c-1)² + (2r-2k-1)² <= 4r²` row by row: no table, no arcs, no allocation.

Only the node's own paper is cut — background and outline; children and glyphs are not clipped. A radius does not inherit across nodes: a container that should be round carries the radius itself.

| Widget | Radius |
| --- | --- |
| `Button` / `Chip` / `TextField` / `Select` | `theme::CORNER = 4` |
| `Badge` | 3 |
| `Avatar` | 12 (a 24 px box, i.e. half a side) |
| `Indicator`'s mark | dot 4 (`DOT = 8`) / number 7 (`PILL = 14`) |

## API

```rust
pub trait Widget {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId;
}

pub trait Children {
    fn build(self, ui: &mut Ui<'_, '_>);
}

impl Ui<'_, '_> {
    pub fn add<W: Widget>(&mut self, widget: W) -> NodeId { widget.build(self) }
}
```

Rules:

- A widget is a value type with `Copy` props; text is `&[u8]`, never an owned `String`.
- Builder methods are `const fn` and `#[must_use]`.
- Containers take `Children`: `Column::new(style, (child, ..))`; leaves implement `Widget`, and a single child is already `Children`.
- A tuple holds up to 24 siblings; longer loops use `Each`, conditions use `Option` / `Either`, and call sites do not spread a `match`.
- `leading` / `trailing` use `Slot`, not `Option<Box<dyn Widget>>`.
- A widget returns `NodeId` and takes no `onTap`; the page maps hits to intents through `Style::tag` or `shape`.

Flutter to here:

| Flutter | Here | Why |
| --- | --- | --- |
| `Widget` / `BuildContext` | `Widget` / `&mut Ui` | Same shape |
| `StatefulWidget` | State in the page / snapshot | Rebuilt every frame |
| `WidgetState` | `State(u8)` | No hover |
| `WidgetStateProperty<T>` | `fn(&Theme, State) -> T` | No property objects |
| `ButtonStyle` | `Theme`'s `button(...)` | Constant palettes, no style objects |
| `ThemeData` | `const Theme` + `ThemeId` | A switch swaps constants; no theme tree |
| `child` / `children` | `W` / tuple / `Either` / `Each` | A value tree with no allocation and no keys |
| `leading: Widget?` | `Slot` | No boxing |
| `onTap` | `NodeId` + page `on_input` | Input is its own pipeline |
| `ListView.builder` | Cell + `list_window` | Node budget |
| `showDialog` | `stack` overlay | Declarative |
| `InheritedWidget` | Explicit `&Theme` / snapshot | No implicit tree |
| `Visibility` | `Option<W>` | Undeclared means no node |
| `ForEach` / `ListView.builder` | `Each` (budget-bounded) / Cell + `list_window` | Rebuilt every frame, no keys |
| `MediaQuery` / `Semantics` | Not done | Fixed panel, no screen reader |

## Basic widgets

Built and living in `shared/ui/widgets`:

| Widget | Shape | Nodes | Notes |
| --- | --- | --- | --- |
| `Divider` | W | 1 | A 1 px line |
| `Badge` | W | 1 | Small block; `Filled` / `Light` / `Outline` variants over a separate `Tone` colour axis |
| `Chip` | W | 2 | Rounded tag, optional selected state |
| `Button` | W | 2 | filled / outlined / text |
| `IconButton` | W | 2 | Uses symbols from the 12 px face; no icon set |
| `Indicator` | W | 2 | A corner mark over another element: a dot, or a number with `label` |
| `ProgressBar` | W | 3 | Track + progress; `percent()` prints the reading above it, right-aligned |
| `ProgressRing` | C | 0 | A 32-segment ring with the reading in the middle |
| `Spinner` | W | 1 | `\|` `/` `-` `\` frames; the page supplies the phase |
| `Switch` | W | 2 | Track + knob |
| `Checkbox` | W | 2–3 | Box + tick |
| `Radio` | W | 2–3 | Circle + dot |
| `Slider` | W | 3 | Track + knob; the page supplies the value |
| `TextField` | W | 2 | Value + caret + selection; once focused the page hands over to `widgets::keyboard` |
| `Select` | W | 2 | Value + arrow |
| `Tooltip` | W | 2 | Anchor + floating line |
| `Avatar` | W | 1 | Initial or short mark on a round fill |
| `ListTile` | C | 0 | List row: four text runs + selected fill |
| `Marquee` | C | 0 | Draws two copies glyph by glyph when the line overflows and shifts them by the page's offset, clipped; the box itself is the tap target |
| `Scrollbar` | C | 0 | Existing `interaction::scroll` |
| `Image` | C | 0 | Camera frames and RGB565 assets through a self-painted leaf |

`Text` / `RichText` need no wrapper: `ui.text` and `ui.span` are the vocabulary.

Type has only the bitmap's whole steps: page titles, button labels and the `Text` page's paragraph at 24 px (`Title`), other readings at 12 px. `Metrics::at(13..=24)` jumps to 24 px, and there is no 14 or 20 px; 24 px is twice the face, so an eight-letter label like `ATTITUDE` takes 96 px of a 98 px button. A missing glyph draws □ with no whole-run fallback; `every_word_the_panel_prints_has_a_bitmap_glyph` pins every character of `Msg::ALL` × `Lang::ALL` to `Face::has`, and a new string with a missing glyph goes through `iot-tool font --merge <bdf> --chars <list>`.

Text grows a layout, but only the nodes that did not fix their size: with no `width`, a text node takes the run's advance width and `line_height` (glyphs plus leading), so a column gets taller and a row gets wider. A `width` on a `nowrap` run clips it instead, and a `Button` stays 98×44 however large its label is; changing the type size means changing the layout constants with it. The physical screen defaults to 320×240; virtual screens lay out from the dynamic viewport/constraints in `Screen`/`Topology`. Growth comes out of the `grow` nodes and then runs off the panel, it never scales the layout down.

`Style::overflow(Overflow)` covers only a `nowrap` run wider than its box, the usable half of Flutter's `TextOverflow`: `Clip` (the default) cuts at the box edge, `Ellipsis` cuts and ends the visible run with `…`; the box never grows. `.ellipsis()` is shorthand for `nowrap + Ellipsis`, used by `Banner` / `Button` / `EmptyState` / `FilterChips` / `Segmented` / `Stepper` so a label that does not fit stays inside. Wrapping runs are unaffected and still stop at `max_lines`.

`ListTile` follows Flutter's fields: `title`, `subtitle`, `leading`, `trailing`, `state`, `dense`. `leading` / `trailing` are `Slot`:

```rust
pub enum Slot<'a> {
    None,
    Text(&'a [u8]),
    Badge(&'a [u8]),
    Mark(&'a [u8]),
    Glyph(char),
}
```

## Pages

| Page | What it does |
| --- | --- |
| `Menu` | A three-column button grid grouped into devices / UI / glow, listing every page; pages the board cannot back are greyed and do not navigate. The boot page whenever a screen is present. |
| `Widgets` | The basic-widget gallery: five sections (actions / selection / input / display / rows), each under a heading, the whole page in one scroll box; controls that can hold a value are tappable, including the button group / split button / floating action / toggle group / progress ring, and the foot demonstrates the marquee, QR / barcode and motion. |
| `Advanced` | The navigation / composed gallery: `AppBar` / `NavigationBar` / `Tabs` / `PageIndicator` / `Pager` / `Carousel`, `Accordion` / `Segmented` / `Stepper` / `Breadcrumb` / `Pagination` / `AvatarGroup`, one scroll box; the previous page, each page number and the next page all answer. |
| `Planner` | The planning gallery: `MonthGrid` / `Wheel` / `Rating` / `ColorPicker` plus the `DatePicker` and `TimePicker` dialogs, one scroll box; wheels drag or take a row, and the date/time buttons raise a dialog. |
| `Records` | The records gallery: `TreeView` / `Timeline` / `Heatmap` / `ReorderableList`, one scroll box; drag a row by its right-hand handle. |
| `Feedback` | The feedback gallery: `Banner` / `Toast` / `Skeleton` / `LoadingOverlay`; the banner raises a queued notice and the placeholder swaps for content. |
| `Extended` | The input gallery: `SearchField` / `FilterChips` / `FormField` / `NumberField` / `Keypad` / `RangeSlider` / `PasswordField` / `OtpInput` / `TextArea` / `Combobox`; focusing the search field hands the page to the keyboard. |
| `Chart` | The chart gallery: `Chart` / `Gauge` / `Sparkline` / `LineChart` / `AreaChart` / `PieChart` / `Waveform` / `Spectrum` / `Legend` / `Compass` / `SignalBars` / `BatteryIndicator` / `AudioLevel` / `Clock` / `ProgressRing`; a bar, the dial, a line or an area keeps its pick. |
| `Data` | The data / overlay gallery: `Table` / `DataTable` / `TreeTable` / `Cascader` / `Grid` / `CodeBlock` / `Markdown` / `SwipeAction` / `EmptyState` / `Card` / `Descriptions` and `Dialog` / `PopupMenu` / `Sheet` / `ContextMenu`; a row, a cell and a menu item share the page state. |
| `List` | The `Feed` demo: pull to refresh, load more, swipe to delete, empty state. |
| `Lighting` | The lighting page: one of three scopes (off / this page / every page), three rows of four styles (steady / breath / cycle / aurora; candle / pulse / heartbeat / flash; sparkle / strobe / police / SOS), three sliders for period, hue and peak, and a separate backlight row (0 is dark); the caption at the foot follows the style and the period slider is disabled under steady. The page is always dark. |
| `Headless` | The landing page on a board with no panel (the C6): no canvas, only the lamp and the buttons; a click changes the effect (the twelve, then off), a hold steps brightness (30/50/70/90/100%, then off; a dark lamp answers by lighting at the first stop), a double-click the colour, a triple-click raises brightness (multi-click is off by default and needs a runtime switch), and a hold through the splash opens provisioning; it is not in the menu and not in `PageId::ALL`. |

The ten `SectionUi` demo pages (`Advanced` / `Planner` / `Records` / `Feedback` / `Extended` / `Chart` / `Data` / `Widgets` / `List` / `Text`) are pure UI examples: a page consumes its verbs in `claim`/`handle_event` and keeps its records in the page module, `impl Service` is empty, and `apply` takes no page gesture. Every sample in the seven galleries carries one caption (`Caption`): its name plus how it moves, such as `TABLE / TAP A ROW`, with one `Msg` per language. That is why `Advanced` and `Extended` lost their section words — the caption already names the sample; `Data` keeps `Section` (a rule and a name) for the overlay band. A caption is a muted `nowrap` run with no tag, so it does nothing when tapped.

`Menu` puts its buttons in `Scroller`: 98×44 with a 6 px gap, three columns exactly filling the content width. Each button carries the tag `PageId::code() + 1`; the framework publishes tags and rectangles as a `Layout`, a tap resolves through `layout.at` and reports `MenuIntent::Choose { page }`, which `Services::apply` turns into navigation. Hit testing neither recomputes the grid nor adds the scroll offset itself. A tap on the wire is `Press` then `Tap`: the button area claims a drag only on `Drag` and `Press` merely stops a glide, otherwise the tap would be swallowed as a scroll. A page the board cannot back is still listed, just `State::DISABLED`, and a tap does not navigate. A board without a screen lands on `Headless`; a request for `Headless` on a screen falls back to `Input`, and `DeviceState::landed_on` reads `Screen` from `surface_roles`. The title row is `TOUCH_MIN` tall with a `GAP` of air beneath it, and carries four 44×44 chips at its right, `EN` / `中文` / `DARK` / `LIGHT` (`the_settings_chips_are_touch_sized` pins them); the first two set `DeviceState.lang`, the last two set `DeviceState.theme`. The button grid therefore starts a whole row lower; the twenty-one entries are grouped into devices / UI / glow, each under a rule and a muted caption, still three columns per group: eight rows in all, the last group needs a scroll to reach, with hits still resolved through `layout.at`.

The `Widgets` page keeps its interactive values in the page itself (`WidgetsSnapshot`): buttons and chips latch selected, switch / checkbox / radio toggle, the slider takes a tap or a drag, the select cycles, the icon button starts and stops the spinner, the list tile selects, and the marquee switches, with a button group / split button / floating action / toggle group alongside; `Badge` shows the switch, `ProgressBar` and `ProgressRing` follow the slider while the bar prints its percentage above the track, the marquee at the foot runs by default and holds on a tap (`on_tick` advances 1 px every 30 ms), and `Divider` separates the five sections. Section captions name the action rather than the noun (`TAP TO LATCH`, `PICK OR TOGGLE`, `DRAG AND TYPE`, `LIVE STATE`, `ROW`). The `LIVE STATE` row is the spinner, the avatar with a numbered `Indicator`, the icon button and the three `Badge` variants, with `SPINNER AVATAR ICON BADGE` beneath it because the shapes do not identify themselves. The badges read `ON` / `OFF` with the switch, and `Filled` / `Light` / `Outline` are three papers for the same `Tone`. The field prints `WidgetsSnapshot::text` and only falls back to `VALUE` while empty; the row's subtitle is `SUBTITLE`, describing the row's parts rather than an action. A control's root node carries `WidgetsAction::tag()`; the same enum supplies `ALL` and `from_tag` (it now lives in `services/widgets`, used only by this page), and an exhaustive `match` means a control without a handler does not compile. `every_action_is_drawn_once` keeps the view and the vocabulary in step. The framework publishes tags and rectangles as a `Layout`, and the page resolves a tap through `layout.at`. The layout stays put across languages and values, pinned by `the_tags_stay_put_across_languages_and_values`. One declaration still has to fit the `MAX_NODES` / 2048-byte budget in `the_whole_page_fits_one_declaration`.

A focused `TextField` replaces the page with a 4×4 keyboard (`widgets::keyboard`, a Canvas with 0 nodes): `Text` holds 24 bytes, the multi-tap cycle, the shift/layer state, the caret, the selection and the pinyin composition, and `OK` puts the gallery back. The grid, its drawing and its hit test all read one `CELLS` table. Four layers rotate (letters / digits / symbols / more) and together type every printable ASCII byte `0x20..=0x7E`: the letter layer carries both cases and the space, the symbol layer holds `. , : ; ? ! - _ @ #`, and the more layer fills in the remaining 22 punctuation marks; each layer key's face names the next layer (`12` / `#` / `&` / `ab`).

The empty bottom-right cell is now the `中/EN` key; on the letter layer the ten letter keys compose pinyin first. The lookup is a prefix search, not T9: `shared/intent/ime` reads `assets/pinyin.bin` (`iot-tool pinyin` builds it from `mozillazg/pinyin-data`, keeping only the CJK the face can draw — 14,530 characters / 406 syllables / 75,724 B; VLP3 carries separate simplified and traditional rails, 11,912 + 12,212 characters, plus OpenCC's 2,340 simplified→traditional and 2,694 traditional→simplified single-character pairs). The candidate strip is one `.slide()` node: the composed letters stay pinned on the left while the window follows the finger by the pixel and snaps to the nearest cell on the lift; there is no fling, and a tap commits that cell's absolute index. A long press on `中/EN` switches script (only while Chinese is on); the key face reads `EN` / `中` / `繁`, and the switch converts the whole field one character at a time — BMP characters keep their UTF-8 length, so the caret and selection offsets need no remap. Selection keeps a UTF-8 byte anchor and focus: a long press selects the word under the finger (one CJK character, a run of ASCII letters/digits/`_`, or one other symbol), the two ends have handles, a drag moves one end only, and crossing the other end keeps the run between the smaller and larger offsets; a tap on the value puts the caret at the nearest UTF-8 boundary and returns the keyboard, while a press-and-drag extends a run from where it landed; the selected run takes `theme.selection` as its paper and the caret hides. The caret is a 1 px × `LINE` bar inside the value row, taking no character width, and typing, backspace and paste insert or delete at it; an empty field's caret sits at the left of its placeholder, and a multi-tap cycle only rewinds the letter it just put at the caret. The keyboard band becomes a two-row, three-column action bar (copy / cut / paste / select all / cancel), and paste is disabled while the clipboard is empty. The clipboard is `DeviceState.clipboard` (192 bytes, RAM only, `Debug` prints just its length), written through `BusinessIntent::Clipboard` to Settings; `FrameSnapshot.clipboard` lets a page know whether paste is available. Backspace removes a whole UTF-8 character, not `len -= 1`. Text outside the field is selectable too: the `Text` page's paragraph and all 18 GLYPHS rows are. The rows are joined by `\n` into one `GLYPH_DOC` with `GLYPH_BASES` holding each row's first byte, so a selection across rows copies the breaks; `TextSnapshot.active` says which region owns the run, and pressing the other region clears the old selection and moves the owner. Dragging a selection to within 12 px of a region's top or bottom pulls it one line every 48 ms, with the target offset clamped to `[0, max]` so the last line parks at the bottom instead of bouncing. The selection interaction now lives in `foundation/select.rs` as `SelectSession` (`begin` / `press` / `drag` / `lift` / `edge_step`), and a page only supplies `doc` / `offset_at` / `point_of` / `line_px`; clipboard writes go through `intent::copy_intent` and the handles are the shared `SelectionHandles`. Paste appears while the clipboard's first UTF-8 character fits (an unavailable button has `tag = 0`, outside the hit test); a paste inserts the longest fitting prefix, cut on a character boundary, so a paragraph is never refused whole. A long press on an idle field focuses it and selects the word in one go; the action bar paints `theme.surface` behind its whole strip, the read-only page drops the selection and the bar after a copy, and the 3 px gaps between buttons no longer clear it. The candidate strip paints only the cells its window really holds, so the zero tail is no longer drawn as a missing-glyph box. A hold in GLYPHS or the paragraph opens the word after `LONG_PRESS_MS` instead of waiting for the lift: the timer runs in the page's `tick`, drift inside `DRAG_SLOP` is withheld from the scroll, and at the threshold the region `let_go`s (drops the finger, clears `held`, no fling or step) before selecting, so the same gesture goes on to extend the run; the finger's lift is absorbed by `live`, so `LongPress` cannot re-select it and a `Swipe` cannot scroll a screen. A handle picks the nearer drawn end (12 px across, 8 px above and below the line, symmetric) instead of preferring the left. With a run up, only the two handles move its ends; a press anywhere else on the body scrolls — a no-travel lift clears the run, while a resting one re-selects the word under the finger. Letting a handle go after a slow drag only releases the handle and keeps the run, and a quick drag is not a page flick either (a `Swipe` that starts on a field's value is claimed by the field the same way). The search value starts after the `?` mark, and `search_field::lead()` feeds the row gap, the handle base and the field's press mapping together, so a press lands on the glyph rather than about 10 px off. An empty or wordless field's hold leaves a collapsed caret and still raises the bar; with no bytes Copy / Cut are disabled with `tag = 0`, while Paste follows the clipboard and capacity.

## Advanced widgets

Navigation, composed, planning, records, feedback, input, data and overlay, all in `shared/ui/widgets`, one file each. Seven pages show them: `Advanced` covers navigation and composed, `Planner` planning, `Records` records, `Feedback` feedback, `Extended` input, `Chart` charts and meters, and `Data` data and overlay.

### Navigation

| Widget | Shape | Notes |
| --- | --- | --- |
| `AppBar` | W | Title plus an action at the right; the action carries a tag |
| `NavigationBar` | W | Three-cell bottom navigation: an inset accent pill on a `surface` strip |
| `Tabs` | W | Three tabs; the selected cell takes the accent paper whole |
| `PageIndicator` | C | Carousel dots; `dot_at` gives each dot a `TOUCH_MIN`-wide target, `fit` drops dots that do not fit |
| `Pager` | W | A horizontal card strip: `card_width` / `pitch` derive from `rect`, `turn` maps travel to an index, `page_at` serves taps; the index, drag and measured strip belong to `PagerState` |
| `Carousel` | C | `Pager`'s layout plus a dwell bar underneath: `progress` says how much of the next turn is left and `running` comes from the page's switch; this page does not autoplay by default; the dwell and autoplay belong to `CarouselState` |
| `Breadcrumb` | W | A slash-separated path; the last segment is highlighted, the rest muted, and `current` gives the last index |
| `Pagination` | W | Previous / page numbers / next; an out-of-range end has `tag = 0`, and every cell is at least `TOUCH_MIN` tall |

### Composed

| Widget | Shape | Notes |
| --- | --- | --- |
| `Accordion` | W | Title plus a body inside the same paper; the page owns `open` |
| `Segmented` | W | Three mutually exclusive segments |
| `Stepper` | W | Three-step progress, `current` highlighted |
| `ButtonGroup` | W | Joins the corners of adjacent buttons into one group; each button still draws its own border |
| `SplitButton` | W | A main button plus a right-hand action cell, each half with its own tag |
| `Fab` | W | A round accent button, at least `TOUCH_MIN` across |
| `AvatarGroup` | W | Stacked avatars showing `visible` of them, the remainder written at the end |
| `Kbd` | W | A keycap: surface paper, muted border, a short monospaced label |
| `Stat` | W | A big number, a small label and a `Trend::{Up, Down, Flat}` arrow |
| `ToggleGroup` | W | Horizontal mutually exclusive or multi-select cells; a selected cell takes the accent paper whole |

### Planning

| Widget | Shape | Notes |
| --- | --- | --- |
| `Wheel` | C | One generic vertical wheel: `Labels::Fixed` for any run of copy or `Labels::Numbers { min, max, step, pad }`; drag follows the finger, a lift projects `v²/2a`, then snaps, rebounds at the ends and optionally wraps; the selection band (two lines) stays on the centre row while the wheel scrolls; 3~7 visible rows at 28~44 px, all derived from `rect`; `Grab` holds the press, each sample and the lift (over `scroll::Drag`), `Columns` lets one wheel and a column set share the same drag, and `Wheel` bundles the state with its live grab |
| `MonthGrid` (`calendar`) | C | A 7×6 month grid whose cell width and height come from `rect`, capped at 48; `fits` tells the parent whether it has room, and `day_at` shares `Metrics` with the paint; previous/next month are the parent's own tags |
| `DatePicker` | C | A date dialog: a month grid with prev/next when the body is tall enough, otherwise year/month/day wheels; the year runs 1970–2100 without wrapping, month and day wrap, and a shorter month pulls the day back; the three columns implement `Columns` and their state lives in `picker::Dialog` |
| `TimePicker` | C | Two or three wheel columns for hour/minute/second with `:` between them; `column_at` shares the column geometry with the paint, and the seconds column is optional; the columns implement `Columns` too |
| `Rating` | C | Five 44×44 slots with whole-star input from 0 to 5; a fraction is read-only fill, and the star is 12 horizontal spans |
| `ColorPicker` | C | A 132×132 saturation/value square (12×12 blocks), a 16 px hue strip and a 44 px swatch; tap and drag share `point_at`, and hue goes through `iot_core::light::hsv_to_rgb` |

### Records

| Widget | Shape | Notes |
| --- | --- | --- |
| `TreeView` | C | 44 px rows, 10 px indent and a chevron; `count` draws only the first n rows, `row_at` picks a visible row and the open bitmask belongs to the page |
| `Timeline` | C | 40 px rows, a left rail with dots, and time and title columns |
| `Heatmap` | C | 53×7 cells (4 px cell, 1 px gap); levels come deterministically from a seed, and `cell_at` shares the paint's geometry |
| `ReorderableList` | C | 32 px rows; the painted body and the 44×44 right-hand handle are separate nodes, so a label-side drag scrolls while the handle owns reordering; a move is `remove(old)` → `insert(clamped)` on release; order, lifted row and target belong to `ReorderState<N>` |

### Feedback

| Widget | Shape | Notes |
| --- | --- | --- |
| `Banner` | W | Message plus an action |
| `Toast` | W | A bottom-layer notice on `surface` paper with a `Tone`-coloured edge and an optional action; `ToastHost` queues, times and dismisses it |
| `Skeleton` | W | Three 12 px bars with 4 px gaps fill one 44 px touch target |
| `LoadingOverlay` | W | Translucent scrim plus a caption, switched by `on` |

### Input

| Widget | Shape | Notes |
| --- | --- | --- |
| `SearchField` | W | Magnifier cell plus value/placeholder; a tap hands the page to `widgets::keyboard`, selection as in `TextField` |
| `FilterChips` | W | Three multi-select chips; the selection is a bit set |
| `FormField` | W | Label, value and hint; `State::ERROR` draws the error edge |
| `NumberField` | W | A value with minus/plus 44 px hit areas |
| `Keypad` | C | 4×3 phone keypad; `key_at` and `draw` share `KEYS` |
| `RangeSlider` | W | One track, two knobs; the nearer end follows a drag and the ends do not cross; `RangeState` holds the values |
| `PasswordField` | W | Draws a masked value as stars up to `masked`; `reveal` restores the text |
| `OtpInput` | W | One character per cell; `focus` marks the current cell |
| `TextArea` | W | A multi-line field split on `\n`, `rows` pads blank lines, the whole box is one bordered sheet |
| `Combobox` | W | An input plus an expandable option list; the page gives `open` and `selected` |

### Data

| Widget | Shape | Notes |
| --- | --- | --- |
| `Table` | C | A header plus four fixed rows, evenly split columns; a row is `LINE × 2 + 4 = 28` |
| `Chart` | C | Bars for values 0–100 |
| `Gauge` | C | Half dial with a needle |
| `SwipeAction` | C | A left slide uncovers an action band and carries the content out of its box, capped at `REVEAL_MAX`; selection means "picked", so a page must not map `reveal` to `selected` |
| `Sparkline` | C | Polyline over the samples, a baseline and the last point; values clamp to `min`/`max` |
| `Card` | W | A raised face: surface paper, one border, an optional title |
| `Descriptions` | W | A fixed set of N key/value rows, label left and reading right |
| `EmptyState` | W | Title, hint and an optional action in `Tone::{Empty, Error, Success, Warning}` |
| `CodeBlock` | W | A fixed-width multi-line code sheet, each line `nowrap` |
| `Grid` | W | Fixed-column equal cells, each child built from its label by a closure; homogeneous children only |
| `DataTable` | C | Three columns with a header plus any number of rows; `row_at` skips the header |
| `TreeTable` | C | `(depth, name, value)` rows: depth indents the name and the value is right-aligned |
| `Cascader` | W | Multi-column cascade; the selected entry in each column is highlighted |
| `Legend` | C | Swatches and copy in a row; the caller gives the colours |
| `LineChart` / `AreaChart` | C | A 0–100 polyline; `area` fills under it with `selection` paper |
| `PieChart` | C | Weighted sectors cycling five colours; `donut()` leaves the centre open |
| `Waveform` | C | Signed samples drawn as vertical strokes about the centre line |
| `Spectrum` | C | One solid bar per band, rising from the baseline |
| `Compass` | C | A heading dial: four cardinal ticks and an accent needle |
| `SignalBars` | C | Rising signal bars, the first `level` lit |
| `BatteryIndicator` | C | A shell, a percentage fill and a charging mark; below 20% it turns danger |
| `AudioLevel` | C | A horizontal level bar; above 65% / 85% it turns warning / danger |
| `Clock` | C | A static dial with hour, minute and second hands |

### Text and motion

| Widget | Shape | Notes |
| --- | --- | --- |
| `Mark` | W | Highlights one byte range |
| `Blockquote` | W | A left accent bar plus muted copy |
| `Icon` | W | One glyph at a given size |
| `QrCode` / `Barcode` | C | Draw only the modules / bits the caller supplies; no encoder inside |
| `Markdown` | W | A line-level subset: headings / lists / quotes / fenced code / paragraphs |
| `Shimmer` | C | A sweep band at `percent`; the page drives the value |
| `Typewriter` | W | Shows only the first `visible` bytes, with an optional caret |
| `Collapse` | W | Height opens by `percent`, content clipped |
| `Slide` | W | Children shifted right by `dx`; the page gives the starting state |
| `Fade` | C | Draws the foreground at `percent` alpha |
| `Scale` | W | Scales the box by `percent`; children keep their size |
| `Ripple` | C | An expanding ring that fades with `percent` |

### Overlay

| Widget | Shape | Notes |
| --- | --- | --- |
| `Dialog` | C | Opaque scrim and a centred card; `action_at` splits OK from cancel |
| `PopupMenu` | C | Opaque scrim and a three-row menu hung under its trigger; `item_at` splits rows, the selected one filled |
| `Sheet` | C | Opaque scrim and an edge drawer (`Edge::Bottom` / `Edge::Left`); `row_at` splits rows, the demo uses the bottom edge |
| `ContextMenu` | C | Raises a menu near the press point; `resolve` turns a row or a dismiss into an intent; the card stays inside the panel |
| `Picker` (dialog) | C | A scrim, a centred card, a title, a body and Cancel/OK; the card is `min(rect − 2×8, 360×480)` and the action band 32~44; `action_at` splits OK, cancel and a scrim tap; the scrim covers only the bands around the card and its four corners, so repainting the card's body costs no blend. `Dialog` also holds the open kind, the year/month/day wheels, the month grid and hour/minute/second; `hit` splits OK / cancel / prev-next month / day cells, `column_at` / `step` / `end` own the wheel gesture, and the page passes only the overlay rect and the language |

Every tappable control reports a tag: widgets through `Style::tag`, canvas leaves (Dialog, Keypad, Table, Chart, Gauge, SwipeAction) on the node itself. A demo page's `claim`/`handle_event` consumes its own sample and returns `None`; only product pages such as Menu and Lighting return `BusinessIntent::{Menu,Lighting}`, and a cross-page action enters the dispatch table. The tag and the "point → `(tag, value)`" arithmetic belong to the component: `table::{TAG,row_at}`, `chart::{TAG,column_at}`, `gauge::TAG`, `heatmap::{TAG,cell_at}`, `pager::{TAG,CARD,page_at}`, `carousel::{TAG,CARD}`, `reorderable_list::{TAG,HANDLE_TAG,handle_at}` and `keypad::TAG` each export their constant and hit function, so a page no longer carries one `Action` variant per family nor subtracts a base tag. Overlay items (three menu rows, two sheet rows) are not declared nodes; `popup_menu::tap` / `sheet::tap` / `dialog::tap` return `(tag, value)` from the same geometry, and the page only lands the result in its own record.

The `Data` dialog, popup menu, sheet and context menu all sit on root nodes after `Scaffold`: `absolute`, `320 × 228`, one self-painted leaf each, always declared and drawn only while open, covering the title and the whole body. They therefore neither scroll with the list nor show the controls underneath through a translucent scrim. The menu is anchored at its trigger's bottom edge (the snapshot publishes `menu_anchor` and the paint clamps it inside the content area), the sheet rises from the content area's bottom edge, and the context menu stands its card at the press anchor from the snapshot; while an overlay is open `claim` takes the tap first — a row picks and closes, the scrim or outside closes.

`Pager` and `PageIndicator` share one index on `Advanced` (held by `PagerState` / `CarouselState`): cards drag, cards tap and dots tap, and all three land on the same card. Card width and pitch derive from the strip, so no pixel count is pinned.

### Tap matrix

| Page | Tappable | Decoration only |
| --- | --- | --- |
| `Advanced` | AppBar action, three nav cells, three tabs, every dot, every card of both strips, the `Auto` switch, the accordion header, the segmented cells, the page strip's previous / page / next cells, the stepper | The selected tab's and nav pill's highlights and the dwell bar itself |
| `Planner` | Previous/next month, every day, the hour wheel (drag or tap a row), the `DATE` / `TIME` buttons, the dialog's year/month/day wheels, the month-grid days and prev/next, Cancel/OK, the five stars, the hue strip and the colour square | Blank month cells, the weekday header, the `:` between wheel columns |
| `Records` | Six tree rows, four timeline entries, every heat cell, each row's 44 px handle | The timeline rail, the heatmap month labels |
| `Feedback` | Banner action, toast, placeholder toggle, scrim caption | `Skeleton` bars, `Divider` |
| `Extended` | Search field, three chips, the form, the number stepper, twelve keys, both range ends, the password reveal, four code cells, the combobox and its open rows | — |
| `Chart` | Every bar, the dial, a line column, an area column | The legend, level, clock and progress ring |
| `Data` | Four table rows, data-table rows, tree-table rows, cascader cells, the sliding row, the empty state, two dialog answers, the menu/sheet/context triggers and the rows they open | The table wash |

The test is whether there is an action: decorative widgets carry no tag and do nothing when tapped, while a tagged control's root node is the hit area, so the page never guesses at inner layout. Press and drag are arbitrated by `Scroller` in `shared/ui/interaction/scroll/mod.rs`: it records the press point and tag, a move within `DRAG_SLOP` is a Tap, a longer vertical move claims the scroll region, and a horizontal move on a control marked with `Style::slide()` becomes `Slide`. The capability is published with the tag — `layout.slides(x, y)` — so a page no longer hands `Scroller` a predicate; the first claimer owns the gesture. Canvas leaves (table, chart, dial, keypad) must carry a tag too — untagged, the press point resolves to tag 0, the scroller claims the gesture as a drag, and the lift's Tap is eaten as a `Release`, so the rows, bars, dial and cells inside the leaf stop answering. The lift after a drag still arrives on the wire as a `Tap`, so a page's tap branch asks `Scroller::dragging()` first: the `Advanced` cards, the `Extended` keypad, the `Chart` bars and columns and the `Data` rows and cells select nothing when a drag lifts, and the next drag scrolls as usual.

### Adaptive sizing

- Tappable elements bottom out at `TOUCH_MIN = 44`: the `Tabs` / `Segmented` / `Stepper` / `NavigationBar` rows, the `Accordion` header, the `Banner` action, the `NumberField` steppers and a `Keypad` cell all take it.
- `Scroller` stretches its body: a row takes the content width, so cells written as `grow(1) + basis(0)` actually get a share of it. Without the stretch such a row measures its children's natural widths, and `basis(0)` collapses the whole row to zero.
- Canvas widgets derive their size from `rect` and text metrics: `Table` uses `LINE + 4` for the header and `LINE × 2 + 4 = 28` per row (`TABLE_H = 128`); `Dialog` uses `TOUCH_MIN` for the action band and sums the band, the title/body lines and `MARGIN` for the card; `Chart` / `Gauge` / `Keypad` scale with `rect`; `SwipeAction` still caps the uncovered band at `REVEAL_MAX`.
- A page's self-painted leaf heights are multiples of `page::TOUCH` (two rows for the dial and chart, four for the keypad), not sample magic numbers.
- The date and time widgets read no panel constant and hard-code no 306 / 42 / 32: `Wheel` takes `rect.h / 28`, clamps to an odd 3~7 visible rows and caps the row height at 44; `MonthGrid` takes `(rect.w − 6×1) / 7` and `(rect.h − 12) / 6`, both capped at 48; the `Picker` card is `min(rect − 2×8, 360×480)` and centred. Four sizes — 320×228, 480×320, 800×600 and 240×180 — each have a test.
- The parent chooses the shape by `fits`: `MonthGrid::fits` needs 28 px cells, and the 320×228 dialog body is only 140 px, so `DatePicker::kind` picks the three wheels; only 480×320 and up get the grid. A small screen never squeezes the grid to 21 px.

### Repaint extent

A page does not name repaint rectangles: after layout the framework derives the damage from per-node fingerprints (`Style`, the text bytes and a self-painted leaf's `state`), and only a changed structure is a whole frame. A self-painted leaf declares one `u32` covering its drawing through `Ui::custom_state(style, state, painter)`; `Ui::custom(style, painter)` says the page does not describe its pixels, so the leaf is repainted whenever the snapshot moves. The view's own `Hash` decides that `u32`: derive it, hand-write the `impl` to leave out fields that animate without changing the picture (a wheel's `moving`), and read it with `ui::hash_of(&view)` — framework and page share one FNV-1a (`ui::layout::hash`) instead of each rolling its own. When the leaf paints its whole rectangle itself, add `Style::cover()` so the framework may skip the nodes it hides. A partial frame lays the ground back down inside the damage, then redraws the intersecting nodes in tree order, so a card or scrim drawn later covers it again. Measurements are in `records/iot/panel-buffering.md`.

## List

`shared/ui/widgets/list.rs` is one component for three jobs: a list, pull-to-refresh and load-more. Both edge gestures act on one scroll region, and two components would duplicate the offset and the drag state.

| Item | Contract |
| --- | --- |
| Rows | `ROW_H` starts at `TOUCH_MIN`; a `ListSource` supplies rows, and `SwipeAction` paints only the action band, leaving the row to `ListTile` |
| Content | `content(rows) = rows * ROW_H + FOOTER_H`; the footer always stays inside, so `max` does not jump |
| Pull | The top edge overscrolls only when `ScrollConfig.pull > 0`; a release past `PULL_MIN = 28 px` refreshes |
| Load | A release within `LOAD_AHEAD = 24 px` of the end asks for the next page, once per row count |
| Footer | `More::{Idle, Running, End, Failed}`; a failed page may be asked again |
| Answer | The page calls `loaded(rows, end)` when its data returns, or `failed()` |
| Delete | The page owns the band a left slide uncovers; `ListState` only takes `reveal: Option<(row, px)>` |

`ListState` owns no data: `ListViewData` takes a `ListSource`, `ListWords`, the offset, the pull and the two edge states, and `draw` paints the visible rows and the footer in one pass. `asked_at` records the row count of the last request, so the same count is never asked twice; `reset()` clears the drag, the edges and that record.

The `List` page is the demo: 34 rows over pages of 8, with 600 ms of fake work per edge. A pull resets to the first page, loading appends pages until `End`, a left slide then a tap on the band deletes the row, and a tap on the row itself selects it. With no rows the list shows `EMPTY` centred, and the pull indicator floats at the top.

## Optional widgets

| Widget | Decision |
| --- | --- |
| `RichTextEditor` | Selection and undo are expensive |
| Page transitions / `Hero` | Need renderer-level opacity and translation; `Slide` / `Fade` / `Scale` only carry single-frame build-time state |
| `SplitView` / `Masonry` | Desktop or multi-column; not this panel |

Landed: `Wheel` / `MonthGrid` / `DatePicker` / `TimePicker` / `Rating` / `ColorPicker` on `Planner`, `TreeView` / `Timeline` / `Heatmap` / `ReorderableList` on `Records`, and `Carousel` on `Advanced`. `PageView` is not a widget of its own: `Pager` plus `PageIndicator` already covers turning and locating a page. `QrCode` / `Barcode` only draw the bits; the encoder is not this layer.

Explicitly out: `Map`, `Video`, `Lottie`/`Rive`, `Hover`, `Mouse`, `Semantics`, `RTL`, `MediaQuery`. Not for lack of capability, but for lack of an input device, a screen reader or multiple sizes.

## Internationalisation

Two layers: this documentation is bilingual; panel strings come from `shared::i18n`.

The vocabulary is an enum with an exhaustive match, so a missing translation fails to compile; each language is its own catalog (`i18n/en.rs` / `zh_hans.rs` / `zh_hant.rs`), and `msg.rs` keeps only the enum and the dispatch:

```rust
pub enum Lang { En, ZhHans, ZhHant }

pub enum Msg { CameraTitle, NoCam, /* ... */ }

impl Msg {
    pub const fn bytes(self, lang: Lang) -> &'static [u8] { /* ... */ }
}
```

A page takes `lang` once at the top of `root` / `declare`, then builds the local `let t = move |msg: Msg| msg.bytes(lang);` and writes static words as `t(Msg::X)`; `format_*`, `const fn`s and helpers still take `lang` explicitly.

| Layer | Entry | Notes |
| --- | --- | --- |
| Build | `IOT_LANG=en\|zh\|zh-hant` | Same `option_env!` and parsing as `IOT_BOOT_PAGE`; `zh-tw` / `zh-hk` / `zh-mo` alias Traditional |
| Runtime | `SettingsIntent::SetLang` | The `EN` / `中文` / `繁體` chips on `Menu`; `services::settings` writes `DeviceState.lang` |
| Snapshot | `FrameSnapshot.lang` | Pages read the snapshot only |
| Widgets | Take `&[u8]` only | Translation happens in the page |

Every page shares one repaint rule, `Repaint::Page`: it fires when the page stamp, `lang`, `theme`, `backed`, `glow`, `backlight` or the page's own record moved. A page declares `Repaint::Page` (overlay pages `PageOrOverlay`) and writes no `*_moved` of its own. A pure scroll has one entry point too: `PageSnapshot.scroll`'s `ScrollFrame` is filled once by `Services::snapshot(page)` from the shown page's host, and `settled()` zeroes every region's offset and clears `moving`; `PageDescriptor::with_scroll()` is only a switch; the two pages moved by scrolling alone (`Text` / `List`) write that declaration once through `PageDescriptor::scrolling(view)`, and `*_shift` is no longer copied per page.

The default is `en`, matching the panel's current wording; `IOT_LANG=zh` builds a Simplified Chinese panel, and `IOT_LANG=zh-hant` (or `zh-tw` / `zh-hk` / `zh-mo`) builds a Traditional one.

Layout constraints:

- A reading row is a fixed `page::FIELD_W = 84 px` (14 ASCII cells), with the value slot `page::VALUE_W = 66 px` (11 cells) right-aligned. A wider value keeps its own width instead of truncating, so labels stay short.
- Long strings go through `Title` (full row) or two lines in `EmptyState`.
- The `~` from `text::fit` is a fallback, not a design; every reading label needs a width test.
- The bitmap `ui12.bin` covers GB2312 + Big5; a missing glyph draws □. New strings require `iot-tool font --merge <bdf> --chars <list>`, with `every_word_the_panel_prints_has_a_bitmap_glyph` passing.
- SSIDs, MACs, IPs and logs are data, not copy.

Not done: RTL, ICU plurals/gender/interpolation, locale number formats.

## Cell drawing

`ListTile` is the smallest example:

```rust
pub fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, theme: &Theme) {
    // selected fill + four text runs, zero nodes
}
```

A list lays out visible rows only:

```rust
for (band, index) in list_window(top, rows, total).enumerate() {
    let row = Rect::new(area.x, area.y + (band * ROW_H) as i32, area.w, ROW_H as i32);
    tile(index).draw(canvas, row, theme);
}
```

`Chart`, `Gauge`, `Keypad` and `Scrollbar` likewise go through `Ui::custom(painter)`, one painter per leaf; `PAINTS = 16` is the page-wide ceiling. Drawing and hit testing share one geometry source: the page's `shape` module.

## Geometry publication

`on_input` caches no geometry: once `Ui` has laid out a frame, the framework collects every tagged node into `ui::layout::Layout` — one `Hit { tag, slide, z_index, rect, interaction }` per hit — and hands it to the page with the input. `on_input(op, state, layout)` reads `layout.hit(x, y)` for the topmost hit (`at` for the tag alone, `slides` for the sideways-drag capability), `layout.rect(tag)` for the rectangle the page itself painted, and `layout.scroll(area)` for a scroll box; the rectangles already have the scroll offset applied, so a hit test adds none. A hit is the **topmost** box: later declarations cover earlier ones, so `hit`, `at` and `rect` search back to front, matching draw order. Whatever a scroll box clips away takes no part in a hit: `hit` asks not only the box's rectangle but the part of it inside the region that clips it, so a control scrolled under the header or off the panel never catches a finger, while `rect` still reports the whole box, which is what a slider or a menu anchor needs. `Layout` carries a page stamp: when it does not match `state.page()` the framework supplies `Layout::EMPTY`, so the previous page's rectangles never answer this page's tap.

At the input boundary the framework wraps the `Layout` in `shared::ui::interaction::target::Target`: `Press` / `Tap` carry a point, so `Target::path(x, y)` yields the whole hit chain under it in stacking order; `Drag` / `Swipe` carry only a finger. A held finger's landing spot is recorded by `Pointers`: `Services::on_input` reads `Pointers::tag` before `observe` takes the lease, and `Target::with_held` sends later events back to the same control, so no page pairs them itself.

A control writes its role where it is declared: `wheel::HourWheel` and `color_picker::Swatch` in their own `build`, `picker::PickerViewData::declare` in its own declaration, each calling `.interact(role, a, b)`; a page's self-painted canvases (table, chart, tree, timeline, heatmap, pager, dots, carousel) mark a role in the `root` declaration too. `claim` in `services/gesture.rs` walks `Target::path`, takes the first tagged hit and turns it by role — `day_at` / `star_at` / `row_at` become a `Tap`'s `value`, while the box and coordinates go into `Wheel` / `WheelEnd` / `Point`; `GestureIntent` carries `rect`/`tag` itself, so neither the page nor a controller measures a box in advance. A role is an opaque number: the constants live in `shared/ui/foundation/role.rs` and only `services/gesture.rs` reads their meaning. An untagged high-z node is a backdrop, and `claim` answers `None` when it reaches one.

A box the page needs inside `apply` (the scroll host, a slider track, a pager strip, a list, a menu anchor) is no longer measured every frame: the scroll host still takes its `Scroll` rectangle in `LocalPage::remeasure`, while every other control's box arrives with the `GestureIntent`; `apply` never touches the `Layout`, which `apply_never_reads_the_layout` pins, and a value read off the picture (a slider's travel as `pct`) goes straight into the intent, so no coordinate reaches `apply`. `PAINTS = 16` is the self-painted leaves per page and `MAX_TAGS = 32` the tags one frame can report (`Menu` / `Widgets` with 24 buttons are the widest), and `every_page_reports_all_its_tags` pins that nothing is dropped silently.

Tags come from two places: a page's own controls use a fieldless `#[repr(u16)] enum Action` (`tag()` is its discriminant, `ALL` lists every variant, and the default `from_tag` scans `ALL`), while a component family's tag is a `TAG` / `CARD` / `ROW` / `ITEM` constant in its own module — `table`, `chart`, `gauge`, `heatmap`, `pager`, `carousel`, `dots`, `reorderable_list`, `keypad`, `keyboard`, `picker`, `dialog`, `popup_menu`, `sheet`, `tree_view` and `timeline` each take a distinct range. A page's `Action` therefore holds only the buttons it draws itself; a repeat across pages is harmless (the `Layout` carries a page stamp) and a repeat within a page is caught by that page's explicit `tags()` list. Sub-cells (a calendar day, a star, a dialog month cell, a table row, a chart column, a heatmap cell, a list row) no longer synthesise a tag: they share the family's base and carry the index in `GestureIntent::Tap { tag, value }`, settled by a single `match` per page. A component owns its size, tag and fingerprint: `ui.add(calendar::Calendar::new(tag, year, month, day).width(w))`, `wheel::HourWheel::new(tag, view, labels)`, `rating::Stars::new(tag, count, whole)` and `color_picker::Swatch::new(tag, picker)` each hand their painter to `Ui`, and the page supplies only data and tags; `PickerViewData::declare(ui, overlay, lang)` declares the card and its 0..3 columns itself, so the page no longer allocates slots.

## Hit testing and events

### `LocalPage`'s order

A gesture has one path: `ScrollPage::on_target` calls `gesture::claim` for a `GestureIntent` from the hit chain, the scroll host's `Scroll::feed` takes its share, and the rest asks the page's `on_target` first (a body that translates raw gestures itself), then reaches `handle_event`. The box's answer decides the lift: a page-claimed `Tap` and a slider's `SlideEnd` still reach the body, while a lift that only ended a scroll does not, or a flick would pick the cell it started on. The default order has two steps: ask `controllers()` first, and any `Handled` ends the event; only a `Tap` no controller claimed reaches `on_action(tag, value, state)`, and every other gesture stops at the page. `on_action` is the page's only event entry: slides, key grids, reveal animations, overlay latches and dialog navigation belong to controllers, and only a tag that needs a page record or a business intent arrives here. Overlays share `shared/ui/interaction/overlay::State` (trigger / dismiss tag, open, anchor): the trigger's `rect.bottom()` becomes the anchor, so the page never handles a `rect`. The scroll host's `on_leave` resets the scroll, resets the controllers and then forwards to the page; a page that owns its scroll advances it in `tick`.

- One order, written once: `claim` in `services/gesture.rs` walks `Target::path` from the top and takes the first tagged hit, turning it by the role on the node; whatever the page does not claim falls to `Scroll::feed`, and a captured finger never falls through to the scroll box, so a drag's lift is not also read as a scroll. The `GestureIntent` never leaves the page: a page implements only `on_action` and `controllers`, and the default `handle_event` turns the `Tap` the controllers left into a tag and wire value; a demo page's `apply` stays empty. An overlay opens and closes through the node's `.z_index()` and tag alone; a page lists no sources and implements no common trait.
- Widgets: a tappable component carries `Style::tag` (plus `Style::slide()` when it takes a sideways drag), the framework publishes the geometry as a `Layout`, and `layout.hit(x, y)` yields the intent id and its capability while `layout.at(x, y)` yields the id alone.
- Wheels: `GestureIntent::{Wheel, WheelEnd}` carries no wheel-set code and does carry `rect`, the wheel's box in that frame; only `Planner`'s `claim` consumes them, handing the sample straight to `picker::Dialog` or the page's `wheel::Wheel`, so they never reach the business layer.
- Cells: the page's `shape` constants compute rectangles shared with drawing.
- A `NodeId` is valid only within one declaration and never crosses frames; use `tag` for a stable id.
- An overlay is an `absolute` child; flex, wrap and scroll boxes all place their out-of-flow children, and an `absolute` child on the root measures correctly. `Toast` is a root sibling: `bottom` plus `z_index` over the page, and the page declares it only while it is open; the other overlays still live in a `stack`, with the page deciding visibility.
- Widgets know nothing of `InputEvent`; `on_input` turns `InputIntent` into the page's own verbs (a demo page) or a product intent (Menu / Lighting).
- A hold latch belongs to the page (the slider's is `values.pressed`) and every gesture that ends must clear it: with the latch still set, a 2 px drift becomes a drag and the next tap never becomes a `Tap`.

## Budgets and tests

| Item | Tool |
| --- | --- |
| Nodes | `ui.node_count()` |
| Text | `ui.text_bytes()` |
| Colours | The page-wide `MAX_COLORS` |
| Golden | One fingerprint per page and debug state; `Advanced` / `Planner` / `Records` / `Feedback` / `Extended` / `Chart` / `Data` / `List` add two each |
| Hit | Painted rectangle equals the headless rectangle |

After a change:

```sh
cargo test -p iot-app --lib --no-default-features --features host
moon run iot:check-s3
moon run iot:check-c6
moon run iot:check-host
```

## Adding a widget

1. Pick the shape: Cells when the row count grows with data, otherwise Widgets.
2. Props are `Copy`, text is `&[u8]`, optional slots are `Slot`.
3. Use existing `Theme` tokens only; change `Theme` before adding a colour.
4. Implement `Widget` or `Cell::draw`, within five nodes per instance.
5. Add a golden and a hit test; update this list.
6. Add no Cargo feature; unreferenced modules are dropped by the linker.

## References

Flutter's [widget catalog](https://api.flutter.dev/flutter/widgets/widgets-library.html), [`ListTile`](https://api.flutter.dev/flutter/material/ListTile-class.html), [`WidgetState`](https://api.flutter.dev/flutter/widgets/WidgetState.html) and [`ButtonStyle`](https://api.flutter.dev/flutter/material/ButtonStyle-class.html); MUI's component taxonomy; shadcn/ui's component list and `data-state`; LVGL's parts/states; embedded-gui and Guillotine from the Rust ecosystem are API comparisons only, not dependencies.
