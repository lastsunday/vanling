+++
title = "Architecture"
weight = 10
[extra]
source_file_hash = "a5126ee9cad5bfe20a3239ee210eb380d4f7d6c8"
translated_at = "2027-01-02T08:49:15Z"
+++

# Architecture

## Overview

A state machine whose trigger points are intents, advanced one frame at a time.

### Flow

1. Chip init takes the peripherals (buses and pins), logging, the heaps (radio, other) and registers the heap-free hook
1. Wire the board from those buses and pins: the board object, the timer source, the software interrupt
1. Create and start the RTOS from the timer source and the software interrupt
1. Add the radio's hard init (`iot_chip_esp::ungate_radio()`)
1. Take the persistent store
1. Merge the product run and the network run into one task
   1. product run
      1. take the output-surface list from the board
      1. take the input-event list from the board
      1. take the motion events, their enabled state and their capabilities from the board
      1. take the audio events and their enabled state from the board
      1. record what each capability demands
      1. take the speaker object and its enabled state from the board
      1. take the camera object and its enabled state from the board
      1. create the renderer
      1. walk the surfaces, build a lamp or screen renderer per role, and hand the camera to the screen
      1. create the device manager, handing it the capabilities, demands, parameters and overrides
      1. create the configurator, the speaker handle and the demand handle
      1. start the main flow from the speaker handle and the demand handle
         1. speaker handle and software interrupt
            1. the clock-driven sound-playback engine
            1. the input-event engine
            1. the render engine
         1. speaker handle, no software interrupt
         1. no speaker handle
   1. network run

## Layers

`iot-core (mechanisms, driver seams, pixels and glyphs) → iot-chip-esp (esp family runtime) → iot-bsp-esp (per-board wiring) → iot-app (product pages and state machine)`

- **Wiring lives only in the `bsp/` board modules**: fixed pins inside `Board::new(Peripherals)`; business code must not reference pin numbers.
- **iot-bsp-esp has two layers of components**: `components/` holds real components (chip drivers, parameterised by bus/pins, board-agnostic), and `virtual_components/` holds abstract components (real components assembled into a virtual device, e.g. `Screen` assembling an ST7789 panel, its backlight and an internal-SRAM strip into a `ScreenSurface`). The board module only picks pins and assembles; the components themselves are shared across boards. On the S3 the panel uses a 320×24 strip (`PANEL_STRIP`, 15,360 B, 10 bands per frame), while the camera DVP ring is a separate `FRAME_ARENA` (160×120×2 = 38,400 B); they do not share a frame buffer.
- **`core::ui` knows pixels and glyphs only**: `Canvas` holds the panel dimensions, the ground and either a whole-frame or one-band pixel slice; `font` cuts glyphs, `typeset` breaks and prohibits lines, `layout` is a box model in Flutter's vocabulary (flex/wrap/stack/scroll) and `panel` derives the panel's measurements from the face. It names no page, snapshot, network, product or chip. The page shell (`shared::surface::Panel`) and the page furniture (`shared::page`), the page views and the network geometry live in `iot-app`, so they stay host-testable without a screen.
- **bsp draws but names no page**: `bsp-esp` owns the panel strip, DMA, panel and camera sampling, and hands `ScreenTarget` (with the current `band_top`)/`ScreenContext` to the app through `core`'s `ScreenPainter` seam. Page state and the repaint gate live in the app; bsp knows neither `FrameSnapshot` nor any page type.
- **Each component is its own feature**: one feature per component, gated once at the `mod` in `components/` (absent = file does not exist); a board feature is an aggregate list of components (see the module axis in `features.md`).
- **iot-chip-esp**: chip init / logging / RTOS / panic definitions; the app-level entry macro `#[esp_rtos::main]` stays in the app's bin entries (`main.rs`, `bin/*.rs`).
- **iot-bsp-esp**: board differences converge in the `type Board` alias, the `HEAP_BYTES`/`SETUP_HOST` constants and the feed's landing (`Feed::Interrupt`/`Inline`) inside the per-part `start_executors`; one `#[cfg(feature)]` per board and per part respectively. The boot sequence itself is shared and carries none.
- **iot-app**: the application layer, product name `vanling`; zero chip dependencies in business code; flash/RAM budgets go through linking and partitions, not the type system.
- **Naming convention**: board layer uses board names, application layer uses the product name `vanling`; never duplicate.
- **Pure-logic modules used only inside bsp stay in bsp**: `hardware.rs` (the boot inventory) knows neither board nor chip and is host-testable. The sound catalogue (which `Sound` is which `.mid`, and how it becomes a frame) lives in `iot-app`: a board's `Speaker::play` takes a `Box<dyn SampleSource>`, frames rather than a name. The face, line breaking and layout live in `iot-core::ui`; the page shell, view layers and network words live in `iot-app`. The peers left in `core` (`geometry`/`light`, including RGB565 packing and inversion) are there because both the pages and `intent` read them; the key grid belongs to the Network page: its vocabulary is in `app::shared::intent` and its geometry in `app::services::network::shape`.
- **main entry**: the product binary entry (`bin/*-probe.rs` are their own probe entries); chip init, the heap, the executors and `Wiring` all live in `main.rs`, with the per-family branch in `start_executors`. The product and the panel bench share that path; the `panel-bench` feature only decides whether the entry finally calls `lib::run` or `bench::run`.
- **`iot-tool` sits outside that chain**: the only crate that is not device code; it builds the firmware's assets (`font`, `midi`, `pinyin`) and drives the boards from the host (`flash`, `reset`, `log`, plus `elf stack|ram|symbol|addr|disasm`), calling only `espflash`, `nm` and the toolchain behind `scripts/iot-xtensa.sh --image`. **No dependencies** — a change on the device side must not be able to break the thing that builds the device side's assets or flashes it. The only bare-metal `--workspace` left is the one in `lefthook.yml`, which excludes it; every `moon` task names `-p` and never reached it anyway. Its entry points are `moon run iot:tool -- <command>`, `iot:test-tool` and `iot:gen-midi-assets`.

### Status vocabulary: four questions, one owner each

"How is it?" has four answers within one boot, and they do not share a lifetime. Mixing them turns a persisted fact into a runtime conclusion.

| Question | Type | Owner | Lifetime |
| --- | --- | --- | --- |
| Is this part built into the board? | `Backed` | `app::shared::model` | Decided once at composition, fixed at runtime |
| Did this part answer at boot? | `Presence` / `Evidence` | `bsp-esp::hardware` | Once per boot |
| Does this boot count? (across resets) | `ResetRecord` / `BootMode` | rule in `core::boot`, register in `chip-esp::boot` | RTC, survives a reset |
| Has this boot proved itself? | `Readiness` | `core::boot` | RAM, lost on reset |
| Does this part answer now? | `Health` | `app::shared::model` | Runtime |

`Readiness` is the RAM half: the first frame has been flushed to every wired surface and the network stack is up (or this build deliberately has no radio). The watchdog calls `mark_healthy()` once both arrive and clears the count — time alone is not evidence.

Names follow the work: a one-shot report is `*_reported` (`first_frame_reported`, `health_reported`, `chain_reported`), taking a fact in is `note_*`, sending it out is `report_*`, and setting a persistent marker is `mark_*`. Data a page publishes is `*Snapshot`; the drawn half of a live state is `*ViewData` (`WheelViewData` / `PickerViewData` / `TimeViewData` / `ScrollAreaViewData`), paired with its state (`WheelState` ↔ `WheelViewData`); `MonthDay` / `TimeOfDay` are date and clock values and take no view suffix.

## Inside `iot-app`

`app/src/` is organised by vertical slice: each page is its own slice (a file for a small page, a directory for a large one), cross-page truth and vocabulary live in `shared/`, the composition root and the presentation layer stand apart, and wiring happens only in the composition root.

A page is where the device is, not a picture on a screen: `Route.needs` asks only what the board wired; whether the page model is available is answered by `Services::PAGES`, and whether a physical panel exists is answered separately by `DeviceState::has_panel()` (`SurfaceRole::Screen`). A build with no panel but with `page-model` (the C6 remote scene) still has a real landing page and button paging, while `Headless` belongs only to builds without `page-model`; the lamp, demand, server auto-resume and network setup keep reading the panel or board capability as their own physical/output facts.

| Path | Responsibility |
| --- | --- |
| `lib.rs` | composition root: take the remaining capabilities, build `DeviceManager`, start every app worker, await the coordinator; `run` is the product entry, `run_with` takes one caller-boxed system and only `bench::run` uses it |
| `main.rs` | the product entry: chip init, heap, executors and `Wiring`, then `lib::run` or `bench::run` by feature |
| `services/` | the product's services (pages plus the device's own `nav`/`light`/`settings`), one vertical slice each: a page is `services/<page>/mod.rs` with its input contract in the sibling `tests.rs` (layout, tap and declaration-budget helpers shared through `services/testkit.rs`); a small page with no gestures (`env`/`input`/`splash`) stays one file, and a large page splits further into `model` / `controller` / `shape` / `view`. The page layer is its own layer: `services/mod.rs` picks `localpage.rs` or `localpage_off.rs` at the one `mod localpage` declaration according to the `page-model` feature, pure page modules are declared inside `localpage.rs` with `#[path]` and re-exported by `pub use`, so business files carry no page gates; on, `Pages` holds every page field plus `Pointers` and `get`/`get_mut`/`on_input`/`snapshot` and the lifecycle live in `localpage.rs`, with each service's page half in its sibling `localpage.rs`; off, the matching `localpage_off.rs` supplies same-signature no-ops and `headless::buttons` owns the button. The layer holds exactly two kinds of module: a Page (`impl LocalPage`, with `ScrollPage<B, N>` owning the scroll half of a scrolling page; it owns the layout and gesture translation, while a stateful component keeps its own raw input and the page only consumes the events it returns) and a Service (`impl Service`; it owns the business), neither calls the other, and cross-page talk goes through `BusinessIntent` alone; there is no input skeleton shared between pages — the order comes from the frame itself: every control writes an opaque interaction role where it is declared (`Style::interact(role, a, b)`), `services/gesture.rs`'s `gesture::claim` walks `Target::path(x, y)` from the top, takes the first tagged hit and turns it by role, a held finger's landing spot is recorded by `Pointers`, and the page consumes only the resulting `GestureIntent`; what the page leaves falls to `Scroll::feed`. `mod.rs` defines the `Service` every operating platform shares (`apply` takes `(&BusinessIntent, &mut DeviceState)` and touches no layout; the Menu's `SectionUi` demo pages consume their own verbs in `claim`/`handle_event` and leave `apply` empty, page-private records stay in the page module, and only state more than one page reads enters `DeviceState`; only the dispatch table unwraps a cross-page intent); `localpage.rs` defines the local platform's `LocalPage: Service` (only `root` is required; `on_input`/`on_target` are the input stage, and `publish`/`controllers`/`on_action`/`handle_event`/`on_tick`/`frame`/`remeasure`/`descriptor`/`tick`/`on_enter`/`on_leave` all default, so the scroll host writes only the scroll half), while `mod.rs` keeps the `Services` holding every service and its one dispatch table (the dispatch arms: `Page(PageId)` or the device's own `Navigation`/`Light`/`Settings`), and `localpage.rs` holds the one `PageId → PageDescriptor` map; page fields live in `Pages`; off, `Pages` is empty, the snapshot is empty and `on_input` asks only `headless`; `Services::on_input` is the input boundary: a transient page is asked directly; otherwise a button click or hold goes to navigation first (the click turns the page, the hold goes home), so no page can keep either; gestures are the page's alone; `Headless` skips paging so the page keeps the click (the lamp); a board with no panel but with the page model (the C6 scene projection) turns pages normally; a page's input contract sits in its own `tests.rs`, and the cross-page golden table lives in `services/tests.rs` |
| `services/{menu,attitude,camera,text,widgets,scroll,lighting}/{mod,tests}.rs`, `services/{input,env,splash}.rs`, `services/headless/{mod,localpage}.rs` | single-file pages with one canvas: each page type's `root` declares the whole page; `text` scrolls two independent regions through the shared `Scroll<2>`, `scroll` is the bar demo (switching `Off`/`Auto`/`On` at runtime), and `menu`/`widgets`/`lighting` resolve hits through the framework's `Layout`; `headless`'s page half returns `()` from `root` and binds only the buttons and the lamp, while its button bindings live in the always-compiled `buttons`. These pages' `LocalPage`/`root` exist only under `page-model` |
| `services/settings/{mod,tests}.rs` | the device's own record: the panel language `DeviceState.lang` and palette `DeviceState.theme`, written only when a page reports a `SettingsIntent` |
| `services/audio/{mod,tests}.rs`, `services/speaker/{mod,tests}.rs` | `mod.rs` holds only the business `Service` (`AudioIntent` / `PlaybackAction`); translation and drawing are in the sibling `localpage.rs`; records more than one consumer reads, such as `AudioState`/`PlaybackState`, stay in `shared/model` |
| `services/network/` | `mod.rs` is the business `Service`: `LinkIntent` is always handled and `NetworkIntent` lands in the draft behind the gate; the page half (gesture translation, strip and hits) is `localpage.rs`, with a same-signature `localpage_off.rs` off, and `controller/`/`shape.rs`/`view/` are gated with `page-model`; `shape.rs` is the one geometry the list, key grid, strip and confirmation box share (drawing and hit tests both read it); `view/` is split by band (`header` / `content` / `overlay`, with the words in `text/`) and `shape::Band` decides the order they stack in; `NetworkView` lives in `shared/model/network_view/` because the snapshot has to name it |
| `shared/` | cross-page truth and vocabulary: only what more than one page reads, and the leaf of the module graph |
| `shared/model/` | records the workers write and the render loop reads, one file per domain; `device.rs` is the aggregate `DeviceState`, `time.rs` holds the `MonthDay` / `TimeOfDay` value types and `WallClock`, `status.rs` holds footer transient posts, touch/button/remote marks, three-second linear fade, the minute boundary and the 500 ms microphone/speaker waveform liveness deadlines, and `network_view/` is the Network page's view (owned by the page, copied by the snapshot, never read by the link; gated by `page-model`), and `NetworkState`'s page queries (`index_of`/`is_saved`/`len`/`setup_host`) are implemented there too |
| `shared/route/{mod,nav}.rs` | the route table and `Navigator`: `PageId` is the destination, `route()` is the exhaustive match, `ALL` is the only order (the button walks it too) |
| `shared/intent/` | inbound messages: `InputIntent`/`BusinessIntent` and the questions each page asks, including the cross-page `Confirm`; the lamp's verb `LightAction` and the `BusinessIntent::Light { instance, action }` variant are defined here; `keyboard.rs` is the key vocabulary the Network page types with (`Key`/`Layer`/`Cycling`, the multitap window, the candidate character table per layer) |
| `services/gesture.rs` | the gesture layer: `gesture::claim` walks `Layout::path` in the frame's stacking order, takes the topmost tagged hit and turns it by the role on the node; whatever the page does not claim falls to the page's `Scroll::feed`; the role constants live in `shared/ui/foundation/role.rs` and only this file reads their meaning |
| `shared/model/light/mod.rs` | the light record: mode, time-based effect table and palette; `LightState::apply` lands a `LightAction` on the next mode, and `can` says whether the mode accepts that verb; `Effect` (`Steady` / `Breath` / `Cycle` / `Aurora` / `Candle` / `Pulse` / `Heartbeat` / `Lightning` / `Sparkle` / `Strobe` / `Police` / `Sos`) is drawn by one sampler in `iot-core::light`; `Glow { scope, breath }` says which pages a breath may reach and how it breathes, and `Backlight` is the panel backlight's only source (implementation is split across `light/{state,tables,actions,breath,notice}.rs`; the root file only re-exports) |
| `shared/snapshot/{mod,page,none}.rs` | the product snapshot: `mod.rs` fuses every subsystem's state (including the audio and playback snapshots and `FrameSnapshot.status: StatusSnapshot`); the footer status band copies only `Copy` fields (recording/camera/playing/muted/upload-download activity, link state, input and link transient posts with alpha, clock, attitude, `mic_live`/`speaker_live`, and separate 32-column playback and recording waves), taking the recording wave from `AudioEnvelope::recent_scope` within the microphone live window and the playback wave from the mixer peak ring within the speaker live window, and counting saved-file playback as playing; `page.rs` holds the page records, `PageSnapshot`/`PageContext` and the page-only `PageSnapshot::animating(page)`, and off `page-model` `none.rs` stands in with the empty `PageSnapshot` |
| `shared/i18n/` | panel copy: `Lang`, `Msg` and the fixed words no language moves; a leaf that reads `core` only |
| `shared/ui/` | widget vocabulary: `foundation/` holds `State`/`Theme`/`Slot`, roles and tags; `layout/` holds the page furniture (value components, plus `reading` / `band` drawing); `widgets/` holds every reusable component, flat, one file each (large components such as `keyboard/` are split into `grid`/`text`/`typing`/`selection`/`field`/`render`); `interaction/` holds controllers, scrolling (`scroll/` is split into `state`/`drag`/`controller`/`sample`), `grip.rs`, `target.rs`, `pointer.rs` and gesture recognition; `draw.rs` is the framed-box and text vocabulary self-painted canvases share; reads no snapshot |
| `shared/page.rs` | the page skeleton: `Scroller`, `Scaffold` (the gallery-page shell: a title and one scroll region), plus `typing`, `theme`; the pure furniture is re-exported from `shared/ui/layout`; gated by `page-model` |
| `shared/surface.rs` | the paint surface `Panel`: declaration → layout → draw; it reads a snapshot and no page; the 12-row footer is an always-on status band (`surface/status.rs`): the left side paints UTC `HH:MM` (hidden without RTC/SNTP) and touch/button/remote/link transient posts fading linearly over three seconds (remote marks carry an 8 px icon and short word, truncated by character before the fixed slots), while the right side keeps fixed slots ordered right to left: two-digit debug `FPS`, the server slot immediately left of `FPS` (`SERVER_W = 13`: server glyph while serving with a 4-column padlock overlaid in the same slot when TLS is on, `info` for plain HTTP and `success` for TLS, empty when not serving), resident download/upload arrows (grey when idle, `info`/`success` when active), the link icon, the 10×10 attitude level (frame/centre mark plus a 2×2 gravity dot moving ±3 px with roll/pitch, ignoring yaw), `CAM`, `MUTE`, the combined status-only activity icon (live-microphone-only `REC`, live-speaker-only `PLAY`, both responding with a distinct combined glyph) and a 64 px dual-channel waveform immediately left of the activity icon (playback left, recording right per column, independently gated by 500 ms live windows and drawn simultaneously), with 1bpp monochrome icons in the theme's semantic roles; persistent marks show only while active, recording/playing/either live waveform window animates the band, transient posts wake the parked loop on 50 ms fade steps plus expiry and minute boundaries, and a status change or theme switch earns its own `footer_damage`/`footer_changed` and joins the repaint predicate; while the camera streams to the browser (`WANT_VIDEO`) `ScreenPainter::paint_footer` repaints only the footer rows of the current panel strip and ships only `footer_damage()` on a `Gated` capture pass (the camera ring and panel strip are separate storage; see `@/records/iot/camera.md`); gated by `page-model` |
| `state/manager/mod.rs` | the read side: ownership and construction of `DeviceState` (`Boot`, `DeviceManager::boot`), the owned `Services`, the per-page `DemandPolicy`, and the getters the coordinator and the render loop read |
| `state/manager/write.rs` | the write side: every write from the bus, a worker report or the clock's tick; records move only here |
| `state/env.rs` | build-time configuration (`IOT_BOOT_PAGE`, `IOT_LANG`, `IOT_THEME` and overrides) |
| `render/engine/` | surface-agnostic: `Differ` decides *what* to show (`differ.rs`), state→appearance lives in `projection.rs`, `appearance.rs` defines `Topic`/`Appearance`, `color.rs` steps the colour, and `set.rs` hands the appearance to the renderers that claimed it |
| `render/screen/` | the screen (`SurfaceRole::Screen`): `ScreenRenderer` (`mod.rs`), `painter.rs` calls `services::paint`, `repaint.rs` (frame drift and the repaint step); gated by `raster`. Without `raster` but with `page-model`, `render/snapshot.rs`'s `SnapshotRenderer` stands in: it computes and publishes the real `Layout` only while remote demand exists, allocating no pixels |
| `render/lamp/` | the light (`SurfaceRole::Lamp`): `LampRenderer`, one colour and nothing a screen would add |
| `render/wire.rs` | wiring: `wire()` turns the board's surfaces into `render::screen::build`/`LampRenderer`, and `RenderSet` is the handle this layer hands out; `wire` itself is ungated, and off `screen_off::build` drops a screen surface with a warn |
| `runtime/` | the tasks beside the model: the coordinator, the feature workers under `feature/`, and the `workers/` handles they share |
| `runtime/system.rs` | the `System` contract: `tick` takes the manager and the clock, `intent` reads the state its intent already wrote; a worker handle is held by the system |
| `runtime/coordinator/{mod,pacing}.rs`, `coordinator/systems/*.rs` | the coordinator `run_loop`: four steps per frame (process intents, system sweep, present, wait); `pacing.rs` holds the frame clock and the next deadline |
| `runtime/workers/{mod,inbox,input,playback,network,http,http_lane,media,cell}.rs` | the whole coordinator ↔ worker vocabulary; `http_lane` is the request loop the `wifi`/test build compiles; `media` holds the local media command queue and text-page share slot, `cell` is the steppable unit of cooperative workers; `mod.rs` holds only the re-exports, and every handle's one home is `Runtime` in `runtime/mod.rs`; the network command vocabulary lives in `shared/model/network.rs` |
| `runtime/feature/{mod,input}.rs` | the feature workers; `mod.rs` is the one `wifi` gate. Input worker: polling and demand scheduling; the board installs `PassThrough` and reports contacts, while `TouchGestures` from `shared/ui/interaction/recognize/mod.rs` is boxed once by the worker and folds them into Tap/Drag/Swipe |
| `runtime/feature/playback/{mod,sounds/}` | playback worker and sound catalogue; state→command lives in `coordinator/systems/playback.rs` |
| `runtime/feature/files/mod.rs` | `FilesHub`: filesystem surface injected through `HasStorage::supports_files()`, owning visible-path validation, on-demand cached capacity, paginated sorted listings, `.part`/`.part.bak` upload staging, recursive delete and cross-path rename, and refusing delete/rename of the active recording path, an in-flight upload target/staging path or a writer path protected through `protect_writer` (system logs and local media sessions); tapping a row on the device Files page keeps directory and `recordings/*.vlr` enter/recording actions, dispatches `.txt`/music/video extensions (case-insensitive) through `MediaIntent` to open text, play/stop music and play video while unknown files do nothing, and keeps the path being read/played highlighted after returning to Files with delete/rename answered `busy`; globally ≤1 upload + 1 download, with every storage call behind the `SharedStorage` spin lock and never held across the audio feed |
| `runtime/feature/system_log/mod.rs` | `SystemLogWriter`: drains the chip log ring on bounded coordinator ticks into `logs/system-YYYYMMDD.log` (`logs/system-uptime.log` when no local clock is valid), writing only at complete-line boundaries; flushes at 4 KiB or a configurable interval (default 30 s), flushes complete WARN/ERROR lines immediately, segments at 512 KiB and retains 30 days / 2 MiB by default, touching only `logs/system-*.log`; the active file is guarded through `FilesHub::protect_writer`, and config changes flush and close before reopening; disabling file logging drops the carry, drains the ring and keeps existing files, restarting from new lines when re-enabled |
| `runtime/feature/media/`, `runtime/workers/{media,cell}.rs`, `runtime/coordinator/systems/media.rs`, `services/media.rs`, `services/video/` | local media sessions (text/music/video): `MediaIntent` goes through `MediaService` to validate storage and paths (missing storage/file, directory or unsupported type map to `LocalMediaError`), and `MediaSystem` hands commands to the media worker; on every tick it also checks recording/recording-playback ownership and, while video is active, browser picture demand (`WANT_VIDEO`/`WANT_REMOTE`/`WANT_MIRROR`, mirror/scene demand), on which it sends `MediaIntent::Stop` and returns to Files; `StoredCodec` reads through `MediaReader` in bounded chunks (text: at most 8×64 B per step; music: 256-sample output from 4 KiB input chunks; video: 4 KiB chunks, `MjpegScanner` scanning SOI→EOI across chunks with a 256 KiB `REMOTE_JPEG_MAX` frame cap, `zune-jpeg` decoding 320×240 RGB888 into the two-slot RGB565 buffer), `MediaEngine` reports each step as one `MediaIntent`, and `DeviceSink` writes `LocalMediaState` (with `paused`), the text share slot, the music `MixHandle` and the video double buffer. Text pages target about 384 B and at most 12 logical lines, splitting on newlines or UTF-8 character boundaries, probing one extra byte over 64 KiB and marking `limited`, with the last page staying `Active` until stopped to protect the file; music `begin` sets a 4800-sample (300 ms) prefill gate and closes with a fade after draining naturally; video steps on a fixed 100 ms (10 fps cap) deadline, `pause`/`resume` stop/start stepping, and leaving the page, stopping or failure closes the sink and releases the buffers; the worker `serve` steps only when the session `wants_step()` and `MediaEngine::output_ready()` is true (video asks `video_ready()`, blocking only when the painter's pinned slot is not the front), otherwise it consumes commands without pre-decoding; `PageId::Video` exists only with `supports_files()` and a panel (absent on C6), declaring a fullscreen frame area and back-to-Files / pause-resume touch controls; storage reads never run in the render frame or interrupt feed loop |
| `runtime/feature/network/{mod,link,setup,provision,scan,store,watch,http,web,sntp}.rs` | `#[cfg(feature = "wifi")]`: the network worker — stack, link, panel-side setup, AP services, scan, credentials; `web.rs` is the page server both hosts share (`serve<const N>`), `http.rs` is the outbound client, and `sntp.rs` fetches UTC over UDP and reports `SetTime`; `limits.rs` holds the per-chip socket and buffer sizes; TLS picks `tls.rs`/`tls_off.rs` at one `mod` declaration (a no-TLS build forces `HTTP_ONLY` in `effective_web`), so consumers carry no `tls` gate |
| `web/` | the device page's routes: SPA files and fallback, `/api/v1/*` (including setup-only `GET/POST /api/v1/web` for the station web settings), the legacy setup routes; an action is only translated into a `BusinessIntent`/`NetworkCommand`, never written into state here; after auth `/ws` answers `describe` (device identity + compile-time manifest) and `manifest` (manifest alone), generating modules from `roles`/`backed` and board features: `display` is emitted only for a real `SurfaceRole::Screen` (`page/roles/display/backlight/glow` and `lighting`/`glow` actions), `lights` only for `SurfaceRole::Lamp` (`roles/lights` and `light`/`lamp` actions), and the compiled `page-model` no longer grants screen or lamp modules to a board with neither role, bit 6 of `backed` (`64`) opens the `files` module only on boards with filesystem support (`fields:["backed","sensors","local_media"]`, `groups:["files"]`, `actions:["files"]`), `local_media` projects the current local media kind/phase/error/path, while `sensors` state carries `log_enabled` plus four numeric log-setting fields and the `log-config` action requires the four numbers and accepts an optional `enabled` (default true), validated/clamped and stored through `SystemIntent`; all within `MANIFEST_MSG_BYTES = 1536`, answering `err` when it does not fit; the same `/ws` control connection also carries `files` JSON verbs (`openText` validates the path and rejects directories before sending `MediaIntent::OpenText`; `playMedia` accepts music/video extensions only, validates existence and not-directory, and sends `MediaIntent::Play`; `pauseMedia`/`resumeMedia`/`stopMedia` send the matching `MediaIntent` to the active local session; the `local_media` snapshot includes `paused`) and lane `0x18`/`0x19` binary framing (2 KiB chunks, 8 KiB ack window, session-close cleanup) |
| `assets/` | the setup side's own bytes: the `vanling-` AP prefix; the SPA lives in `apps/iot-ui/dist` and is embedded by `build.rs` (the protocol stays in `core`) |
| `../iot-ui/` | the multi-device console SPA (React + Mantine, its own moon project): Chinese and English bundled, hash routing `#/device/<address>/<selection>`; the device list (address + key) lives in browser storage and any device can be added by hand; for remote devices, state, actions, media and `describe`/`manifest` all go over `/ws` (per-view `sub` field-name lists, a full first state, then shallow merges of `diff.d`), while local Setup/KeyGate/Scan/Cert still use same-origin REST; direct remote access is gated by Local Network Access address spaces (`local-network`/`loopback-network`, never the old name), and dev mode can reach a real device via `VITE_DEVICE_ADDRESS` without routing around CORS through a Vite proxy; the manifest drives module navigation and an unknown type or mismatched version degrades to a generic panel; the `backed` files capability opens the file page (`FilesPanel`), which uses `FileClient` over the same `/ws` for JSON and binary frames, with the leader talking directly and followers relaying through `BroadcastChannel` across tabs, offering list/grid, multi-select, upload/download (`.vlr` original or `.opus` conversion), preview, browser-side ZIP archiving (keep originals or convert recordings, paginated recursion, progress/cancel and ZIP32 limits) and optimistic updates, `.txt`/music/video rows offer device read/play actions (shown by extension and `backed.files`, disabled offline or without storage), show reading/playing/paused/stopped status and errors from `local_media`, and provide pause/resume/stop, kept separate by wording from the browser preview entry, and the system-log switch and four settings live in the System panel's `LogSettings` (Switch + four NumberInputs); charts (Sparkline/TimeSeries) and the 6-axis CSS 3D attitude are written in-house with no new dependency; page chunks load lazily; only the firmware build reads `dist/`, it is not published on its own |
| `bench/{probe,replay}/`, `bin/` | bench-only drivers and entries: `probe/` is reached only by `bin/*-probe.rs`; `replay/` is the panel replay and the tap script that types text into the key grid (`point.rs` holds only the landing coordinates), reached only by `main.rs` through `bench::run` under the `panel-bench` feature, and compiled by the host tests. The product entry and the frame loop do not know `bench`; the `IOT_PANEL_BENCH` flag and the build-credential choice live in `state::env` |

The directions are held by a few honest rules in `iot-tool/tests/module_boundaries.rs` (the
compiler does not check module cycles inside a crate), not by an edge-by-edge map:

The layering is `lib → runtime → {render, state} → services → shared`; `assets` is a leaf shared by
`services` and `runtime`.

```
lib               → { render, state, runtime }
services/<page>   → { assets, shared::{i18n, intent, model, page, route, snapshot, surface, ui} }
services          → { services::<page>::controller, shared::{i18n, intent, model, page, route, snapshot, surface, ui} }
state             → { services::Services, shared::{intent, model, route} }
render            → { services::{descriptor, paint}, shared::{model, route, snapshot, surface} }
runtime::coordinator → { render, state, runtime::{feature::input, system, workers} }
runtime::system       → { state, runtime::feature::input }
runtime::feature::input    → { shared::{intent, model}, runtime::workers }
runtime::feature::network  → { assets, shared::intent, state, runtime::{feature::input, workers} }
runtime::feature::playback → { shared::model, runtime::{feature::input, workers} }
runtime::workers           → { shared::model }
bench             → { lib::run_with, services::network::{controller, shape}, shared::{intent, model}, state, runtime::{feature::{input, playback}, system} }
```

- **pages never import each other**: a page reads `shared` (including `DeviceState`); when a page needs something from another page, that thing belongs in `shared`
- **`services` is the only module that knows every service**: every page is a concrete type (`AudioService`, `NetworkService`…); the business `Service` always compiles and the page half is chosen by `page-model` (`localpage.rs` / `localpage_off.rs`); `Services::apply` is the one business dispatch table, one arm per `BusinessIntent` group; `state` asks only through `Services::on_input`/`apply`/`snapshot`/`enter`/`leave`, and `render` only through `services::paint` and the reads on `services::descriptor(page)` (neither exists off, where `render` is lamp-only or runs `SnapshotRenderer` scene projection); a page reads `shared` (including `DeviceState` and `FrameSnapshot`) and does not know `state`/`render`; vocabulary such as `PageId` comes from `shared::route`
- **`shared/ui` and `shared/page` name no page**: `surface::Panel` lays a page's declaration out into boxes and then paints them; `shared/page.rs` is the frame-aware skeleton (`Scroller`/`Scaffold`, plus `typing`/`theme`), the pure furniture and the widgets live in `shared/ui`, and `ui` knows only widget state; which page declares what is `services::descriptor(page).view`, and what a leaf paints is the painter it hands in where it declares itself. The page-only `shared/{page,surface}` and `shared/ui/{layout,widgets,draw}` exist only under `page-model`; `shared/ui/foundation` and gesture recognition always compile
- `shared` is a leaf: it does not depend on `state`/`services`/`render`/`runtime`. `DeviceState`, `PageSnapshot` and `NetworkView` live there so pages, the snapshot and rendering all look downward
- `shared` is eight buckets, one change reason each: `model` (records) / `route` (destinations) / `intent` (inbound messages) / `i18n` (words, the leaf) / `ui` (widgets and interaction) / `page` (page furniture) / `surface` (the paint surface) / `snapshot` (the frame and page views); `every_shared_bucket_has_two_product_readers` holds "one reader is not shared" and `the_shared_buckets_are_the_eight_the_taxonomy_names` holds the set
- **A test lives with the item it asserts**: in that module's own `tests.rs`; `state/tests/` is the only test tree split by topic, and the fixtures exist once, in `state/tests/support.rs` (`state::test_support` is only its re-export). Tests are not edges of the module graph, so `module_boundaries.rs` skips `tests/`, `tests.rs` and `test_support.rs`
- `runtime::workers` carries no `wifi` gate: the host build still holds `Network`, nobody answers
- `runtime::workers` never reaches a worker: it knows only `core` types, so `playback`/`network`/`input` can depend on it one way
- `runtime::feature::network` does not reach `services`/`render`/`runtime::coordinator`: the network worker reads the page and commands from `workers`, not device state

### The page model

Every page is a concrete type with two layers. `Service` is the half every operating platform shares: `apply(&mut self, &BusinessIntent, &mut DeviceState) -> (Option<Command>, Effects)` — the owner's own record settles first and the answer says what the device still owes and what has to leave the core, so one intent reaches exactly one owner. `apply` touches no layout: a value read off the picture is already in the intent, and a box the page needs arrives with the intent (the scroll host still takes its rectangle in `LocalPage::remeasure`); the Menu's `SectionUi` demo pages consume their own verbs in `claim`/`handle_event` and leave `apply` empty; only a cross-page intent enters the dispatch table. `LocalPage: Service` is the local platform's face and the only trait a page implements: `root` is the one required method and the rest default — `on_input`/`on_target` turn a local gesture into a business intent (`Option`, `None` when it means nothing), `controllers` hands out the page's own controls, `on_action` takes the tag and wire value no controller claimed, `handle_event` asks `controllers()` first and stops at a claim, so only an unclaimed `Tap` reaches `on_action`, `on_tick` advances the page's clock beyond its controls, `tick` is the runtime clock (empty by default; a page that owns its scroll advances it there), `remeasure` takes the `Layout` the frame just laid out — the scroll host refreshes its regions there, while every other control's box arrives with the intent, `publish` hands the page's private local UI state to the frame snapshot (the passphrase draft, keys, confirmation box; no remote platform sees it), `frame` hands out the page's scroll regions (empty by default), `root` takes `&PageContext` (`snapshot` / `screen` / `ground` / `frame`) and returns `impl Children`, `focus` names the frame's first focus tag (`0` by default), `descriptor` says how the page occupies the panel (`PageDescriptor::new(Self::view)` by default), while `on_enter`/`on_leave` default to doing nothing. A scrolling page is still a concrete `impl Service` + `impl LocalPage`, with `ScrollPage<B, N>` owning `B` plus a `Scroll<N>`: the wrapper forwards `root`/`view`/`focus`/`publish`/`controllers`/`on_action`/`on_tick`/`on_enter`/`on_leave` to the body and writes `on_input` (build a `Target`, then `on_target`), `on_target` (`gesture::claim` → `Scroll::feed` → `handle_event`), `frame`, `remeasure`, `descriptor` (`scrolling`) and `tick` (advance the scroll, then the controllers, then `on_tick`); `on_leave` resets the scroll, resets the controllers and forwards to the body, and the page alias keeps its public name (`pub type FeedbackPage = ScrollPage<FeedbackBody, 1>;`). A page lists no sources: `ScrollPage::on_target` hands the input to `services::gesture::claim`, which walks `Target::path`, takes the topmost tagged hit and turns it by the role on the node; a control declares its role in its own `build` (`wheel::HourWheel`, `picker::Dialog`), and a page's self-painted canvas marks one in the `view` declaration too. An overlay is no longer the source's own answer: the page gives the node `.z_index(n)`, `Layout::path` walks down from the greatest `(z_index, declaration order)`, and a high-z node with no tag is a backdrop — a point outside the layer lands on it and answers `None`, and the scroll region beneath it may not claim that finger either (`Layout::blocked`). Drawing stays in declaration order bottom-up, so z only decides hits, never repaints. Geometry travels with the intent: `Tap` / `Press` / `Slide` / `SlideEnd` / `Drag` carry `rect`, `Wheel` / `WheelEnd` / `Key` / `Pad` carry `tag`; controllers and the shared overlay state take the boxes they need, while the page's `on_action` receives only a tag and a wire value. `where Self: Sized` on `root` and `descriptor` keeps the `&dyn LocalPage` the local input table needs.

`PageDescriptor` is one page's panel answer: the declaration function pointer, the ground, whether frames come from the camera, the repaint step and trigger, and the pure-scroll answer. The builder defaults to no ground, no camera frames, `REPAINT_FLOOR_MS`, `Never` and no scroll; each page writes only its own difference. A page's repaint rule is one of `Repaint::{Never, Always, Overlay, When(fn), WhenOrOverlay(fn)}`, not a function with unused parameters.

The render answers come in two layers: `LocalPage::root` takes `&PageContext` and declares the whole page as a `Children` value tree — tuples are siblings, `Option`/`Either` are conditions, `Each` is a loop, `Column`/`Row`/`Stack`/`Wrap`/`ScrollView` and `Text`/`Node`/`Spacer` only wrap the same-named `Ui` methods, a reading row is a `Row` of `Text` values, and a self-painted leaf is a `Paint`; `view` is the function pointer `PageDescriptor` stores, and its default implementation captures the context once (ground and camera-frame fingerprint), hands `LocalPage::focus` to `Ui::focus`, then calls `root(&ctx).build(ui)`. The leaves and containers still land on `ui.row`/`ui.column`/`ui.stack`/`ui.wrap`/`ui.scroll`/`ui.text`/`ui.custom`, and `services::paint` hands `descriptor(page).view` to `Panel` (lay out once, draw glyphs and boxes, then draw each leaf's own painter), adding the badge; the other five answers are reads on `descriptor(page)` (`ground()`/`camera_frames()`/`repaint_step_ms()`/`repaints_on()`/`scroll_shift()`).

A scrolling page's `ScrollPage<B, N>` composes a `shared::ui::interaction::scroll::Scroll<N>`: it holds N regions (`ScrollId::new(i+1)`, the first one is `page::AREA` by default), `scroll_of(B::view)` runs one headless layout of the page's own declaration at construction, and after that `remeasure` refreshes the rectangles and travel from the `Layout` the painter just produced (keeping the offset and any glide), `tick` advances the glide and `on_leave` calls `reset()`. `ScrollPage::on_target` hands every input to the one entry, `Scroll::feed(op, layout, claimed)`: a finger the box already owns stays with the box, otherwise the page sources' `claimed` wins, and only then does the box take it by tag and region. A press on a glide first calls `stop(id)` and remembers whose touch it was: if the finger never moves again, its lift still counts as a tap at the press frame's coordinates, while a `Drag` makes it a scroll only. Drags, slides and lifts are consumed inside the box; only `Slide`/`SlideEnd` come back to the page (a slider is a page-owned horizontal control). `shared::ui::interaction::scroll::ScrollState<N>` still keeps each region's offset, velocity and held flag, plus bounce, the bar's mode and the pull threshold; `ScrollBarMode` is `Off`/`Auto`/`On` (`Auto` by default), `Auto` shows during a drag, a glide or a bounce, holds `BAR_HOLD_MS = 600` ms after the box stops, then fades its alpha linearly to 0 over `BAR_FADE_MS = 300` ms; each region has its own timer, so `tick` refreshes that span only for the region held or still moving. `bar_alpha(region, mode)` folds the three modes into one opacity (`On` always 255, `Off` always 0); on overscroll `thumb()` also shortens the thumb to at most half (floor 4 px) and pins it to the edge. `ScrollFrame` also carries `mode` and `bar_active`; any region's `Auto` hold/fade makes `bar_active` true, so `FrameSnapshot::animating()` keeps the renderer `TimeDriven` only until the bar is due to fade out, never just because an `On`/`Off` bar exists. After a press, `GestureEvent::Drag` reports every 2 px of travel; the box moves the offset directly through `drag` (half damping past an edge) and the lift hands over to `fling`: the velocity is signed, and below the threshold the region only comes home. A held region does not spring in `tick` while the others keep gliding; layout never clamps an offset, so the limit lives in the scroll host. `Scroll<N>` keeps one drag claim per finger (`[Option<Drag>; MAX_LEASES]`): a region already held keeps its finger, another finger may drag another region, so `text`'s two regions ride the same `Scroll<2>` instead of a state machine of its own. A scrolling page uses `PageDescriptor::with_scroll()`'s `Repaint::PageOrOverlay`, and the renderer stays `TimeDriven` while `FrameSnapshot::animating()` holds; `PageSystem` hands the wall-clock delta (0 on the first pass, clamped to `MAX_CATCH_UP_MS`) to `DeviceManager::tick_pages` in `schedule.tick`, so the offset reaches the same frame's snapshot and a slow rasterization frame does not shorten a fixed step.

A frame also has one focus slot: `LocalPage::focus` returns the frame's first focus tag and `view`'s default implementation hands it to `Ui::focus(tag)`; a widget asks `Ui::is_focused(tag)` to paint the focused state, so `field`/`search_field` no longer keep a private `focused: bool`. `Style::focusable()` marks a box that may take focus; a `Style::disabled()` box never enters the hit table, so `Layout::at` cannot answer it.

Pointer ownership is settled in `Services::on_input` before any page: `shared::ui::interaction::pointer::Pointers` keeps the frame each finger landed on, a page turn revokes the old leases, and an unknown id's drag takes over at the first frame it appears on. A finger the scroll box already owns (dragging, sliding, or the touch that just stopped a glide) stays with it inside `Scroll::feed`, so the page sources' `claimed` never reads that hand. A press on a gliding box also goes through `feed`, which calls `stop(id)` first: a finger that does not move again hands its lift to the page as a tap at the coordinates of the frame it landed on (`Pointers` keeps that frame), so it taps the control it pressed, while one that sends a `Drag` scrolls and never taps the row it slid over. The pointer table also supplies frame state: a held lease answers `PRESSED` (`Pointers::pressed`), a lease past the slop answers `DRAGGED` (`Pointers::dragged`), and a page reads it from the snapshot instead of keeping its own `pressed`.

The `text` page body is a fixed 1024 B window (`TEXT_WINDOW_BYTES`) preloaded with the default sample at construction; in reading mode the worker fills it page by page (64 KiB cap, pages past it show `LIMIT`). Within the window `typeset::wrap` breaks lines on byte ranges and widths stored in the snapshot, the declaration turns each into a `nowrap` node with an explicit width, and `layout_text` skips `max_content` for a nowrap node whose width is already fixed; scrolling to the bottom with more text left requests `TextNext`, and the final page stays active until stopped. `\n`, `\r` and `\r\n` all break the line; input accepts UTF-8 only (invalid bytes become U+FFFD, a BOM is stripped only at stream start, no GBK/GB18030 conversion), missing-glyph counts cover the current window, and reading mode adds a back button to Files while leaving restores the default sample.

Text has one face: a 12 px Fusion Pixel bitmap (`Face`) covering GB2312 plus Big5 (15,466 glyphs), magnified only by whole steps, so sizes are 12 / 24 / 36 and `13..=24` reads as 24. The `text` page's paragraph, page titles and button labels use 24 px; everything else uses 12 px, and a missing glyph draws □ (`MISSING`). `Style::font_size(Length)` picks the size: `Px` is exact, `Dp` is 5/4 px (the DPR of the 2.0" 320×240 glass at 200 dpi), and `Rem` is a hundredth of the root 12 px; weight, decorations and italics pack into one `u16`, `Style::text_flags`. Colours are ARGB32: `Style`/`RunStyle` hold a `ColorId` into a 16-slot palette interned per declaration, and `Canvas` blends coverage over RGB565; `Ui::span` allows 8 spans that recolour and redecorate a run without moving a line. `every_word_the_panel_prints_has_a_bitmap_glyph` pins every character of `Msg::ALL` × `Lang::ALL` to `Face::has`; a new string with a missing glyph goes back through `iot-tool font --merge <bdf> --chars <list>`.

A page may declare itself steady through `PageId::steady()`: `FrameSnapshot::steady` leaves the lamp at phase 0 of its declared colour without breathing; the panel backlight no longer follows it and takes only `Backlight`'s setting. The page's own scrolling still keeps the renderer `TimeDriven` through `animating()`. Today the steady set is `text` alone, and `only_the_reading_page_holds_the_light_still` pins that.

`Lighting` edits only screen lighting: `Glow { scope, breath }` lives in `DeviceState.glow` and projects to `FrameSnapshot.glow`; `GlowScope { Off, Page, Everywhere }` (default `Page`) sets the reach, and the effects `Effect { Steady, Breath, Cycle, Aurora, Candle, Pulse, Heartbeat, Lightning, Sparkle, Strobe, Police, Sos }` and their parameters come from the same `Glow.breath`, with screen glow sampled through `Breath::sample`. `Off` lays no glow, `Page` lays it only on `Lighting`, and `Everywhere` lays it on every page. `Backlight { pct }` (default 100) is independent of the glow, and `level() = pct` is the only source of the panel backlight; 0 is dark. The RGB lamp has its own independent `LightService` / `LightAction` and `DeviceState.lights`, entered through `PageId::Rgb`, editing mode, brightness, colour and effect per `SurfaceRole::Lamp` slot; `FrameSnapshot` carries both `surface_roles` and each slot's light record. The two paths share only the low-level sampling algorithms and effect vocabulary in `iot-core::light`; device state and control paths never cross-drive each other — `Glow` is not written into `lights` and a lamp action does not change `glow`. Each route's `Route` carries `Option<SurfaceRole>`, and `PageId::is_available(backed, roles)` checks both board capability and the actual `SurfaceRole` (`is_backed` checks wiring only), so the menu and button never offer an entry a board has no surface for. A build without `page-model` lands on `PageId::Headless`: a click changes the effect (the twelve, then off), a hold steps brightness (30/50/70/90/100%, then off; a dark lamp answers by lighting at the first stop), a double-click the colour and a triple-click raises brightness (multi-click is off by default and switched on at runtime with `SettingsIntent::SetClicks`), and a hold through the splash requests provisioning; it is not in `PageId::ALL` or the menu, and only binds the buttons and the lamp; a request for `Headless` when the page model exists falls back to `Input` (the C6 goes through real pages and the remote scene via `remote` → `page-model`). The screen and lamp boot on `Aurora`. `PageId::from_code` still knows its wire code for boot and the host walk.

### The render pipeline: declare once, lay out once, paint once

A page keeps no widget tree and computes no coordinates: when a page's tree is built, a declaration is left behind, which `Ui` lays out into integer rectangles and then draws. A hit test runs the same declaration through `Ui::headless` without a canvas.

| Layer | What it does | Vocabulary |
| --- | --- | --- |
| `ui::layout` | 1/64 px fixed-point layout; measurement runs top-down and each container passes its children the constraints its own box leaves; final edges round to pixels so neighbouring boxes share an edge | `BoxConstraints`, `Length` (px / dp / rem / %), `Style`, `Flow`, `Flex` (grow/shrink/basis), `Wrap` runs, `Stack` positioning, `Scroll` clipping, `Align`/`Justify`/`TextAlign` |
| `ui::declare` | the `Ui` declaration builder and the paint driver: `root` builds a tree, then it is laid out once, and text, boxes and each leaf's own painter are drawn | `Ui::{row, column, stack, wrap, scroll, text, span, custom, paint, headless, rects}` |
| `ui::paint` | each laid-out node's paint: a text run (recoloured and redecorated by its spans), a self-painted leaf's painter, its own paper and clip; a single non-wrapping run is drawn without the breaker | `NodeKind`, `RunStyle`, `draw_text` |
| `ui::typeset` | a subset of UAX #14 plus CLReq's prohibitions: no line starts on `。` or ends on `「`; measurement and drawing share one breaker, `…` truncates | `Paragraph { lines, count, truncated }`, `wrap`, `next_char` |
| `ui::font` | Fusion Pixel at 12 px, monospaced, GB2312 plus Big5 (15,466 glyphs), magnified only to 24 / 36 px. `Metrics` answers line height and advance per size; 6 px per ASCII cell and 12 px per Han glyph, 10 rows of ascent | `Face`, `Metrics` |
| `ui::panel` | the panel's measurements, derived from the face: 320×240, a 12-row footer, 13-row pitch, a 44 px touch target, the margins | `PANEL_COLUMNS`, `CONTENT_BOTTOM`, `LINE`, `ROW_PITCH`, `TOUCH_MIN` |
| `ui::canvas` | pixels, clipping and fill/stroke; ARGB32 src-over into RGB565 at coverage, the bitmap magnified by whole steps, a heavy mark merged with itself one column left and laid once; RGB565 packing and inversion as well | `Canvas::{fill_rect, stroke_rect, draw_char_at, draw_char_heavy_at, draw_text_at, push_clip}` |

Two rules hold a page still: a reading row is `Row::new(page::FIELD, (Text::new(label, page::RUN), Text::new(value, page::RUN)))` (84 px fixed with a 66 px right-aligned value slot, so a line keeps one width), and a column carries its width instead of `grow` — flex starts from content width, so a change of digit count redistributes the row and the whole block of text moves. A custom leaf is a `Paint` in a `stack`, pinned with `absolute().right/bottom` and declared after the text so it paints on top.

Custom leaves (a sweep, a dial, a network band) hand in their painter at the declaration site: `Ui::custom(style, painter)` keeps the closure in `Ui`'s side table, and `Ui::paint` calls it by node after layout. Neither a page's `root` nor its painter knows anything beyond the frame buffer; `Panel` knows one `Canvas` and which screen it belongs to. On a banded target `Canvas::band` maps only the current 24-row pixel slice, while a whole-frame target keeps the full-frame slice.

Layout is a pure function, but one frame asks a node for its size many times: flex measures then places, and a `grow` cascade asks again under other constraints. `Tree` therefore records `measured_at` (the four constraints after `enforce` packed into one `u64`) next to `measured`, returns the pair on a hit, and re-measures only when the constraints change (a height-only change counts); a fresh declaration carries `Node::default()`'s sentinel key, so last frame's size cannot pass for this one. The pixel layer is organised as "intersect once, write whole": a glyph reads its bitmap row by row and skips eight pixels for an empty byte, `fill_rect` intersects the clip once per row, a `Start` run that fits skips the breaker, and `Screen::fill` writes two pixels a store. Path only, never the picture — the whole-page golden hashes guard it.

A scroll frame does not repaint the page: the page answers `PageDescriptor::with_scroll` — only the offsets in `PageSnapshot.scroll`'s `ScrollFrame` may differ, every other field must match — and `AppPainter` keeps the previous snapshot, `memmove`s the pixels it already has up or down in place, and derives two `FrameDamage` sets (at most 7 rectangles each, including the status band). The **repaint set** holds only the strip that entered the viewport, the header reading and the thumb, and `Canvas` clips every mark to it; the **ship set** holds the whole scroll box with its header and thumb, and `St7789` sends those through `CASET`/`RASET` — GRAM cannot move its own pixels, so writing only the strip would leave the rest of the box frozen at the content it held when the drag started. A changed ground, a page switch and a camera frame fall back to the whole frame; the overlay only adds the bottom 320×12 status band to both sets instead of repainting every pixel; on any page a change in the status band itself (`footer_changed`, or the debug switch) also adds that band to the damage and triggers a repaint, even when the page has no repaint predicate of its own. `ScreenPainter::reset` makes the canvas forget the frame it cannot reuse. With a strip-buffered panel `AppPainter` does **no `scroll_blit`**: each band is repainted in full from the ground with `Source::Diff`, while `damage` still carries the `scroll_damage` ship set and decides what each band ships; whole-frame host/offscreen targets keep the `scroll_blit` path.

A frame the repaint floor turned away never comes again: the differ reports each change once, so `ScreenRenderer` also keeps the frame the glass actually holds (`shown`), compares against that, and paints the owed frame as soon as the floor allows; `owed()` keeps the loop `TimeDriven` instead of parking with a frame still undrawn.

`Services` holds the business services plus the page layer: under `page-model` every page field lives in `Pages`, alongside the device's own three things — `NavService` (the page stack), `LightService` (the lamp) and `SettingsService` (the panel language); off, `Pages` is empty and `Services::on_input` asks only `headless`. Physical panel presence is read only through `DeviceState::has_panel()` and no longer decides landing pages or paging. It exposes `on_input`/`apply`/`snapshot`/`enter`/`leave`; there is no per-page field accessor. A landed scan writes the list into the record first, then `LinkIntent::Scan` travels the same dispatch table so the Network page clamps its draft to the new list; there is no scan-specific hook. `Services::apply` is the one business dispatch table: one arm per `BusinessIntent` group: `Link` writes `NetworkState`, `Network` writes `NetworkView`, and the two records belong to `NetworkService`, which is why they share one arm; the other groups have one each; the match is exhaustive, so a new group does not compile. Adding a page means a `services/<page>/` directory, one field on `Pages`, one arm each in `get`/`get_mut` and the `descriptor(page)` match, and the page's own `on_input` and `descriptor` (plus `apply` when it claims intents); a missing arm does not compile, and `iot-tool/tests/page_table.rs` guards the template. Adding a service that is not a page means one field, its own `apply`, and a `Services::apply` arm that points at it.

`state/manager/write.rs` drives the lifecycle: after one business intent has landed its state, it compares `state.page()`, and on a change calls `leave(old)` then `enter(new)`; the boot `Splash` counts as an `enter`. The hooks do not depend on `has_panel()` — a page on a board with no panel but with the page model still hears them — but they touch only the page's own fields. The Network page puts its keyboard and confirmation box away in `on_leave` while keeping the picked row and the draft, so leaving and coming back does not reopen the keyboard.

`PageSnapshot` is the one view a page shows the outside world (`shared/snapshot/page.rs`; off, `shared/snapshot/mod.rs` supplies an empty unit struct so the render layer needs no cfg); the render layer takes it and never names `crate::services`, which is why `NetworkView` lives in `shared/model/network_view/` too. The shown page's scroll regions exist once: `Services::snapshot(page)` calls that page's `LocalPage::frame()` and writes the result into `PageSnapshot.scroll: ScrollFrame`, so no page record keeps its own `area`/`moving`; `ScrollPage`'s default uses `ScrollFrame::of(&Scroll<N>)`, and `text`/`list` supply a `frame()` that adds their own header/gutter and bar rule. A page may override the host's config through `LocalPage::scroll_bar()`; the scroll-bar demo uses it to switch `Off`/`Auto`/`On` at runtime, and `ScrollFrame::of_with` takes that override.

- `bench` is an entry/fixture, not a layer: `probe` is reached only by `bin/*-probe.rs` and `replay` only by `main.rs` through `bench::run` under the `panel-bench` feature (the host tests also compile `replay`); neither `lib` nor `runtime` knows `bench`, held by `the_bench_is_reached_only_by_its_own_entry` in `module_boundaries.rs`. The build-time flag `BENCH` and `build_credentials` live in `state::env`, so the network worker fetching a credential never points back at the harness
- `core` does not know `iot_app`

`main` is the product binary crate root (each `bin/*-probe.rs` is its own) and reaches `lib::run` /
`bench::run` and `runtime::feature::network` through `iot_app::`, so it is outside this graph; the
board bring-up lives in `main.rs`, and the chip family injects `second_core_peak` and the rest of
the capabilities into `Wiring`, and no `#[cfg(feature = "esp32*")]` appears inside the library.

### Three display modes and the multi-screen model

Putting the interface somewhere else is told apart by **who computes the display, what travels, and who owns state/layout/hit testing**. Three display modes remain: the existing WebUI renders from state and business commands, while the remote-screen runtime offers pixel mirror and shared scene channels sharing one `remote` runtime feature (S3 and host enable the full stack; the C6 enables only scene projection — snapshots/layout/hits via `page-model`, no `raster`/`panel`/`localpage`, no mirror; builds without `remote` are stubbed) while keeping separate pages, channels, sessions and protocols, never one `RemotePage` mode switch; see [Remote Screen Protocols and Multi-Screen Model](@/development/iot/remote.en.md):

| Mode | Feature / page / channel | Who computes the display | What travels |
| --- | --- | --- | --- |
| Existing WebUI (native UI) | existing `/ws`, `WebState`, `Service::apply` | browser-native console rendering from state and writing through business commands | semantic facts (page, link, lights, audio, playback, media, `describe`/`manifest`) |
| Pixel mirror | `remote` + `raster` / `RemoteMirrorPage` / `/ws/mirror` | device paints every pixel | JPEG keyframes and small-damage RAW RGB565 patches; browser only scales; not offered on the C6 without `raster` |
| Shared scene | `remote` / `RemoteScenePage` / `/ws/scene` | browser WASM runs the shared Rust UI framework and renderer; Canvas only presents final pixels | shared snapshot baseline/delta chunks and real image resources (RGB565/RGB888); the C6 computes only layout and hits, with zero pixel buffer |

The former semantic snapshot form (`RemoteSemanticPage` / `/ws/semantic` and generic semantic operations) was removed on 2026-12-28: there is no generic semantic control tree or generic remote UI action protocol, writes go through service/business intents only, and the Android native client is deferred. Existing WebUI pages, `WebState`, `/ws` frames and page state machines stay unchanged; remote channels never read private `WebState` fields or device-internal `PageDescriptor`/`PageSnapshot`. The device is the multi-screen authority via `Screen`/`Topology` (stable `screen_id`, with `topology_gen`/`viewport_gen`/`layout_gen`/`state_epoch` reserved in frames and input); v1 ships same-screen multi-view mirror and multiple virtual screens sharing page state, while independent per-screen page stacks, cross-virtual-screen span/wall, per-screen leases, automatic window placement and the Android client are reserved/deferred.

A WebUI's transport is an adapter: define the semantic API (resources and actions) once, then climb the cost ladder REST + JSON → long polling → SSE → WebSocket → BLE / NFC → ESP-NOW → MQTT, taking the first rung that meets the need. The console now sits on the WebSocket rung: existing WebUI state, actions, media and `describe`/`manifest` go over `/ws` and `/ws/video` (full first state, then shallow merges of `diff.d`, per-view `sub` field-name subscriptions), while remote channels use `/ws/mirror` and `/ws/scene`, authenticating the device key in the first `hello` with the same model as `/ws` (the key never appears in a URL) and with no HTTP ticket route any more. Same-origin REST remains only for the device's own pages and local Setup/KeyGate/Scan/Cert (`/api/v1/session`, `/key`, `/web`, `/scan`, `/cert`, `/action`), with no wildcard CORS and no Vite proxy workaround (the proxy only serves `web-sim`). BLE / NFC are provisioning and pairing channels (browser-side only in Chromium), ESP-NOW is a device-to-device link a browser never reaches, and MQTT suits upstream telemetry.

The implementation has four parts:

- **`core::web`** is the transport: `http` (request/response, `Accept-Encoding`, constant-time key comparison in `key.rs`), `wire` (bounded sinks), `json` (hand-written serialisation and a minimal object parser), `asset` (path lookup, gzip choice, `406`) and `WebConfig` (`http`/`https`/`redirect` bit encoding and `resolve` combination validation, all on by default, `HTTP_ONLY` for no-TLS builds). `provision` keeps only DNS, scan and the MAC text, and re-exports these words.
- **`app::web::route`** decides what a request is: `/` and unknown paths fall back to the SPA entry (hash routing), `/assets/*` looks up the resource table, `/api/v1/*` is the API (including setup-host + key `GET/POST /api/v1/web`), and `/favicon.ico` answers `204`; a build without the SPA (`WEB = None`) answers `503` on page paths, while a product build (`IOT_WEB_REQUIRED=1`) fails to compile when `dist/` is missing.
- **`runtime/feature/network/web.rs`** is the one serve loop: AP and a station differ in socket count and `setup`, and a station also allocates ports/TLS from `WebConfig` (at most two listeners; in redirect mode port 80 only runs the lightweight redirector and lets plaintext `/ca.der` through); `/ca.der` returns the CA DER directly and upgraded `/ws`/`/ws/video` go to a session; the station's serve future lives inside `link::hold` and is `Box::pin`-ed onto the heap.
- **`shared/snapshot/web/mod.rs`** folds page, link, lights, backlight, audio, playback and server into `WebState`, and `WebSystem` publishes it only on change; `STATE_BYTES = 1_920` bounds the document (worst case 1,826 B in the test), each HTTP request serialises into `SCRATCH_BYTES = STATE_BYTES` and a document that does not fit answers `503` rather than truncating, while the `/ws` control lane uses its computed `FRAME_HEAD + max(STATE_MSG_BYTES, MANIFEST_MSG_BYTES)` scratch for full states and diffs.

The device key is eight base32 characters persisted in `creds` (single version `VERSION = 1`, the same record holds the 1-byte `WebConfig` bits and the CA private key). Boot first reads the stored key; if the record has none (including the all-zero key record left by older firmware), it immediately generates one from the hardware RNG and writes it back to `creds`, logging `[WEB] first boot key stored for future boots` on success or warning and using it for this boot only when the write fails; an existing key is never overwritten by boot, and the serial line always prints `[WEB] device key …`. The setup page can still replace it via `POST /api/v1/key` with a chosen eight characters (A–Z / 2–7); ELF firmware updates keep the stored key, while writing a whole `merged.bin` at `0x0` clears `creds` and the next boot generates and stores a new key. On the setup AP `POST /api/v1/session` hands it out without a key, `POST /api/v1/key` replaces it (current key required) and `GET/POST /api/v1/web` read and write the web settings (key required too), while every LAN `/api` route except `hello` requires `X-Device-Key`; static files are never checked.

`IOT_WEB_ENCODING` chooses which static copy the firmware carries: `gzip` (the default, one compressed copy), `both` (for comparison) or `none`. With only gzip, a client that does not send `Accept-Encoding: gzip` gets `406` instead of an unusable page.

## Composition (three orthogonal axes)

Hardware (board feature) ⊥ module (module feature) ⊥ capability (`iot-core` trait). Modules only see capabilities; boards only provide them.

- **Composition point = bin board manifest**: capabilities injected by move, generic over capabilities, shared by boards with the same capability set; enabling a module that lacks a capability is a compile error, never silent.
- **Product tier = feature alias**: the tier fixes the module set, the board fixes the supported set, and the intersection is trimmed and checked at compile time.
- **Module configurability** = feature switch + const parameters.
- **Runtime-pluggable render layer**: `iot-app`'s allocation-free central `Differ` (diff closure callback; selections are computed per topic first, only the ones that moved are notified, and the snapshot is written once at the end) plus a heap `RenderSet` registry in the same crate (`embedded-alloc` heap: 512 KiB PSRAM on the S3, 184 KiB internal DRAM on the C6). Each renderer is registered beside its surface at start-up, and all live in the same render task; there is no cross-task bus. Each renderer declares only the `Topic`s it claims (`Surface(instance)` / `Frame` / `Demand`), so a lamp never touches the ~2 KB frame; `Appearance` borrows the frame and only the screen keeps a copy.
- **A steady page's light does not breathe**: `FrameSnapshot::steady` comes from `PageId::steady()` (above), so `LampRenderer` holds the declared colour at phase 0 and answers `Idle`; a page's own animation still drives `TimeDriven` through `animating()`

## The demand model (what / how often / how sensitive)

The current firmware is a **board bring-up validation**, not a product; the structure has to accommodate a later application promoting any component to a primary interaction or computation, and that path is allowed to run that component at its maximum capability.

A demand is three independent sentences, and they must be expressed separately:

| Dimension       | The question it answers    | Type                                                  | What it decides                                                            |
| --------------- | -------------------------- | ----------------------------------------------------- | -------------------------------------------------------------------------- |
| **Mode**        | Whether it produces at all | `Mode`: `Off` / `OnChange` / `Continuous`             | Whether polling happens, whether output is clocked                         |
| **Cadence**     | How often                  | `Claim::period_ms` (0 = the board's cadence)          | The floor on the poll period                                               |
| **Priority**    | Who is asking              | `Priority`: `Primary` / `Secondary` / `Background`    | Nothing on this board (below); it only names itself in logs                |

And "how to acquire" — the register set, the FIFO, the on-part engine, the transport — is the acquisition configuration (`MotionConfig` and its siblings), selected by the driver; a page never names it.

This separation is exactly why "low fidelity + high cost" is inexpressible: a page has no way to ask for a worse picture in order to save resources.

Fusing the two into a single ordinal "level" welds "what is wanted" and "how it is acquired" together. Stepping down then looks like both lowering fidelity and saving resources, when stepping down is not the same as spending less.

`Priority` moves no cadence on this board, and that is the hardware's doing.

Android's `max_report_latency` presumes events are sampled on schedule and only their report waits in a FIFO, so "sample often, report late" are two independent statements.

This board's IMU has no FIFO, so reporting late can only become sampling less often — which is what `period_ms` already says out loud.

A "priority to milliseconds" lookup therefore cannot land here: it would only scale `period_ms` by a coefficient and take a max.

Two shapes taken from Android's side, copied rather than reinvented:

- A sensor's `minDelay` must be 0 for on-change and −1 for one-shot. "How often" is not a question every reporting mode can answer.

  The motion device on this board is on-change in name only: it is continuous polling with the part's own No-Motion engine turning that into change events, so `MotionConfig::for_mode` maps both `Mode::OnChange` and `Mode::Continuous` to the same `PolledRegisters`.

  That is not merging two modes into one — what the consumer wants does differ in time (one wants changes, one wants a clock); the wiring that produces them is simply the same, and "how to acquire" is the part's answer rather than a field of the demand.

  `WakeDetector` is still in the configuration set, but there it is a rung the driver explicitly refuses on this silicon, not where `OnChange` lands. Other components need the reporting mode asked first.

- `power` is nearly always above the datasheet figure, and the assumption that several sensors together draw no more than the sum of each is an additivity claim. This board has no current meter, so it cannot be verified: the firmware therefore carries no power figure at all and reports only executor occupancy.

### Arbitration takes the maximum, not a priority

When several consumers declare the same component, the largest requirement wins; they do not each decide for themselves.

That is Android's sensor-stack rule ("If one application requests one sensor with a maximum reporting latency of 0, all applications will receive the events from this sensor in continuous mode"), and the shape ESP-IDF uses for PM locks.

Priority arbitration is complexity you only add for exceptional cases, so there is none.

### Reconfiguring must not lose data, and flush is separate

Android's hard constraint: "A sensor must be able to be reconfigured at any time using `batch()` without the loss of sensor data."

Applied here: `ACCEL_LSB_PER_G` and `GYRO_LSB_PER_DPS` are `const`, so any change to full-scale or ODR silently invalidates the core-side conversion — they have to become runtime values.

At the switch instant the pairing of a new scale with a stale sample must be discarded for that one sample, not converted.

Switching also needs a `flush()` to drain what has already accumulated, or what gets lost is valid data.

Dropping samples is acceptable under non-wake-up semantics (Android: "The non wake-up sensors need to overwrite their FIFOs when they're full till the AP wakes up"), but it must be bounded and reported, never silent.

### A demand is a third thing next to the existing phases

`AudioPhase` (`Idle`/`Recording`/`Stopped`) and `PlaybackPhase` (`Idle`/`Playing`) are UI semantics. `AudioPhase`'s doc says it decides "which envelope the panel draws".

They are neither a mode nor a cadence: the same mode can carry different UI semantics and the same UI semantics different modes. All three cross-reference each other in comments; none are merged.

## Changing and transporting demands

### Changing: reuse the existing intent path

`apply_intent` is the only public entry point for state changes (the input half is written to the record before it is translated) and still lands everything through `apply_business`; worker reports take `apply_scan`/`apply_capture` and the clock takes `tick_notice`, each carrying a payload too large for an intent. `apply_input` and `apply_business` are the two halves of the pipeline and stay crate-visible, so no outside caller can write a record without translating it; the only gesture-driven page change is `BusinessIntent::Navigation(NavigationIntent::NextPage)`, and `SplashOver` lands on the build's page when the splash ends.

A new scenario is a new `BusinessIntent` variant; switching cadence at runtime is another variant. `EffectiveDemand` is re-derived by `settle_demand()` right after `apply_business`. No new mechanism.

A capability that carries rules (multi-step transitions, invariants, edges across fields) gets its own module. `BusinessIntent` is grouped by the record it writes into `Navigation`/`Link`/`Network`/`Audio`/`Playback`/`Light`, and `Services::apply` is the only index over them; each owner matches its own group exhaustively, so a new variant is one arm in the module that owns it and a missed one is a compile error. Cross-domain actions (a sound, a lamp notice) come back as `Effects` for the facade to apply; owners never call into each other.

One chain, five words: `Event → Intent → Action → State → Hardware` — an `Event` is what the device heard (a finger, a button, a worker's report, a boot decision), an `Intent` is what it was told, an `Action` is what it decided to do (a record's own verb table; where a domain has one verb, the intent is that table), `State` is what it looks like now (RAM), and `Hardware` is its body (panel, lamp, radio, speaker, storage).

**Hardware is driven by State alone, State is changed by Action alone, Action is triggered by Intent alone, and Intent is raised by Event alone.**

`shared/model/`'s file layout is in the table above; one hard rule to add: domain files import explicitly and never use `use super::*` outside tests, because a prelude lets a new symbol cross a module boundary unseen. `DeviceManager` and gesture→intent dispatch live in `state/`, and `DeviceManager::apply_intent` is defined in `state/manager/write.rs`: it binds through `Services::on_input` for the current page and writes the record before translating.

Business state and page state sit apart, and **whoever writes a field owns it**: `NetworkState` holds only what the radio reported (`link` / `mac` / `aps` / `outage_announced`) and only `LinkIntent` writes it; `NetworkView` holds only what the page is in the middle of (the selected row, the draft, keys, the confirmation, the list's scroll position) and `NetworkService::apply` writes it in answer to the finger's `NetworkIntent` and to the landing `LinkIntent::Scan`; it is not a `DeviceState` field. The page reads `&NetworkState`; the link never reads or writes a page field, so neither "a worker's report lands in a page field" nor "a page edit changes what the radio said" can happen. The other domains keep a `view` sub-record (`AudioView`, `PlaybackView`, `TouchView`) with the same meaning: only what the page is in the middle of, read by notifications and rendering. The link's own shape is a value too: `LinkStatus.mode` is a `NetworkMode` (`Link` / `Browsing` / `Setup { host, cancellable }`) instead of four parallel booleans describing what the page is about.

Where a command comes from follows the same boundary: the page domain's `apply` returns `Option<NetworkCommand>` directly, and `Effects` carries only in-device sounds and notices — there is no outbox, and one path from an intent to the worker.

Which form a crossing takes follows the meaning — two forms per direction:

- **Reports**: those that can raise a command (`Link(Status)`, `Playback(Finished)`, `SplashOver`) ride the intent bus; a pure latch (a scan list, a capture window) is written straight from the system's `tick`.
- **Requests**: those that cannot be derived from state (a repeated `ScanNow`, "forget" rather than "forgotten", `SplashOver{setup}`) go out as a `Command`; those that can be derived from a state edge (mute, playback phase) are diffed in `tick`.

### Transport: coordinators and workers

`run_loop` is the **coordinator**: it only does non-blocking work, in four steps per frame — take intents, let each system take one step, present, wait for the next frame. Anything that waits on a driver, an I2C bus or a network stack belongs to a **worker**:

| Worker                 | Owns                                | Executor                                   | Handle |
| ---------------------- | ----------------------------------- | ------------------------------------------ | -------- |
| Render layer / camera  | surface, camera                     | cooperative                                | `Render` / `FrameSnapshot` |
| `input_task`           | input devices and audio capture     | cooperative (S3: the second core)          | `Input { to, from }` |
| `control_loop`         | codec, DMA                          | cooperative (S3: the second core)          | `Speaker { to }` (completion returns on the intent bus) |
| `network::serve`           | stack, link, AP services            | cooperative (a task on core 0)             | `Network { commands, page, scan }` |
| `feed_task`            | the microphone clock                | **Priority2 interrupt, separate executor** | ⚠️ **deliberately dependency-free; none may be added** |
| `panel_service`        | the panel bus (frame transfers)     | **the second APP core**                    | no handle: `Screen` holds only the channel (`Panel::write`) |

`panel_service` and the driver half (`input_task`, `control_loop`) run on the second core: a frame transfer is a blocking DMA call, and the capture fold busy-waits 7 ms out of every 20, so each would hold its executor in one piece. The coordinator posts the finished frame as a ticket and parks for the answer; the driver half goes over as one bundle into the `IoPlacement::Elsewhere` slot, where `run_io_from` picks it up. That path exists only when a second executor was actually started — a single-core C6, or an S3 with no panel, gets `IoPlacement::Inline` and the very same task runs on the coordinator's executor, which is why the placement is decided in `start_executors`: that is the only place that knows about the second core. `esp_rtos::start_second_core` takes `FROM_CPU_INTR1` by signature, which is why `feed_task` uses `FROM_CPU_INTR2`.

**The codec does not move to the second core.** The Opus encode chain needs ~20 KiB of stack, while a second-core thread gets an 8 KiB static stack and internal memory refuses more (`ThreadSpawner::try_new` returns `None`, and `.stack` is capped by esp-hal's 57,344 B main-stack floor), so `VoiceSystem` is a coordinator system and shares core 0 with the paint and the camera encode; the cost and the readings are in `records/iot/playback.md`.

**A worker is started by the composition point that owns its drivers.** The driver half is spawned by `run` through `Wiring.spawner` (`IoPlacement::Inline`) or handed to the second core (`Elsewhere`). The network worker's driver types are only known to the entry point, so the entry point takes the station and store off the board and builds `Wifi::Worker(NetworkWorker)` right there — a closure that takes only a `Spawner`; `run` runs it before `run_loop`, knowing neither what the radio is nor any worker list. Adding a worker is still one closure at the composition point, not another shape handed to `run`. `main` therefore joins no worker at all, and `run_loop` is the only future it awaits. `feed_task` and `panel_service` stay with `start_executors` — that is the only place that knows the interrupt executor and the second core. `network::serve` is spawned with the local `Spawner`, so its future need not be `Send`: it stays on core 0's executor, and the only thing that crosses a core is the `Io` bundle.

Each system holds the handle for its own boundary, and the composition root hands it over at `register`: one worker, one system, so a second protocol adds a file and one `register` line rather than a field on a shared struct. Directions are named by role (`to` for the worker, `from` for the coordinator); the peer's name stays in the peer struct. A parked frame waits on three ready lines (the intent ring, the capture window, the scan list), so whoever publishes wakes the loop and the loop names no worker.

**Handles flow down from the entry; nothing reaches back up a module path.** The composition root holds one `static RUNTIME: Runtime` (`runtime/mod.rs`) with every piece of storage more than one layer needs: intent ring, capture window, the network and playback queues, the feed wake and `Readiness`. What travels down is always a specific handle or one coherent companion value — never the whole `Runtime`: `Io` is the bundle the driver half carries across cores, and the network worker gets `NetCtx { bus, network, readiness, heap_free }` (only the composition point knows the readiness flag and the heap reading). The intent ring counts what it refused (`IntentBus::dropped_count()`), so that number has no second handle. A signature is therefore its own list of inputs, and a test can build its own instead of competing for a global singleton.

A companion value is produced only at a boundary: the composition root (`Wiring`, `NetCtx`), the board layer (`ScreenContext`), the start of a task or session (`BootFacts`). The coordinator, the renderers, the pages and the state never assemble one on the spot — that is the shape of the deleted `Frame`. The criterion and its two fences are in "When a companion value is legal" in `records/iot/widgets.md`.

`Playback`, `Network` and `CaptureWindow` own their channels (`const fn new()`), rather than being "a static channel plus a handle pointing at it": a cross-core lock appears only where it is genuinely needed, so `LinkWatch`'s last report and unsent MAC live on the task's own stack in a plain `Cell`.

The shape follows the semantics, not convenience:

- **Commands** use an `Inbox` (`Network.commands`): one arrival queue per worker. A publisher that cannot wait uses `publish`, which gives up the oldest entry when the queue is full — the coordinator is the only one that may go this way. A publisher that must not lose its message uses `send().await`, which waits for room (the phone's `Join` does, because it parks on its own page right after asking). The depth is one frame's largest command burst (8 intents), so the normal path loses nothing; an entry gives way only when the worker is more than a frame behind.
- **Retained values** use `PageWatch`/`Retained` (`Network.page`, the list inside `Scan`): a write replaces the old value and reading does not consume it, so the panel and the phone's page read the same copy. The splash's verdict is not a retained value but a **one-shot command**: it travels as `NetworkCommand::SplashOver { setup }` on the same queue as the panel's other requests, so the worker never asks how far the page has got.
- **The newest window** uses `Input.from`: a 1.7 KB capture sample only has a newest copy worth keeping, so it overwrites instead of queueing.

On the input side, each tick drains every event the source produced that round (`PollEntry::poll_all` → `EventAggregator::drain`) and posts at most `EVENT_BATCH = 5` per tick: two fingers moving in one sample produce two `Drag`s, and letting only one through would leave the other finger a frame behind forever. Discrete intents (`Press`/`Tap`/`Swipe`/`LongPress`) still take `send().await` and wait for a slot; `Drag`/`Touch` may be refused and the next sample replaces them.

The `NetworkCommand` vocabulary stays in `app/src/shared/model/network.rs`; the handle only carries it. `DeviceManager::apply_intent()` (defined in `state/manager/write.rs`) returns the command as a `Command`, `Schedule::process_intents` looks it up by `Command::type_id()` in the registry and hands it to the one system that declared `System::takes`, and `NetworkSystem` takes `Command::Network` and publishes it — no variant-by-variant translation, and no outbox in the state. A full queue gives up its oldest entry, so the coordinator never stops a frame for a command. Setup commands carry the `SetupHost` they were issued on so the worker can drop a previous session's leftovers.

**Per-frame logic is split by boundary.** One `System` per file under `coordinator/systems/`; it holds the worker handle for its own boundary and what must survive a frame (the last playback state, the last page, the governor), while `tick` hands it the shared state and the clock. Systems never call each other. Up to two shared collaborators travel as explicit parameters; a third, or a set that cannot be named at compile time, is the point to collect them into a `Context`. The bus is held by the loop and handed to `process_intents` explicitly each frame. Adding a feature is one file plus one `Schedule::register` at the composition root, where the handle is handed over; the registration order is the execution order, and reordering it is a behaviour change. The intent side goes through `System` too: after each intent is applied, the `Command` the model left behind is looked up in the registry by type and handed to the system that declared `System::takes`; two commands in one frame do not collapse, and a command nobody took is logged as an error under `[COORD]` in release too (debug builds have an assertion as well).

**The render layer costs nothing**: `FrameSnapshot` in `app/src/shared/snapshot/mod.rs` is already "one snapshot fusing every subsystem's state", carrying `page` / `motion` / `audio` / `playback`; the screen renderer reads it through the painter seam.

The camera's chain runs end to end today:

```
DeviceState.page → frame_snapshot() → Appearance::Frame
  → Differ::diff → ScreenRenderer::on_appearance
  → surface.release_camera()
```

So `Demand` only has to grow on the same snapshot, and the display and camera parts add nothing.

**A demand is shared state, not a message.** A demand is idempotent aggregate state rather than an event, and only the latest value means anything.

Carrying one on a channel would need a one-deep queue, change detection on the writer, and a retry for a refused send — three mechanisms that exist only because a channel cannot hold a value.

The shared slot's shape follows from that constraint: embassy-sync's blocking mutex is shared-read-only (the closure `RawMutex::lock(f)` takes gets no `&mut`), so a `RefCell` sits inside the slot.

`Intent` is the opposite case — an event — so those still travel on a bus.

The capture window is a third shape: a **window**, not an event (only the newest one means anything), and not shared state either (nobody writes a common slot — the board hands over the frame the driver just folded, during its own poll). It therefore rides a single-slot channel: `HasAudio::take_audio(&'static dyn CaptureSink)` gives the board the destination, `input_task`'s poll publishes into it, and `run_loop` takes from it after the intents.

The second reason is width: every slot of a `Channel<T, N>` is allocated at `size_of::<T>()`, so the slot width is set by the widest event variant — a capture event carrying an envelope (1.76 KB) would price the eight-slot intent ring (`Runtime.bus`) at 14,184 B of internal DRAM for the one frame the panel reads. Without that variant the ring is 896 B and the window itself 1,824 B (recorded in the [Wi-Fi record](@/records/iot/wifi.md)).

The ordering falls out of it: `input_task` polls in wiring order with the capture last, so a tap on the record control in the same tick latches the frame the previous pass drew.

The handle is built at the composition point and injected, reusing the shape of `playback::share()`. That honours the convention in `input.rs`: the handle is passed in, and no consumer reaches a global by name.

### feed_task is a clock claimant, not a demand consumer

This is the easiest thing to get backwards.

The microphone's BCLK and WS are produced by the I2S TX unit and the RX slaves to them (the board module builds the RX without BCLK/WS). The feed's existence is what supplies the microphone's clock — silence is a voice too, and the ring is always kept fed.

So `feed_task` holds a clock claim it never releases, and demands do not flow to it.

Demands decide only the cadence of folding on the capture side, and that folding happens in `input_task`. The microphone's clock is therefore always present and the clock topology does not have to be touched.

Cost and coupling: the ring is `BYTES_PER_POLL * 3` (about 60 ms), so going about 60 ms without a drain starts dropping samples.

What matters more is that not draining does not only drop samples: once the ring is full the I2S engine halts on its own. So a rarer poll is not a staler reading but a stopped clock.

Measured with capture batched to 30 s, the ring filled inside 60 ms, `capture ring 10842 B deep` fired, and over 90 s `CaptureWatchdog` brought the chain back exactly once, at second 91.

So this repository's answer is that the capture path accepts no poll slower than the board's cadence: `Es7210Rx::accepts_slower_poll()` answers `false`.

`CaptureWatchdog` detecting stalls by "was there progress" is therefore not a problem — it never gets to see a deliberate long interval, because there is no such interval.

### Timing

`run_loop` writes the slot → `input_task` reads it on the next `INPUT_BASE_MS` tick. "Scene change → demand in force" is one tick plus however long `run_loop` is held.

#### The ceiling is the longest single hold, not a percentage

The utilisation bounds in Liu & Layland, CFS and RT groups all constrain the share of time a preemptive scheduler spends running tasks.

A cooperative executor is not in that model. It is fair per poll and starves nothing by volume. What it cannot do is preempt.

One non-yielding poll holds the executor for its whole worst case. So what has to be bounded is the single hold.

The object being bounded is the whole tick, not the largest contributor within it. Every source runs inside one non-awaiting loop, and the panel write is not in that loop at all.

Measured (S3, 8 windows of 5 s) a single tick runs 17–25 ms. `MAX_SINGLE_HOLD_MS = 30`, one poll period of margin above the measured bound. `[INPUT]` prints `worst single hold N ms (bound 30 ms)` every window, so a breach is visible without anyone comparing figures.

These 17–25 ms figures were measured at **80 MHz**. The product S3 now boots at 240 MHz through `chip_init_for_product()` (`chip_init_at(CpuClock::_240MHz)`); `chip_init()` remains the 80 MHz probe entry. This tick measurement has not been re-run at 240 MHz, so the numbers above are still 80 MHz figures and only get shorter there. For the 240 MHz evidence and its cost, see [Changing the CPU clock at runtime](@/records/iot/clock.en.md).

The total is not the risk: Input spends 94.8% and behaves. A single 25 ms block is. Playback feeding runs on its own higher-priority executor, driven by DMA, so such a block cannot reach it.

#### Two configurations are refused by implementation

They answer `UnsupportedConfig` rather than a plausible byte:

| Configuration  | What is missing                                                                                                                                                                                                                                                                             |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `WakeDetector` | The accelerometer alone changes both CTRL7's power-mode fields and which of the part's two ODR tables applies. The datasheet publishes both tables' frequencies but not the index each uses, and the engine windows convert by that index, so a guessed index is wrong by exactly that much |
| `Fifo`         | The FIFO registers start at `0x0B`, overlapping the addresses this driver writes motion calibration through — which is why the CTRL9 command protocol exists at all, so this is a sequencing problem rather than a register write                                                           |

Each is reachable by "opening the register table and adding one encoding". `Off` is not a configuration but a mode, met by the consumer not polling.

The driver's wiring and register-level detail is in [motion.md](@/development/iot/motion.en.md).

#### The configurator, arbitration and wiring

The configurator is the one translation between a mode and a register.

`Configurator::configuration_for` turns a demand into what each part must be left in; the mapping lives in core as `MotionConfig::for_mode`, and the part's capabilities are handed to `Configurator::new` by the board at the composition point.

The split is firm: which mode needs which configuration is the product's to say, what this silicon offers is the board's.

A refusal is part of the return type. A configuration that cannot be entered comes back as `Unreachable { key, mode, config }` — all three named, so the caller has no "quietly downgrade" option.

A refusal is written into the demand: the device it names leaves the demand the device is held to (`EffectiveDemand::without`), so nothing downstream reads a claim the part cannot keep.

`Off` is not in that set — it is met by not collecting and answers `None` rather than `Err`. The interaction path in a demand is never affected.

The diagram has `Logic` calling `Render` and `Configurator` separately.

But the parts live in `input_task`, which `run_loop` cannot reach, so the configurator sits with the parts too: it needs the board's declared capabilities to resolve a mode, and a refusal should be reported against the part that actually refused.

The configurator is realised alongside the demand, and `[DEMAND]` reports the resulting schedule.

The demand is keyed by device, not by enumerated fields. `EffectiveDemand` is a `BTreeMap<DemandKey, Claim>` where the key is a device type plus which of them is meant, so `claim` and `Override::apply` are all lookups and adding a sensor changes no line of the demand machinery.

Two devices of one kind can be demanded apart (`DemandKey::instance(Audio, 0)` and `…, 1`).

The device list is the board's. `PageId::demand(&self, keys)` walks the devices the board declares and calls `claim_for` per key. That match is exhaustive, so a page cannot forget a device and inherit a demand nobody chose.

A device the board did not declare is absent from the demand and reads as `Off`, so four boolean gates are no longer needed on top.

The demand state is held, not re-derived. `DeviceManager` keeps an `EffectiveDemand` beside the page it came from, together in `DemandPolicy`. The one place it is derived is `DemandPolicy::settle` (called from `apply_business` through `settle_demand()`): the page is the whole key — `keys` and `overrides` never change after boot — so an unchanged page means no recompute.

Downstream reads that proposal as it stands. When the input worker meets a part it cannot put into the asked-for configuration it logs the refusal and leaves that part where it was; the proposal is not written back. No part in the tree reaches that path today: `MotionConfig::for_mode` only returns `PolledRegisters`, and every wired motion driver supports it.

Arbitration: `resolve_speed` takes the highest requirement among collecting devices; a test holds it to being per device rather than one constant for the whole map.

Wiring:

| Consumer      | How it gets the demand                                                                                                                                                                                                                |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `input_task`  | the shared demand, borrowed once inside a critical section each tick, scheduling by `PollEntry.key()` (the cadence also asking the driver `accepts_slower_poll`)                                                                      |
| `run_loop` | the writer; the page is the product's declaration, so it is written here rather than each consumer deriving its own                                                                                                                   |
| camera        | `Appearance::Frame` (an existing channel), gated on "the demand no longer asks for frames" rather than on "the page changed"                                                                                                            |
| `feed_task`   | deliberately not fed. Its existence supplies the microphone clock, so it is the source of the audio path's clock rather than a consumer of its demand |

Cadence only ever moves outward: the board's cadence is the floor the debounce windows are measured against, and a demand has no standing to shorten it. The floor and the cadence in force are two fields (`board_cadence_ms` and `cadence_ms`) because merging them means a single stretch can never be given back.

Some sources may not even move outward: `accepts_slower_poll()` defaults to `true` and `Es7210Rx` answers `false`. The capture ring is drained only by `sample()`, so batching to 30 s fills the ring and the I2S engine halts. The judgement belongs to the driver rather than to core guessing which peripherals need it.

The codec half of the audio device's `Off` is still not wired: the consumer half is (`set_collecting` parks the I2S chain), but ES7210's register-level analogue power-down bit is not in the code.

The board has no pin-level microphone power control, and shutting only the ADC does not reduce folding cost (the DMA runs either way, and folding zeros costs what folding data costs). That would build exactly the "low fidelity at high cost" quadrant this section exists to avoid.

#### What the probe reports, and what it cannot

`aec-probe` is the only probe that wires no peripheral: echo cancellation is arithmetic on two streams, and a bring-up would only add noise to the measurement. What it reports is that the CPU cost depends on the tap count and the clock and on nothing else, which is what makes it safe to reserve time for it in the budget before wiring it in. It reports the first, mean and worst tick, the share of 20 ms, and the delay search, the filter and the meters timed separately — they differ in cost and, more to the point, in what they trade: the delay search is one constant against accuracy, and a tap is accuracy against both of the others.

Its ticks run back to back rather than on the 20 ms schedule, so what it reads is a **floor** and not the loaded figure. The room buffer is on the heap: a 10 KB local would sit in the main task's stack, which is the shared resource this document accounts for.

`echo-probe` is its exact counterpart: **the only AEC probe that touches a peripheral**, because it answers the one thing `aec-probe` structurally cannot — whether the wiring is right. The speaker plays, the microphone listens, the canceller is fed both, and it drives the product's own feed and capture poll. It reports ERLE, delay, the loudest tap, pair count, reference log depth and worst hold.

**Those figures have to be read together**: ERLE is flatly zero when the pair count is (a log that does not move is not measured), and it can look healthy while the reference log has lapped. Both print the same zero. `EchoReport` binds them together so a caller cannot read them apart.

It also reports something `aec-probe` cannot: **where the delay is locked**. The delay search on this board used to jump across a 64-sample window (`None → 16 → 50 → 6`), dragging the filter's window with it every 256 ms, so none of its 64 taps ever converged on one room. With the lock in place, delay moved exactly once across two measurements. As for how much actually gets cancelled, neither probe has produced a number on hardware yet — see the [echo cancellation record](@/records/iot/aec.en.md).

#### How the cancellation layer is wired

`Canceller` is two samples in and one out, and making those two samples be _about the same instant_ is not its problem. Two DMA transfers share one clock, each drained at its own cadence, and the reference is held back by a transmit ring's runway. So the pairing is its own layer:

| Type           | Lives in | What it is                                                                                                                                                       |
| -------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ReferenceLog` | core     | holds reference samples against the play cursor rather than the write pointer, and reports lapping — a pair read has to be a segment that has actually been sent |
| `Decimator`    | core     | carries a **phase** that each side reports for the other to match, rather than both guessing                                                                     |
| `EchoStage`    | core     | the pairing and cancellation of capture against reference, producing `EchoOutcome`                                                                               |

The phase is the one thing in here that can be wrong by one tap in silence: both sides take 0 today because the transmit arms before the capture, and **a board that arms the microphone first has to report the offset to both sides**. The delay search covers the difference; it is not automatic.

`demand-probe` walks the motion device's (configuration × cadence) grid, settling each cell before measuring it, and reports three numbers: **bus transactions per second** from the driver's own counter, the **executor occupancy** as the wall-clock share of the window spent polling, and the **number of polls measured**.

The third number is what lets the first two check each other rather than only be believed.

**It cannot report current** — that needs a meter across the board, and a datasheet figure for a part on someone else's board is not a measurement of this one, so the firmware reports no current figure at all.

**Cells the driver has no register encoding for print as "unreachable" rather than being skipped**, so the log is as loud about what was not measured as about what was.

Two companions: `SUPPORTED_CONFIGS` lists only what the driver can leave the chip in (a test holds it to `config_for`), and `Board::new_motion_only()` provides an isolated bring-up, because something measured while another device is running is evidence about the wrong thing.

The per-device figures and their individual basis labels are in the [implementation records](@/records/iot/_index.en.md).

#### Executor occupancy figures cannot be summed

One cooperative executor gives its time to whichever task is awake: batching motion to 30 s drops the input side from 49.5% to 35.5% while the panel side simultaneously rises from 45.3% to 58.5%.

The panel row is a residual, not an increment. Adding it to a polled device's row counts the same microseconds twice, and the sum comes out over 100% of a core.

Likewise, a number measured with the device running alone on the board (the probe) and a number measured by differencing two whole-device builds are not the same unit. Added together they give a lower bound rather than a total — the three devices measured in isolation sum to 43.2% against a measured 51.0% for the same build.

Take the more expensive side: a device's cost rises with what runs beside it, and the cheap reading is the first to stop being true.

This yields one rule for measurement: to ask what throttling does to the worst block, the measurement must change the cadence and not the mode. Changing both leaves open that what was saved came from switching off a whole device rather than from throttling.

## Pages: a route table plus a navigation stack

`app/src/shared/route/mod.rs` holds one route table: the `PageId` enum is the destination, one `static <PAGE>: Route` per destination (path, needs, claim, whether it is bootable, lifetime), and `route()` is an exhaustive `match` — **a new variant with no route does not compile**. `ALL` is the whole order (the wire code is its index) and the button walks it too: from here it takes the first page the board backs that is not a transient, and wraps at the end, so "listed" and "reachable by the button" cannot drift into two lists. The page's own answers live in one other place, and only one: the `Services::apply` business table and one `descriptor(page)` map in `app/src/services/localpage.rs` (draw call, ground, frames, repaint pace), with business on `Service` and local gesture/view/picture/lifecycle on `LocalPage`. `crates/tool/tests/page_table.rs` guards a page missing from `ALL`, and each page's type, dispatcher arm and view module under `app/src/services/<path>` (the matches are checked exhaustively by the compiler).

`Navigator` in `app/src/shared/route/nav.rs` is the only source of the panel's position: a fixed-capacity stack (`MAX_DEPTH`) read through `current`/`root`/`entries`, with `go` replacing the top in place (the button's cycle is a tab, not a growing history), `push` placing a transient over the current page, and `pop` dropping the top while the root always survives. `DeviceState::page()` is `nav.current()`, so there is exactly one writable place for "the current page". At boot the root is `Boot::boot_page` after the capability clamp, with `Services::PAGES` false clamping it to `PageId::Headless` first and true falling back only by board capability (a missing physical panel no longer forces `Headless`), and the splash is pushed over it; `SplashOver` pops, and `go(Network)` follows if the hold asked for setup. `next_page` walks from just after this page, takes the first page the board's capabilities back, and wraps at the end; a transient has no place in the order and stays until its `timeout_ms` runs out (the `input.rs` timer reads that route property directly).

The capability test is one column of each route (`Route::needs`, with `is_backed` only looking it up), and every column asks the same `Backed` record: motion, audio, playback, camera and the link are five wiring facts written once into the `backed` field of `Boot` at the composition point. The first four come from the board's `take_*` calls; the link comes from the entry point, because the station only starts once the scheduler is up — by the time `run` has the board, the radio has already been taken. So the entry point hands over a `Wifi` (`Absent` / `Unattended` / `Worker`), and `run` folds it into that `bool` with `wifi.wired()`: **a wiring fact given as an argument**, not something `run` turns round and asks the board about. Surfaces work the same way: every `WiredSurface` handed out by `HasSurface::take_surfaces()` carries its own role (`Pages` or `Lamp`), and the entry point passes them to `run` alongside `clock`/`feed`/`wifi`; `render::wire` builds the renderers and drops the `surface_roles` table in the same pass — no surface is ever asked back whether it draws pages, an empty slot never appears as a handle, and a renderer outnumbering the slots trips one assertion in that pass.

This rule exists because of a defect it fixed.

`next_page` was 18 hand-written jumps, and `Camera`'s leaving branch returned "a page the board can back" (`Attitude`) rather than the start, so `Input` was skipped for good: a full turn with every capability measured as `[Attitude, Attitude, Audio, Speaker, Camera]`, `Input` gone and `Attitude` twice.

Written as pairs, a cycle drops the page that closes it; a single list walked with a wrap cannot.

A test in `iot-app` walks capability combinations × start pages to hold that (`every_page_the_board_can_back_is_shown_on_the_way_round`) — restoring the old `Camera → Attitude` makes it fail and print the string above.

### A missing page means no wiring; a broken part keeps its page

`Backed` answers **whether the board soldered the part down**, decided once at the composition point and never changing at runtime: the S3's `take_*` calls always hand out a speaker, microphone and camera driver object (even when the probe failed), while the C6 has no such product path and hands out none. So a page disappearing has exactly one meaning: this board does not wire that part.

Whether the part answers is a separate, **runtime** fact: `Health::Down(reason)` for playback and capture, and `FrameSource::fault()` for the camera, land on the page as `NO OUT` / `NO IN` / `NO CAM` plus one line of reason. The page stays; its fingerprint and counters simply stop moving.

Recovery happens **where the part is used**, not in a boot loop: the speaker's `ensure_started()` runs on the first tap (tries both addresses and remembers the one that answers), the microphone retries at most once a second while polling and discards stale samples, and the camera retries `receive` and the sensor's bring-up every 5 s while its page is open. Retries are bounded and spaced out; a failure only writes the reason into health, never blocks the panel, and never resets the board.

## Logging

Only the `log` facade (`log::info!` etc.); the output channel is initialized by the family crate `iot-chip-esp` (esp uses `esp_println::logger`); business code must not use `println!` / `esp_println::println!`.

A log line can only be believed if it reports the configuration actually in force, not the one that was asked for.

`[DISPLAY]`'s `asked` used to report the page's own demand rather than the one in force after the override, because the snapshot took the demand from state while the override sits on the manager.

A log reporting a configuration nothing is running is worse than no log.

## Adding a board

1. Add the board module to `bsp-esp/` (Board + HasXxx traits) with feature gating. For a chip the board selects, first build the real component under `components/` (reuse an existing one, and give each new component its own feature); the board feature aggregates the component list, and the board module only assembles them.
2. Export the board's `SETUP_HOST` from the board module (and `HEAP_BYTES` where the part's memory differs); `app/src/main.rs` reads both, and the feed's arm is already there per part.
3. Forward the app feature `iot-bsp-esp/<board>`.
4. Add the board to the `platforms` default JSON in `reusable-iot-build.yml` and the `platforms` input of `iot-dev-release.yml`. Xtensa boards need `use-xtensa-toolchain: true` and go through the `build-s3` task: the espup native `esp` 1.100.0.0 toolchain on CI/release, with a same-version Docker image locally on macOS Intel
5. Verify: `cargo build -p iot-app --bin vanling --target riscv32imac-unknown-none-elf --no-default-features --features <board>`

## Adding a chip family

The esp family is fixed as `iot-chip-esp`/`iot-bsp-esp`; adding a non-esp family:

1. Add the `iot-chip-<family>`/`iot-bsp-<family>` crates.
2. Gate that family's entry dependencies behind the app family-alias feature; add the family's board bring-up arm in `app/src/main.rs` (each arm under its own `#[cfg(feature)]`).
3. Toolchain target + `rust-toolchain.toml` + `platforms` in `reusable-iot-build.yml` (`target`/`use-xtensa-toolchain`) and the `platforms` input of `iot-dev-release.yml`.
4. Switch `moon`/`lefthook` `--workspace --target` to the firmware scope; the toolchain target flows into moon tasks via `CARGO_ESP_TARGET` (set in `.envrc`/CI env and workflow inputs; tasks take `- '$CARGO_ESP_TARGET'` in `inputs` to keep cross-chip build caches isolated).
