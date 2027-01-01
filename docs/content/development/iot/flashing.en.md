+++
title = "Firmware Installation"
weight = 30
[extra]
source_file_hash = "fd5e39b8e3cf78e426158b0bc76c6d2e1236e5c1"
translated_at = "2027-01-01T09:34:01Z"
+++

# Firmware Installation

This page explains how to install vanling firmware onto a development board. A [browser one-click installer](../../../../flasher/index.html) is also available.

## Prerequisites

- A supported dev board (esp32c6: `esp32c6-devkitc-1`; esp32s3: `lckfb-szpi-esp32s3`)
- A firmware artifact. Release artifacts (incl. `merged.bin`) come from the CD release (`tag vanling-iot@x.y.z`); for local builds:
  ```sh
  # under apps/iot
  moon run build
  espflash save-image --chip esp32c6 --merge \
    --flash-size 8mb --flash-mode dio --flash-freq 40mhz \
    target/riscv32imac-unknown-none-elf/debug/vanling \
    vanling-merged.bin
  ```
  > **8mb is the measured value** (`espflash board-info`; the part really is 8 MB). The `4mb` written here before did not match the board.
  > Measured for both boards: **C6 = 8 MB**, **S3 = 16 MB** (the `Flash size` line of `espflash board-info`).

## What is on the bench, and what each board is for

Do not assume there is no hardware — two boards stay plugged in. **Port names change on every replug and cannot be used as identifiers.**

| Board | Repository feature | Role |
|---|---|---|
| LCKFB Shizhan ESP32-S3 | `lckfb-szpi-esp32s3` | **Product target**: 320×240 panel, FT6336 touch, two mics and a speaker, QMI8658, PCA9557, GC2145 camera |
| ESP32-C6-DevKitC-1 | `esp32c6-devkitc-1` | **Smoke/emulation target**: a WS2812 and the boot key, nothing else. `UnwiredSpeaker`, the panel and the Audio page are all `None`, so **the product path does not exist on it**; the two are not interchangeable |

Measured hardware facts (conclusions and reproduction in the [development records](@/records/iot/_index.md)):

- **The camera is a GC2145, not the GC0308 the LCKFB wiki names** (`sensor id 0x2145`, read window 1616×1208 @5:5)
- **AEC's delay locks; the amount cancelled still has no reading**: the delay search moved exactly once across two measurements, while the firmware's ERLE meter has never returned a non-zero number on hardware — the one 12.3 dB came from an offline dump that has since been deleted and cannot be reproduced

## With two boards plugged in

`espflash` picks a port on its own and **can pick the wrong one** (`--chip esp32c6` against the S3 fails outright). Identify, then flash — what identifies is the `Chip` line of `board-info`:

```sh
espflash board-info --port /dev/cu.usbmodem14401   # Chip: esp32c6 → C6
espflash board-info --port /dev/cu.usbmodem1422301 # Chip: esp32s3 → S3

IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-echo-s3
```

With `IOT_PORT` unset the tasks behave as they did before (`espflash` chooses), but it must be set while both boards are attached.

## Local artifact generation

The artifact pipeline runs equivalently on GitHub Actions (`reusable-iot-build.yml`) and locally, so a failed Action can be substituted by generating artifacts locally and uploading them to the release. One-command generation (under `apps/iot`):

```sh
moon run iot:image           # all boards: ELF + merged.bin
moon run iot:image-c6        # esp32c6-devkitc-1 only
moon run iot:image-s3        # lckfb-szpi-esp32s3 only
```

> s3 builds dispatch via `scripts/iot-xtensa.sh`: a fully installed espup `esp` 1.100.0.0 toolchain (CI/release) compiles natively; otherwise the local `vanling/xtensa:esp32s3_1.100.0.0` image is used, built once by `moon run iot:xtensa-image` (10–20 min, then reused). Both use the same toolchain version, so artifacts are byte-identical. Intel Macs have no `x86_64-apple-darwin` asset at 1.100.0.0, so `espup install` can only 404 there; the devShell skips it.
>
> 1.99.0.0 does not work yet: `check` passes, but linking fails in `__pre_init` with `dangerous relocation: l32r` (reproduced with GCC 15.2 and 16.2); esp-hal 1.2.2 / xtensa-lx-rt 0.23.0 have not caught up with that codegen change.

> Dependency cache: container builds resolve `-Z build-std` against the esp toolchain's own `library/Cargo.lock` (e.g. memchr 2.7.6, which differs from the project `Cargo.lock`). When the offline cache is incomplete, the first build boots online once automatically (see `bootstrapping once online`); later builds stay `--offline` and byte-identical, so no manual pre-warming is needed.

`iot:image` pulls the per-board `build-*` tasks and writes artifacts to the repo-root `dist/`, with names identical to the CI ones:

| Artifact | Name                                         |
| -------- | -------------------------------------------- |
| ELF      | `vanling-iot-<board>-<version>-<target>.elf` |
| merged   | `vanling-iot-<board>-<version>-merged.bin`   |

`version` comes from `scripts/version.sh` (reading `apps/iot/Cargo.toml`), the same source as the CI `DEV_VERSION` (`iot-dev-release.yml`); locally it is `x.y.z-dev.<run>.<date>.<sha>`.

## Single-device installation

### 1. Browser flashing (recommended)

Open [Vanling Firmware Installer](../../../../flasher/index.html) (desktop Chrome / Edge):
1. Drop in `merged.bin`
2. Verify the parsed target chip and version info
3. Connect the board over USB
4. Click “Connect device”, confirm chip match, then click “Write firmware”

Browser flashing uses WebSerial + esptool-js; no local tools needed.

### 2. ESP Flash Download Tool (GUI)

- Windows: official [ESP Flash Download Tool](https://www.espressif.com/en/support/download/other-tools)
- Address matches `save-image --merge`: write the whole image at `0x0`
- Pick SPI settings per board: 8 MB on the C6, 16 MB on the S3, DIO / 40 MHz (the same values the image header carries)

### 3. esptool CLI

```sh
python -m esptool --chip esp32c6 write_flash 0x0 vanling-merged.bin
```

`merged.bin` is already a whole-flash image; write a single address `0x0`.

## Batch installation

- Run esptool in parallel per board (multiple USB ports on one PC):
  ```sh
  for p in /dev/ttyUSB{0..3}; do
    python -m esptool --port "$p" --baud 921600 write_flash 0x0 vanling-merged.bin &
  done; wait
  ```
- Factory mode: flashers with CRC32/data verification can be wired into a fixture pipeline; esptool ships `mass_mfg` (read-only factory-image batch template) with MAC/serial variables.

## Development flashing

```sh
# under apps/iot, compile and flash (espflash is in devShell)
moon run flash
# or manual
cargo build && espflash flash target/.../vanling
espflash monitor   # press enter in console to restart
```

`espflash monitor` needs a real tty (picocom cannot make sense of its own arguments on this machine), and macOS's `script -q <log> <cmd>` hands it one while recording a transcript — so wrap the monitor in `script`.

> `[measured, corrected 2026-10-15]` **Do not ask anyone to press RESET, and do not "attach
> right after flashing"** (the second was my own earlier conclusion and it is wrong).
>
> This board runs **native USB** (USB-Serial/JTAG), whose DTR/RTS is a *core reset*, and a
> core reset **does not re-sample the boot strapping pins** — so every software reset lands
> on `boot:0x23 (DOWNLOAD(USB/UART0))` and the application never starts after a flash.
> esptool's ESP32-S3 documentation (*Leaving Download Mode in USB-Serial/JTAG Mode*) names
> the way out: `-a watchdog-reset`, which hijacks the RTC WDT to force a real system
> reset, so the strapping pins are re-sampled and the chip boots normally (the ROM prints
> `boot:0x2b (SPI_FAST_FLASH_BOOT)`).
>
> Capturing the whole boot log — attach first, then reset, so nothing is missed:
>
> ```sh
> espflash flash --chip esp32s3 --flash-size 16mb \
>   --partition-table partitions/lckfb-szpi-esp32s3.csv \
>   --port /dev/cu.usbmodem1422301 -a watchdog-reset target/.../wifi-probe
>
> ({ sleep 4; printf '\\x12'; sleep 30; } | script -q -t 35 /tmp/boot.log \
>    espflash monitor --chip esp32s3 --port /dev/cu.usbmodem1422301 -a no-reset) >/dev/null 2>&1
> ```
>
> That `printf '\\x12'` is the monitor's `CTRL+R Reset chip` fed into the same pty: attached
> and reset in one breath. It lands a few seconds later than the flash's own reset, so the
> ROM's first line is in the transcript too. `script` hands the monitor the tty it demands
> and records a copy; redirect rather than piping.

> `[measured, 2026-11-01]` Every so often the USB-Serial/JTAG does not enumerate after a
> watchdog reset: the port yields **not one byte** (the boot log stops mid-line at
> `esp_image: segment …`) and the network is unreachable, so it looks like a dead image.
> **Flashing the same image again brings it back**, with no rebuild. That is the way to tell
> the two apart: same image comes up after a reflash = enumeration; still silent = look at the
> image (the other silent case in that round was a broken core-1 startup, and reflashing it
> three times did not help).

> `[measured, 2026-11-23]` A shell without a tty does not need the `script` + `CTRL+R`
> dance: `espflash monitor --non-interactive` skips the TUI and prints the port straight to
> stdout (so it lands in a file), and one `-a hard-reset` captures the boot; the C6 works the
> same way (it does not support a watchdog reset).
>
> ```sh
> espflash monitor --chip esp32s3 --port /dev/cu.usbmodem1442301 \
>   --non-interactive --after hard-reset > boot.log
> ```
>
> The `script -q <log> <cmd>` route records **no serial bytes at all** when its own stdout is
> not a tty: the monitor keeps reading and writing the port, but draws only into a real
> terminal, so the log file holds nothing but espflash's own few lines. When the old recipe
> yields a ten-line file, suspect this before suspecting the board.

> `[measured, 2026-12-14]` Both recipes now live in `iot-tool`: it owns the port, resets, and
> stops at whichever comes first — `--until <text>` (case-insensitive; not seeing it fails the
> command), `--idle <n>` (5 s by default) without output, or `--secs` as the hard cap. Catching
> one crash therefore costs 2 s instead of the full 20: `moon run iot:tool -- log s3 --until
> panic`; a boot log uses `--until "boot page"`. `--grep <text>` narrows the console to matching
> lines (the `--until` line still shows) while the file keeps everything, so there is no second
> pass over the log with `grep`. So there is no `cat` holding the port, no
> `espflash reset` left hanging and no reset falling into the downloader. It picks the board's
> reset (watchdog on the S3, DTR on the C6). For **live traffic plus logs** still use `cat`;
> the reason is the next note.

> `[measured, 2026-12-13]` **To watch the log while traffic runs, do not use `espflash
> monitor`**: after `Using flash stub` it sometimes parks the application there (not another
> serial line, and the network entirely down), so "this board loses 100% of its packets" is
> really the chip not running. Read the same console directly with `cat
> /dev/cu.usbmodem1442301 > /tmp/live.log`; it does not touch the chip, and logs and network
> arrive at the same time.

`[measured]` **The C6 is the other way round**: it does **not** want `-a watchdog-reset` — a
plain DTR reset boots it, and the ROM prints `rst:0x15 (USB_UART_HPSYS),boot:0x1c
(SPI_FAST_FLASH_BOOT)`. espflash refuses the option outright (`The esp32c6 does not support
watchdog reset`), so no `flash-probe-*-c6` task may carry it: a task that did would write the
image and then fail on its last step.

## When a build fails, look at Docker first

S3 builds go through `scripts/iot-xtensa.sh`: it tries the machine's esp toolchain first and falls back to a container when that one is incomplete. The local toolchain usually *is* incomplete — `~/.espressif` has `xtensa-esp-elf`'s gcc but neither `bin/cargo` nor `lib/rustlib/src/rust/library`, so `has_native_esp` says no — which means **building depends on the Docker daemon being up.**

> `[measured]` When the daemon is down the message is `docker: request returned 500 Internal Server Error ... /docker.sock/_ping` with exit code 125, and **not** any compile error. `open -a Docker` often does not start it from such a shell (no process appears at all); `docker desktop start` is the reliable route, and when `open` does work, wait for `com.docker.backend`.
>
> The dangerous part is that **the stale binary survives a failed build**, so `espflash flash` cheerfully writes the previous image to the board. Filtering the output through `grep '^error'` hides that completely, which cost three rounds of measuring nothing. **Before every flash, confirm the artefact is new with `strings <elf> | grep <a log literal only the new code emits>`** — never trust the exit code alone.

## Boot page and the bench image

`IOT_BOOT_PAGE` (`.cargo/config.toml`, `menu` when unset, falling back to `input` on a board without a screen) picks the page the firmware comes up on — `menu` / `input` / `attitude` / `audio` / `speaker` / `camera` / `network` / `env` / `text` / `widgets`, with an unrecognised name falling back to `input`. It is an `option_env!`, expanded at **compile** time, so a Docker build has to forward it into the container (`FORWARDED_ENV` in `scripts/iot-xtensa.sh`); `moon run iot:build-s3-camera` sets it to `camera`, paired with `moon run iot:flash-s3-camera`. `network` has no moon task of its own; the same command by hand:

```sh
cd apps/iot
IOT_BOOT_PAGE=network bash ../../scripts/iot-xtensa.sh build --release \
  -p iot-app --bin vanling --target xtensa-esp32s3-none-elf -Z build-std=core,alloc \
  --no-default-features --features lckfb-szpi-esp32s3,console-auto
```

`[measured]` That build carries **no build-time credentials**, so the device sits in `setup` and keeps scanning; `moon run iot:flash-s3` rebuilds the product image and overwrites `target/xtensa-esp32s3-none-elf/release/vanling` again. The boot log carries `[INPUT] page is now Network` (printed for every page, with the page it really landed on), so which page this image starts on is not a guess.

`IOT_LANG=en|zh|zh-hant` uses the same `option_env!` and `const fn`, landing in `const LANG`; the boot log line `[IOT] words in En` / `[IOT] words in ZhHans` / `[IOT] words in ZhHant` is the evidence. All three languages' literals live in the binary either way (the runtime can still switch), so only that line proves the build-time choice — grepping for Chinese text proves nothing.

`IOT_THEME=dark|light` likewise lands in a build-time `const THEME` that only picks the boot palette; the menu can switch it at any time. The boot log line `[IOT] words in En, theme Light` is the evidence, and an unknown value falls back to `dark` with a warning.

`IOT_HTTP_URL` only seeds the HTTP test page's address field at build time and never takes a candidate row; unset, the field starts empty and the candidates are the boot presets (gateway, Firefox, GitHub). Only `http://` is accepted: an `https://` or scheme-less value warns once at boot; the page still starts with an empty field and marks an unsendable draft as `URL` when a request is asked for. See the [HTTP client record](@/records/iot/http.en.md).

`[measured]` **The boot page may only be resolved at build time** — the run-time path must not touch the string at all. It once resolved at boot (`option_env!`'s `&'static str` through `trim().to_ascii_lowercase()` into a `String`, then a table lookup), and any build that *set* `IOT_BOOT_PAGE` lifted the main task's high-water from 42,392 B to 46,728 B and used 27,745 B of stack at the join (23,409 B without the variable), then crashed right after `[WIFI] … joining`: `StoreProhibited`/`LoadProhibited` inside the radio blob's own `free`/`event_post`, not a stack-check report. `boot_page()` now reads `const BOOT_PAGE` (a `const fn` comparing case- and whitespace-insensitively), so an `IOT_BOOT_PAGE=attitude` build matches the product build item for item (`main stack 65,976 B`, peak `42,392 B`) and gets an address normally. Why the overrun lands on a radio task is in `records/iot/hardware-constraints.md`; the constraint does not depend on that mechanism: **a bench image and the product image share one stack budget, and a compile-time boot page is what keeps them there.**

> `[measured]` Those two tasks **must not** share one artifact path. `build-s3-camera` and `build-s3` both used to declare `target/.../release/vanling`, and `flash-s3` and `scripts/iot-image.sh` both read that file — so whichever ran last decided what got flashed, and a cached task did not put its own back, meaning "flash the product firmware" flashed the camera firmware. The bench build now saves and restores the product image around the build and keeps a separate `vanling-camera`, so both images coexist.

> `[measured]` `option_env!` is tracked by cargo's fingerprint: changing only `IOT_BOOT_PAGE` does rebuild and the two artifacts differ byte-for-byte. The problem above was therefore the shared path alone, not a cache key — no `touch` of the source is needed.

## The device page

The firmware carries a static SPA (source in `apps/iot-ui/`, embedded into the image at build time). There are two ways in:

- **LAN**: once the device has joined a network, the server lives as long as the association. The serial log `[WIFI] Connected, address a.b.c.d` gives the address (the panel's Network page shows it too); open `http://a.b.c.d/` or `https://a.b.c.d/` according to the web access settings below. Every `/api/v1/*` route except `GET /api/v1/hello` needs `X-Device-Key`, and the SPA prompts for it. The console is multi-device: the device list (address + key) lives in browser storage and any device can be added by hand; remote state, actions, media and `describe`/`manifest` for form 1 all go over `/ws` (per-view `sub` field-name lists, a full first state then `diff`), remote mirror and scene use `/ws/mirror` and `/ws/scene` (authenticating the key in the first `hello` with the same model as `/ws`, never putting the key in a URL), while local Setup/KeyGate/Scan/Cert still use same-origin REST. `describe` carries the identity and a manifest generated from `roles`/`backed` and board features; the page navigates by that manifest, degrading unknown modules or mismatched versions to generic panels.
- **Setup AP**: the S3 product profile provisions from the panel by default (`SetupHost::Panel`), so switch it to AP on the Network page to raise the hotspot; the C6 starts on AP. The hotspot is `http://192.168.4.1/`, the page opens the provisioning wizard, and `POST /api/v1/session` hands out the current key without asking for one; the setup page then keeps it on the device.

Web access after joining a network is set on the setup page (`GET/POST /api/v1/web`, setup only and key required): `http` (port 80), `https` (port 443) and `redirect` (port 80 redirects to HTTPS). All three default to on, HTTP and HTTPS cannot both be off, and `redirect` requires both. With redirect on, port 80 only runs a lightweight redirector (everything else 301s to `https://<host><path>`) while still letting plaintext `GET /ca.der` through; with both HTTP and HTTPS on and redirect off, both serve the full page; HTTP only listens on 80; HTTPS only listens on 443 and not on 80. No-TLS builds force HTTP-only, and the setup AP itself always stays plain HTTP. The setting goes into the single-version-1 `creds` record and applies on the next association.

Before trusting the device CA, fetch its DER from `http://<ip>/ca.der` (or from port 80 in redirect mode) or open `https://<ip>/ca.der`; with port 80 off it can only come from HTTPS or be installed out of band.

The key is a persisted device secret: each boot first reads `creds` and keeps an existing key without ever overwriting it; when the record has no key (including the zero-key record left by older firmware), boot immediately generates one and writes it to `creds`, so resets and ELF firmware updates (such as `moon run iot:flash-s3`) keep the same key; only a failed storage write falls back to this boot only with a serial warning. The setup page may still replace it via `POST /api/v1/key` with a chosen eight characters (A–Z / 2–7). Note that writing a whole `merged.bin` at `0x0` clears `creds`; the next boot generates and stores a new key. The boot log always has one line:

```text
[WEB] device key ABCD2345
```

If the key is lost, open the setup page on the access point to read or change it, or reset and read the serial line; the S3 panel's Server page shows the same key. The old no-JS provisioning page is gone and the SPA is the only page; a product build fails outright when `apps/iot-ui/dist` is missing (`IOT_WEB_REQUIRED`), while a bare `cargo check` and `web-sim` still compile without the SPA and answer `503` on page paths.

A client that does not send `Accept-Encoding: gzip` gets `406` for static files: the default build carries gzip only, to save flash. Set `IOT_WEB_ENCODING=both` at build time to carry the raw copies as well, or `none` for uncompressed only; `build.rs` reads it as a build input.

The same routes run without a board: `moon run iot:web-sim` serves `127.0.0.1:8099` with key `DEMO1234` by default (`IOT_WEB_KEY` overrides it), `IOT_WEB_SETUP=1` simulates the setup AP, and the scan list is synthetic. It reuses the firmware's `web::route` and `DeviceManager`, so pages, auth and actions can be exercised in a browser first.

For page work, run `moon run iot-ui:dev` alongside it (Vite, fixed `host: 'localhost'`, port 4201, with `/api` proxying only `web-sim`); there is no wildcard CORS and no proxy workaround for CORS. In dev the console does not probe same-origin `/api/v1/hello` by default (without `web-sim` running, `http://localhost:4201/api/v1/hello` returns 502 and is not a device endpoint), and it does not treat `localhost:4201` as a device; to exercise the simulator or setup page, start `moon run iot:web-sim` and launch with `VITE_WEB_SIM=1 moon run iot-ui:dev`, which enables the boot probe and same-origin Setup/KeyGate/Scan/Cert through the `/api` proxy. To debug real devices, optionally set `VITE_DEVICE_ADDRESS=<device IP or hostname>` in dev as the add-dialog default address (read only under `import.meta.env.DEV` and normalized; the key is still entered in the UI), open `http://localhost:4201`, and add each of several devices by hand, each storing its own address and key and opening its own `ws://<ip>/ws` or `wss://<ip>/ws` session (an HTTPS device needs its CA trusted first, see above); remote state, actions, media and `describe`/`manifest` go over `/ws`, while same-origin REST only serves the device's own pages and local Setup. `http://localhost` is a loopback origin and triggers no Local Network Access; when a non-localhost page reaches a private or loopback device, the console queries `local-network` / `loopback-network` by address space, requires a user click on `prompt`, shows remediation on `denied`, and surfaces notices in cards, workspace and the add modal. `VITE_DEVICE_ADDRESS` never stores the key and is not committed to config or env. `apps/iot-ui/dist` is a build artifact excluded by the root `.gitignore`; `iot-ui:build` generates it before a firmware build.

The pages' own tests: `moon run iot-ui:test` (vitest + jsdom: both entries boot plus unit tests for multi-device storage, WS sessions, manifests, chart data and attitude, the ring buffer, web access config, dev address and LNA gating) and `moon run iot-ui-e2e:e2e` (Playwright, downloads Chromium on first run, repeats the boots against `vite preview`).

A board with no screen and no saved network (the C6, for instance) does not open the setup access point by itself: the link parks offline, so the page cannot be reached. Give it build-time credentials (`IOT_WIFI_SSID` / `IOT_WIFI_PSK`) or provision it from a board with a screen first.

## Firmware layout

Release `merged.bin` (`save-image --merge`) is a whole-flash image:

| Segment    | Address    | Description                |
| ---------- | ---------- | -------------------------- |
| bootloader | `0x0`      | 2nd-stage bootloader       |
| partition  | `0x8000`   | partition table            |
| app        | see table  | vanling app + data         |

> The layout follows the partition table used when producing the bin; flash the whole image at `0x0`, no need to write each segment separately.

> **A whole image clears device-side credentials and data**: `merged.bin` overwrites the whole flash from `0x0`, wiping `creds` (Wi-Fi, device key/SERVER KEY, CA scalar, log settings) and the flash partitions (including flash-fallback recordings); files on the TF card are unaffected. After flashing, the device generates and stores a new key, so the old key saved in browsers stops working and must be read and updated. Routine updates should use the ELF `flash-*` tasks, which write only the app partition and keep `creds`, the existing key and the data partitions.

**The partition table comes from this repository**: `apps/iot/partitions/<board>.csv`, passed
explicitly as `--partition-table` by both `flash-*` and `scripts/iot-image.sh`. Both must name
the same file — with a table written down in two places, whichever task ran last decides what
the device gets, and neither side fails to compile.

Neither table is the default layout; each reason is spelled out in its own CSV and in the
[Wi-Fi record](@/records/iot/wifi.en.md):

- **factory 6 MB** (`espflash` defaults to 1 MB): the S3 links the Wi-Fi driver's prebuilt blobs
  and does not fit in 1 MB; the C6 takes the same slot size to leave room for the bitmap table,
  the glyph table and later pages. The parts hold 8 MB (C6) and 16 MB (S3), so a merged image
  and a flash must pass `--flash-size 8mb` / `16mb` respectively — `espflash` assumes 4 MB and
  cannot hold a 6 MB partition.
- **`phy_init` 4 KB**: the driver writes its radio calibration there on first boot, and both
  boards keep it. The Xtensa restore hook is `todo!()`, but measured `esp_wifi_init` does not
  panic and scans normally, so the partition stays.
- **Reflashing a whole image overwrites `nvs`/`creds`**: writing `merged.bin` at `0x0` on either
  board clears the saved networks, device key and log settings, so Wi-Fi has to be set up again
  and the browser key updated afterwards; ELF updates (`flash-s3`, etc.) leave `creds` intact.

## How browser flashing works

The installer page is fully static (hosted on GitHub Pages). `docs/static/flasher/` contains:

- `index.html` + `main.js`: parse the image header client-side (magic `0xE9`, chip ID, flash params, segment table, XOR checksum, app descriptor `0xABCD5432`).
- `vendor/esptool-js@0.6.0.bundle.js`: Espressif's official WebSerial flashing core (Apache-2.0).

Independent of OTA (network upgrade): the installer covers first-time flashing and full restore; OTA covers later incremental updates.