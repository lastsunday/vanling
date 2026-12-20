+++
title = "Wi-Fi Implementation Record"
weight = 45
sort_by = "weight"
[extra]
source_file_hash = "a9da349f4829156f4aecfb4d22012e5622d9f022"
translated_at = "2026-12-20T10:02:36Z"
+++

<!-- doc-audience: ai -->

# Wi-Fi Implementation Record

The Wi-Fi link in `apps/iot`: from "which networks are out there" to "getting an address". **AI-produced, not reviewed by a human** — see the [parent note](@/records/_index.en.md).

Each judgement is marked with its basis: **`[test]`** a matching unit test exists, **`[measured]`** a hardware measurement with a way to reproduce, **`[as-reported]`** not reproduced, kept only as a trace.

## This generation has no lwIP

`[as-reported, verified through two independent routes]` The esp-hal 1.2 / esp-rtos 0.4 generation **has no TCP/IP stack crate**: `esp-netif`, `esp-lwip` and `esp-network` all return 404 on crates.io, `esp-hal`'s repository and `CHANGELOG.md` have no `netif` / `lwip`, and every example goes through `embassy-net`.

| Layer | crate | What it does |
| --- | --- | --- |
| RF | `esp-radio` | Wi-Fi driver (L2), `esp-wifi-sys-<chip>` installs the prebuilt blob |
| Protocol | `embassy-net` | smoltcp: DHCPv4 / IPv4 / TCP / UDP / DNS |

`esp-radio`'s `wifi` feature ships its own `embassy_net_driver::Driver` implementation, so "getting an address" is connecting the two layers, not writing a protocol. Pinned to `=1.0.0-rc.0` (2026-12-09) with `esp-hal 1.3.0` / `esp-rtos 0.5.0`: rc.0 is the first release whose default `ControllerConfig` matches ESP-IDF, and it adds `WIFI_TX_RETRY` (below).

## Memory: three entries on S3, one on C6

### The driver's heap

`[measured]` `esp-radio` is a closed-source blob that allocates through `malloc`, so its symbols must land in the final image. The two chips **differ in total and in split**:

| Chip | Driver heap | Peak usage | Headroom |
| --- | --- | --- | --- |
| S3 | **48,640 B** = 15.5 KiB `dram_seg` (16 KiB − 512) + 32 KiB reclaimed | 34,340 B | 14,300 B |
| C6 | **49,152 B** = one `dram_seg` block | 35,028 B | 14,124 B |

`[measured, 2026-12-14, esp-radio rc.0]` On S3 the boot line is `driver heap 14300 B of 48640 B left after init` — a 34,340 B peak, only ~1 KiB above the beta.1-era 33,332 B, while headroom doubled from 7.6 KiB to 14.3 KiB by raising the `dram_seg` half from 8 KiB to 15.5 KiB.

`esp-radio`'s documentation puts the station heap requirement at **47–57 KiB** (default `ControllerConfig`; the 6 dynamic RX buffers are this repo's value); 32 KiB makes `esp_wifi_init` fail outright with `OutOfMemory`. Raising `DYNAMIC_RX_BUFFERS` or `STATIC_RX_BUFFERS` is a bill both boards pay.

- **The reclaimed region** (above `0x3FCF0000`) is the DRAM the second-stage bootloader reserves for the flash cache, which esp-hal leaves to the heap; its size is 64 KiB − the data cache, so with the default 64 KiB cache **this region is empty**. `scripts/iot-xtensa.sh` drops the cache to `32KB` and buys 32 KiB. `ESP_HAL_CONFIG_DATA_CACHE_SIZE` **cannot** go into `.cargo/config.toml`: esp-config treats an option that has no effect on the chip as unknown and fails outright, which would break the C6 build; it lives in the script and is **decided by `--target`**.
- **Only 15.5 KiB of `dram_seg` is left**: the blob's IRAM code (31,980 B) needs a second copy of its size in `dram_seg`; when statics cross `RWDATA` the link fails with `stack.x:13 cannot move location counter backwards`. Changing `INTERNAL_BYTES` back to 32 KiB reproduces it in one line. `[measured, 2026-12-14]` 15.5 KiB is the link-time ceiling under rc.0: any higher and `esp-bootloader-esp-idf 0.7.0` lowers the `dram2_seg` start, pushing the main stack below its floor.
- Both are marked `MemoryCapability::Internal`: the driver's pbuf pool has to go through the MAC's DMA, and that road cannot reach PSRAM.
- **The cost**: the panel and camera DMA run without half the data cache. A whole panel frame is DMA writes and the render working set is in internal DRAM, so the measured paths do not read it; but the `[INPUT]` 17–25 ms and the AEC numbers were measured in the 64 KiB cache era and need re-measuring after the change.

### The app's heap

`[measured]` S3's 64 KiB Rust heap moves into **8 MB octal PSRAM**, otherwise Wi-Fi will not fit. `chip_init_at` maps PSRAM along the way (`Psram::new(PSRAM::steal(), PsramConfig::default())`; `steal()` gets the same handle, sidestepping the partial move), and `main` then points the heap at it. After mapping it **must verify itself**: write and read a stride-7 pattern, 4 KiB at each end. Wrong PSRAM timing does not panic, it "crashes randomly ten minutes later"; the three outcomes are reported separately (no window / window but cannot read back / usable), and the product errors out and resets on the second. `PsramConfig::default()` **does not fill in the core clock**: S3's SPI0/SPI1 hang off APB, and pinning a clock that is not the source only computes wrong.

C6 **has no PSRAM** (esp-hal's `psram` is compiled by `soc_has_psram`), and the app heap is a 128 KiB `dram_seg` static in the chip layer (raised from 64 KiB on 2026-12-12: the station page server's 37,760 B allocation failed under 64 KiB; the main stack keeps ~155 KiB against the 57,344 B floor). The entry point is a single `init_heap`; where the window comes from, whether `bytes` exceeds it, and resetting with a reason when it cannot be had all live in the chip layer.

### `ungate_radio`

`[measured]` esp-radio 1.0.0-rc.0's radio initialisation turns on the modem clock, powers the WiFi domain, pulses reset and takes the RTC wake lock, **and has no caller in the whole crate**. On this board the measurement stopped at `APB_CTRL.wifi_clk_en = 0xfffce030` and `dig_pwc` bit 17 (`wifi_force_pd`)= 1. `chip-esp::ungate_radio()` does those writes on its behalf, called before `take_wifi()`; measured `0xfffce030 → 0xffffdfdf`, `0x20000 → 0`.

**It did not make scanning stable** (0/0/1 before; 0/1/1/1/1/1 and 1/1/0/1/0/1 after), so RF power/clock is not the cause of the scan jitter. It stays because nobody should run the driver on an RF section whose power state nobody set.

On C6 this arm is an **empty function**: `init_clocks()` says `// done in esp-hal`, `reset_wifi_mac()` is empty, and `enable_wifi_power_domain()` is removed wholesale by `cfg(not(any(soc_has_pmu, …)))`, while C6 has `soc_has_pmu`. The clock bits that genuinely need writing are written by the driver itself.

## The static wall: what gets boxed is the large items carried by value

`[measured, 2026-12-14, rc.0 + new linker script]` The main stack span is `_stack_start_cpu0 − _stack_end_cpu0`, with the floor pinned by `ESP_HAL_CONFIG_ENSURE_MAIN_STACK_MINIMUM`; currently **65,328 B (`0x3fcd97e0..0x3fce9710`), floor 57,344 B, headroom 7,984 B**, with a boot-path measured peak of 29,336 B. `esp-bootloader-esp-idf 0.7.0` moved the upper edge of `dram2_seg` from `0x3FCED710` to `0x3FCEB710` and `ROM_BOOT_STACKS` from `0x4000` to `0x2000`, which is why the span fell from 91,960 B to 65,328 B; `_stack_start_cpu0` did not move. Measuring it means `_stack_end`, not a sum of symbols (section alignment makes a per-symbol sum differ from the location counter by a few hundred bytes). The Audio page peak under the old span was 38,152 B and has not been re-measured. Details are in [the hardware constraint record](@/records/iot/hardware-constraints.en.md)'s "main task stack capacity".

Three classes of large item hit the wall, and the fix for each is **box once**:

- `Store`, about 1 KB, when carried by value through the `async fn`s of the same task (`link` / `safe::run`), turns every frame into a static in `__embassy_main::POOL`; changing it to `Option<Box<Store<R>>>` grew it by only 976 B.
- The settings page's four-loop future plus socket buffers comes to 7,432 B, and `Box::pin` moves it to the heap.
- `ScanHistory`, about 700 B, likewise. The list slot (`Retained<ApList>`) was boxed for a while, and on the bench an allocation once per round once killed the S3; it is back to a static.

## Scanning: one pass is not a measurement

`[measured]` The same image flashed three times returned 0 / 0 / 1 APs on the first scan; across 6 rounds: boot A `0,1,1,2,2,1`, boot B `1,1,1,2,0,0`. **The count swings back and forth within a single boot**, while the strongest nearby AP stays at −50 dBm, so it is not signal margin. It was once written as "the first scan is always empty", and boot B refuted it outright.

| | Dwell per channel | One round | 12 rounds |
| --- | --- | --- | --- |
| Driver default | 10–20 ms | 135–160 ms | 1–2 |
| `CHANNEL_DWELL` 50–120 ms | 50–120 ms | 0.65–1.0 s | 1–6 |
| Same, camera off | 50–120 ms | 0.73–0.88 s | none empty |
| Same, camera running | 50–120 ms | 0.65–1.0 s | 1 empty round |

**Dwell time decides whether the scan is complete**; **the camera decides whether a whole round comes back empty**, mechanism unknown (continuous DVP DMA and the WiFi task on the same core, contending for the bus/interrupts, is the most likely suspect). The product treats it as "an empty result means keep scanning".

### Scan pacing

The product **only asks the RF when the scan list is actually on screen** (`PageId::Network`). The pacing lives in `iot-core::drivers::network`, because it is the policy for "how to ask the RF", not loop detail:

| Constant | Value | Rule |
| --- | --- | --- |
| `SCAN_PAUSE_MS` | 5,000 | found something, rest the full 5 s |
| `SCAN_EMPTY_PAUSE_MS` | 1,000 | retry an empty round after 1 s |
| `SCAN_EMPTY_RETRIES` | 3 | no more urgency after three empty rounds in a row |
| `SCAN_IDLE_PAUSE_MS` | 15,000 | three rounds in a row with nobody touching the panel, back off to 15 s |
| `SCAN_IDLE_MAX_PAUSE_MS` | 30,000 | three more in a row, back off to 30 s |
| `SCAN_IDLE_ROUNDS` | 3 | the step of the backoff above |

The predicate is `scan_pause_after(empty_rounds, idle_rounds)`; `idle_rounds` is cleared only by a tap/swipe/page change. Three tests: `a_scan_that_found_something_rests_the_whole_pause`, `an_empty_place_stops_being_retried_every_second`, `a_room_nobody_acts_on_is_read_less_and_less_often`. A bug caught on the board: when the predicate was written `<= SCAN_EMPTY_RETRIES`, **non-empty** rounds also fell into the fast retry, and the log became one round every 1.8 s.

### Why the list does not jump

`[measured]` The same list changes row order between adjacent rounds: channel 11's reading has σ≈3.1 dB (−81..−51), channel 1 is 2.4, channel 6 is 2.1. `rank_aps` already sorts strongest to weakest, so the "jumping" is not a sorting bug, it is **re-sorting every round from a one-off reading**.

`ScanHistory` (`core/src/drivers/network.rs`):

| Rule | Value | Why |
| --- | --- | --- |
| Hysteresis | must cross **4 dB** to move (`LIST_HYSTERESIS_DB`) | `bars_for` is 10 dB per cell; moving within half a cell is invisible on the page |
| Keep on a missed round | keep for **2 rounds** (`LIST_MISSED_ROUNDS`) | one scan is not a measurement; only two rounds in a row missing means it left |
| Publish only when the drawing changed | hand to the channel only when `observe()` returns `Some(list)` | an unchanged reading should not redraw |
| Full list evicts the weakest | `MAX_LISTED_APS = 8`, a new row must beat the weakest by 4 dB | a new row pushing out an old one and row-order jitter are the same thing |
| Changing network resets | `setup` calls `history.clear()` before each association | the previous list has nothing to do with this link |

### When the page scans

`PageWatch` (`PAGE` in `app/src/runtime/workers/network.rs`) is the single shared reading of page state: the render loop publishes `manager.state().page` every pass, and the network task uses `wait_for(PageId::Network)` to wait for "the list is on screen".

**"Back to the list" must be an edge, not a level**: the first version put `wait_for_list()` on the branch for the scan interval, but the list was already on screen, so the level check was satisfied on its first poll and the 5 s rest was skipped entirely — 152 rounds in 120 s, adjacent rounds 790 ms apart, the backoff never took effect. The fix is `wait_for_return()`: read the current page, then wait for it to **change** to the list page. `wait_for(PageId::Network)` is still a level and both are in use; `a_rest_on_the_list_is_not_cut_short_by_the_list_being_up` pins the difference.

### The access point and the phone's connectivity probe

`[measured]` 2026-12-11 Android: after the panel switches to the access-point host and the phone joins, the "Sign in to network" prompt took about 19 s (the earlier record said 12 s on the same path; the figure moves with the retry round), while the setup page itself is one request of 3,495 B gzip with its script inlined (see `@/records/iot/webui.en.md`). The 19 s comes mostly from the phone's own budget, not from rendering: AOSP `NetworkMonitor` uses `PROBE_TIMEOUT_MS = 3000`, `SOCKET_TIMEOUT_MS = 10000`, and `INITIAL_REEVALUATE_DELAY_MS = 1000` doubling; only a `302`/portal page raises the notification, and a timeout counts as "no internet". One lost round is about 13 s, and one backoff puts it at 13–21 s. Android 12+ also has `mPrivateIpNoInternetEnabled`: when the HTTP probe's DNS answer is a private address the whole evaluation fails instead of detecting a captive portal — this device's DNS answers every `A` with `192.168.4.1`, which is why some phones never prompt and others prompt late.

The only thing this side can shorten is packet loss during the join:

- **One scan before the access point comes up**: `scans_on_entry(mode)` makes `SetupHost::AccessPoint`'s `pick` wait for a command; `setup_session` scans and publishes the list before `begin_setup`, so the page's first `GET /scan` has it. A scan takes the radio off the AP's channel, so it cannot wait until the hotspot is up: landing on DHCP or the first probe costs a connection timeout. `[test]` `the_access_point_waits_for_the_page_before_its_first_scan`, `every_other_face_scans_on_entry`.
- **No DHCP option 114**: RFC 8910 wants the capport URI to be an https address with a certificate this board cannot present. The old `http://192.168.4.1/` gave iOS an address it could not use, and Android's `DEFAULT_REQUESTED_PARAMS` never requests 114 at all. DNS plus the `302` still catch the probe (`CAPTIVE_API = None`). `[test]` `the_setup_lease_names_no_captive_api`.
- **`[WIFI] DHCP:` lines**: `edge_dhcp`'s server logs nothing at all, so a client that never gets an address leaves no trace. `provision::leases` wraps the socket and reports every datagram received (size + source) and every lease handed out (`yiaddr` + destination) at `debug`; `[measured]` on 2026-12-11 a phone reporting `ERR_ADDRESS_UNREACHABLE` left only playback/input noise on the device side, which cannot separate "never associated", "never asked" and "asked, no lease".
- **Answer list requests while connected too**: `hold`'s connected loop used to drop `ScanNow`, and the panel's Network page draws the list band in the Link phase with `snapshot.aps` always `None`, so it read `NOT SCANNED` forever. It now scans on the opening edge only while the list slot has never held a list (`Scan::peek().is_none()`) — scanning on every entry to a connected page borrows the radio for 0.6–1.6 s, a suspect cause of deauths; `ScanNow` (the page's `rescan`, the panel's `SCAN`) still scans explicitly, and `EspStation::scan` keeps the phase it found, so a connected link is not reset to `Off`.
- **A failed `begin_setup` no longer parks**: it returns to the panel host, delivers a `Failed` status and allows a retry after 1 s. The page used to keep the last status (usually `NOT SCANNED`) and never change again.
- **The panel's mode is waited for, not dropped**: `deliver` / `flush_mac` used `IntentBus::try_send`, so a full bus lost that frame's `LinkStatus`, and the access-point host does not scan, so no later round re-sent it. They now use `IntentBus::send` and wait for room; the MAC goes before the status because the page draws the access point's name from that address. `[test]` `a_full_ring_delays_a_send_instead_of_losing_it`.

`[measured]` 2026-12-11 boot hold: the panel stayed on the Network list it shows before setup (`SCAN | AP`) and the phone could not see the access point either. Boot-hold does not go through the page — `splash_setup` sees `SplashOver { setup: true }` and sets `setup.host` to `AccessPoint`, calling `begin_setup` directly — so this is not a lost mode; the old `park()` pinned the page to its previous status.

`[measured]` On the same day C6 acted as the witness that rules out "the access point sent no beacon": both boards raised one with the same `begin_setup` (S3 WPA2, C6 open) and scanned each other after boot, and each list showed the peer's `vanling-probe-*` (around -21 dBm). After the AP is up a self-scan does not show it (S3 saw 4 access points, not its own; C6 saw the peer, not itself), so "self scan found 0 / own SSID invisible" is a scanning artefact, not evidence the AP was down. The only open question is the input side of one hold: whether the serial log shows `[WIFI] the splash asked for setup mode`, which decides whether `begin_setup` was called at all (`[as-reported]`, not captured).

## "Connected" = associated **and** holding an address

`[as-reported, from the reference firmware]` xiaozhi-esp32's `WIFI_EVENT_STA_CONNECTED` handler is empty, and the connected bit is set in `IP_EVENT_STA_GOT_IP`. This repo follows that reading: a link that associated successfully but has no address leaves the product unable to do anything.

`[measured]` Associated, got an address, and 40 seconds of reports all said `phase Connecting` — **the `Connected` branch is assigned nowhere in the repo**. The address belongs to embassy-net's stack, `Station` only has `status()`, and the layer that got the address has no interface to say so. So the rule went into core: `LinkStatus::with_address(Option<Ipv4>)` (an address means `Connected`; losing it falls back to `Connecting`; `Failed` is not revived by an address) + `Station::note_address`, called **once per report window**, not only the first time — only that loop can see a lease expire.

## Connection policy

`[as-reported, from xiaozhi-esp32]` This board is an ESP32-S3-WROOM-1-N16R8, the same module as the reference firmware:

| Setting | Reference firmware's reason | This repo's value |
| --- | --- | --- |
| `ScanMethod` | the default `Fast` takes the first match, and when the strongest same-name AP fails one authentication it is swapped for a weaker one (measured: connected to −79 dBm while a −73 dBm same-name AP was in range) | `AllChannels`; a saved hint may take `Fast` |
| `STRONGEST_RETRIES` | enough retries before falling back to a weak AP | 3 (default 1), `.with_failure_retry_cnt` |
| `LISTEN_INTERVAL` | the AP may skip us for this many beacon intervals | 1 (was 10, default 3), `.with_listen_interval`; this board is mains-powered, so sleeping wins nothing |
| Transmit power | `esp-radio` starts at 5 dBm, where every reply was lost on this bench | `set_max_tx_power(16 dBm)` after station association and after the setup AP comes up; the driver notes authentication failures above about 65 |

`[measured]` 2026-12-11: an S3 that never joined a router and went straight into the setup AP served its page to a phone at 1–2 KB/s. `esp-radio` clamps the power to 5 dBm at start, and raising it lived only in `await_connected`, so `begin_setup`'s access point never left the default. Both paths now share `tune_link()` (no power save + 16 dBm), and the access point's entry prints `transmit power set` too.

`[measured]` Neither setting proves stability: the same firmware on the same channel swings from "ping 40/40, `state` 40/40" to "ping 0/30, a 160 KB transfer stalling halfway" while RSSI stays at −48…−58 dBm, the device stays on the router's own BSSID, and Mac↔router ping keeps 0 % loss throughout. The bench channel and neighbours change; when reproducing, read ping and `ap_info().signal_strength` at the same moment instead of blaming the firmware for the swing.

`[measured]` The largest part of that swing was not the link but the board: the camera's 24 MHz XCLK square wave on GPIO5 was radiating whenever the device was on, costing the product 20% of idle pings and 200–900 ms RTTs. Routing it only while the Camera page collects frames turned the same spot into 0–5% and 13–40 ms. Before blaming the link, check whether an on-board clock or display is running — see [`camera.md`](@/records/iot/camera.en.md).

`[verified: ESP-IDF Wi-Fi driver guide]` **You cannot scan while a connection is in progress**: `esp_wifi_scan_start()` fails immediately during a connection (connection has higher priority). This repo's structure satisfies that naturally: scanning and connecting are in the same task, and as soon as credentials arrive it leaves the scan loop for `hold`/`join`.

Authentication has only one product decision: with a passphrase → `Wpa2Personal`, without → `Open`. **An empty passphrase must not be stuffed into `Wpa2Personal`**: a WPA2 config with an empty passphrase is a request the AP rejects, not a field it ignores; and the `OPEN` row's keyboard-free direct connect does not work at the bsp layer. `[unmeasured]` There is no open network on the bench; this branch has only state-machine tests and code reading.

**WPA3-only and WPA(1)-only are out of scope**: `esp-radio 1.0.0-beta.1`'s `AuthenticationMethodConfig` only has `Open` / `Wep` / `Wpa` / `Wpa2Personal` / `WpaWpa2Personal`, with no WPA3 variant; WPA2/WPA3 mixed mode negotiates down to WPA2.

## Dropping and reconnecting

- **The driver's own connection bit must be asked separately**: `Station::status()` is the snapshot a report window wrote down, so a drop taken by the driver still reads `Connected`, and `embassy-net` keeps the address until the interface is judged Down. The connect loop reads `WifiController::is_connected()` once per `WINDOW_MS = 2 s` window (`Station::is_connected`, implemented by `EspStation`); when the phase is `Connected` but the driver no longer agrees, it logs `[WIFI] the driver no longer holds the station; associating again`, clears the address and reconnects at once. Previously only `AddressWatch` noticed after 3 windows (≥6 s) without an address, plus `RETRY_MS`, so a real drop left 10 s or more before association restarted.
- **The reason is still unavailable**: `esp-radio` exposes only `is_connected()`; a disconnect reason needs `event::EventSubscriber` (which spends pubsub static budget). This probe answers "did it drop", not "why"; for attribution, read whether a scan or a disk write sits around the `[WIFI]` lines.

## Partition table

`[measured]` espflash gives S3 a 1 MB factory by default, which is not enough; both boards' tables are now **factory 6 MB**, with a 4 KiB `phy_init` and an 8 KiB `creds` (right after factory). The table is named by **board**, and `scripts/iot-image.sh` looks up `partitions/<board>.csv` by board name; a 6 MB slot does not fit espflash's default 4 MB, so the S3 flash/image tasks carry `--flash-size 16mb`. C6's 8 MB flash fits it just as well.

**`phy_init` is kept** (it was once deliberately not written): esp-radio's Xtensa build implements the calibration-restore hook as `todo!()`, and the driver takes that road as soon as it can see a calibration partition. `[measured]` **That road is unreachable** — with the partition present, `esp_wifi_init` does not panic and scanning works; the partition stays, it is where the driver writes calibration data on its first boot. C6 uses it for the same purpose.

## Credentials: the `creds` partition and two slots

`esp-hal`'s `Flash` + a slot format of our own, no NVS: what has to be stored here is **one fixed-length list**, and we can hold the format ourselves and read it line by line.

**Partition**: `creds,data,undefined,,0x2000,`. `[measured]` Offline recheck (`espflash partition-table --to-binary <csv> -o pt.bin` then `--to-csv pt.bin`). The two 4 KiB slots (8 KiB) exist for **alternating two-slot writes**: one save writes only "the slot not written last time", and a read takes the one with the larger `sequence`; a power cut halfway leaves the other old copy. The subtype must be written as a **name** (`undefined` = `DATA_UNDEFINED` 0x06): writing hex makes `esp-idf-part` panic on `unwrap()`.

**Format** (`core/src/drivers/credentials.rs`): a record = a 250 B header (`VLNC`, version, count, body length, `sequence`, an 8 B device key, a 32 B CA scalar, the name table and a 1 B `web` field) + `1 + 32 + 1 + 64 + 2 + 8` B per entry + 4 B CRC; `VERSION = 1`, at most 10 entries, `RECORD_BYTES = 1334`, and a `const _: () = assert!(...)` pins that it fits in one sector. Older records are not migrated: any version other than 1 reads as `Opened::Blank` (`a_record_of_another_version_is_read_as_nothing`). The `web` bits hold the station's HTTP/HTTPS/redirect combination and an unchanged value skips the write (`the_web_configuration_survives_a_reset_and_only_a_change_writes`); turning both listeners off or setting unknown bits is refused (`a_web_configuration_with_no_listener_is_refused`). An all-zero key means none was stored; `Store::set_key` skips the write when the value is unchanged (`a_kept_key_survives_a_reset_and_only_a_change_writes`).

**Read and write**:

| When | Where | Rule |
| --- | --- | --- |
| Boot read | `Board::new`, **before the radio** | reading needs a 3 KiB one-frame buffer; failing to read or having no `creds` only logs and hands back `None` (**if it cannot be read it is not saved**, and the device still joins networks as usual) |
| Which entry to try at boot | `link`: build the input first, then the **first** saved entry, and only then `setup` | a rejected saved entry is `GiveBack`, not `Retry`: the panel is one tap away |
| Write | `hold`: **the moment association succeeds**, one write per credential | only writes `Origin::Build` / `Origin::Typed`; waiting for DHCP would tie "whether the passphrase works" to "whether it works next boot" |
| Erase | `Store::forget`: the moment the confirmation box answers "forget" on a saved row, the whole record is rewritten | irreversible, so it is the only one that asks |
| Key | `POST /api/v1/key` on the setup page → `NetworkCommand::SetKey` → `setup::pick` / `link::hold` | the running key changes before the answer; a failed flash write costs the next boot |

**The copy the library hands back is not written** (`Origin::Stored`: the first entry read at boot, the one from tapping a saved row): that copy is the one on disk, and writing it back just burns a sector. The cost is that tapping a saved row and connecting does **not** move it to the front (`remember`'s move-to-front only happens when the panel has entered the passphrase again).

**`esp-storage`'s `multicore_auto_park()` deadlocks both cores under esp-rtos** (`[measured]`): a few milliseconds after the first credential save, `[PLAY]` / `[INPUT]` / `[DISPLAY]` all stop in the same millisecond, with no panic and no watchdog reset, while `creds` holds one complete valid record — the disk write succeeded, and what died came after it. Root cause is esp-rs/esp-hal#6438: it stops and releases the other core around each ROM call, with this core's interrupts open between the two stops; a pending interrupt that wants something the APP core holds leaves both waiting. esp-hal 1.3's `Flash` (`Config::default()` = `MultiCoreStrategy::AutoPark`) has no such window: `park_other_masked` masks this core's interrupts as it parks the other, and `ParkGuard` restores them on exit. `bsp-esp`'s `CredentialRegion::{erase, write}` calls it directly; the hand-written `with_other_core_parked` and `esp-storage` are gone. The cost is about 10 ms with this core's interrupts off during a write (4 KiB erase 3,939 µs, 124 B write 6,392 µs, measured under the old wrapper).

**The saved mark on the list is stale after a save**: the path that types on the panel gets its credential from `browse()`, and `hold()` runs after browse returns, with `history` at hand being `None`; if it publishes only `history.marked()` after the disk write, the page needs the next scan round to correct itself (measured 0.8 s, up to 5 s in browse state). Tapping back into that row would read `saved = false` → raise the keyboard and ask for the passphrase. The fix is `Scan::remark`, which re-marks the list the page is currently showing from the store and publishes it; `a_save_marks_the_list_the_page_is_already_showing` pins it.

**The list channel must not "drop when full"**: `SCAN` is a capacity-1 slot, and one scan round publishes the list once and then "re-mark after forget" publishes again; the old `try_send` would drop **the newer one**, the page would keep a `*` for a network that no longer exists, and `ScanHistory` would say "the list has not changed" on the next round, never correcting it. It is now a slot where a new value overwrites the old plus a separate wake signal; the wake **must not take the list** (the render loop parks on the wake, and `take()` is the first thing on the next pass). Two tests: `a_value_published_before_the_last_is_taken_replaces_it_rather_than_being_refused`, `the_wake_a_park_waits_on_does_not_take_the_value_it_woke_for`.

### fast_connect

Every stored network carries a `LinkHint { bssid: [u8; 6], channel: u8 }` (`NONE` = unknown). When associating, `Station::begin_connect_hinted` hands it to the driver: `EspStation` overrides to `config_for(credentials, hint)`, `ScanMethod::Fast` + `with_bssid`/`with_channel`, going only to that channel to find that BSSID. **Failure falls back and relearns**: if the hint round fails, `hint.take()` and continue, with a full scan next time; after a successful association, `status().ap` writes the new BSSID/channel back, and only when the value changed. When an AP changes channel or a same-name mesh changes BSSID, the hint is one attempt, not a hard constraint.

## The product page: scan list + 4×4 keyboard

`PageId::Network` has four mutually exclusive states, decided by `NetworkSetup.keyboard`, `LinkStatus.phase`, "is there a confirmation box", and `join_wait` / `setup_wait`:

| State | What is drawn | Gestures |
| --- | --- | --- |
| List | three header rows: `NETWORK` + this device's MAC / `AP <name> ST <phase>` + signal bars / `IP <addr>` + the connected AP's MAC; the list `n-m/8` at the toolbar's left corner, below it 3 rows × 45 px (two lines per row: name on top, that network's own BSSID below; when it is not UTF-8 the name line is the address; an open network has `OPEN` at the right end of the name; a saved network has `*` after the name; signal bars at the right end; the selected row is reversed whole), and at the bottom the toolbar (`LEAVE` with a link, otherwise `SCAN`) | tap a row = select; **a saved row does not raise the keyboard**, the name goes to the network task and the passphrase comes from the store; an **open row** hands over an empty passphrase directly; the rest raise the keyboard. Swipe up/down = slide one row; long press = ask whether to forget; tap the toolbar = disconnect (asks once) or rescan (does not ask). **While there is a link that can be left, taps on rows are never accepted**, long press and swipe as usual (and not while a confirmation box is up either) |
| Typing | the same three header rows (`PSK <draft>` takes the whole row, no local MAC drawn) + a 4 column × 4 row keyboard (keys 80 × 45 px) | keys only: multi-tap cycles candidates, `123`/`#&?` switch layers, Shift, backspace, OK, X, SHOW/HIDE |
| Confirmation box | neither list nor toolbar drawn, only a 256 × 118 px modal: `LEAVE "<name>"?` / `FORGET "<name>"?`, body `THE LINK GOES DOWN` / `THE SAVED KEY IS ERASED`, two answers `KEEP` / verb | only the two answer keys; every other gesture and tap cancels |
| Connecting box | list not drawn, toolbar drawn: the same box, no answer keys, title `JOINING`/`JOINED` + name, body `WAIT FOR THE NETWORK` / `WAIT FOR AN ADDRESS` | toolbar only; `LEAVE` is still the only exit. When a question is up at the same time the question is drawn; not drawn while the keyboard is raised |

Key layout (the `CELLS` table in `apps/iot/crates/app/src/services/network/shape.rs`, not computed indices):

```
1  2  3  | SH
4  5  6  | 123
7  8  9  | <-
X  0  OK | SHOW
```

`1 2 3 / 4 5 6 / 7 8 9` is the block thumbs remember, and for that it is worth leaving two cells empty in the right column. The four keys in the right column are **the same cells on all three layers** (only the labels change per layer).

Geometry writes no magic numbers, it is derived from `core/ui/panel.rs`'s footer: `FOOTER_ROWS = 12`, `CONTENT_BOTTOM = PANEL_ROWS − FOOTER_ROWS = 228`, hence `KEYBOARD_TOP = LIST_TOP = 47`, `KEY_H = (228 − 47)/4 = 45`, `KEY_W = 320/4 = 80`, `LIST_ROW_H = (184 − 47)/3 = 45`, `TOOLBAR_TOP = 184`, `TOOLBAR_H = 44`. The list state and the typing state start at the same y, and the text above does not move when the keyboard rises. Each control's `const _: () = assert!(...)` pins "where the page ends" to the same number.

| Decision | Value | Why |
| --- | --- | --- |
| How the passphrase is shown | masked all stars, a **tail window** capped at 30 glyphs (`+` on the left when overlong); in reveal state the raw characters; `SHOW` doubles as `HIDE` | the just-typed character is at the end, and the one to fix is near the end. A key labelled `SHOW` while showing the passphrase has a label that disagrees with what it does |
| Multi-tap | the first tap goes on screen immediately; the same key, with more than one candidate, tapped again within `MULTITAP_WINDOW_MS = 800` = next candidate; another key/backspace/layer/Shift/timeout = a new character; a single-candidate repeat tap = a new character | the first tap goes up immediately, so typing has no wait; `00` is typeable via the "single-candidate repeat tap" |
| Shift | single tap = one-shot uppercase, double tap within the window = lock, tapping again while locked = release; **belongs to the whole multi-tap run, not the first push** | `Z` is the fourth tap of `9` and `S` the fourth tap of `7`; if it only dropped with the first tap, the letters on taps 3–4 could never be uppercase |
| Tapping a saved row joins with the store's copy | `pick_row` sees "`secured` and a masked saved copy" and drops `JoinRequest::Held(name)` into `DeviceState.join` (no keyboard, the passphrase never passes through the page); the network task looks it up with `SavedNetworks::copy_of(name)`, uses it if found, and on a miss sends `NetworkIntent::NoCopy(name)` so the page raises the keyboard | the store has exactly one owner, the network task; the page can say "which network" but not "what the passphrase is". The worst case for a stale mask is "typed it again", not "joined the wrong network" |
| Where disconnect starts | the toolbar `LEAVE`, tapping it raises a confirmation box, and only the verb answer sets the `leave` latch; `LinkStatus::is_leavable()` = `Connecting`/`Connected` | tapping a connected row is both "this network" and "leave it", and a wrong tap has no way back; the toolbar action is unique and asks once before acting. `is_leavable()` looks only at the phase, since `ap` is only set after a successful association |
| No toolbar in typing state | `shape::Band::hidden` adds a `\|\| draft.keyboard` to `Controls`; the hit-test side reads the same `draft.keyboard` | the toolbar box (y 184–228) and the keyboard's last row (y 182–227) are the same band on the panel; that is drawing something that should not be drawn, not a z-order problem |
| No row taps while connected | `pick_row` returns immediately if `link.is_leavable()` at the top (including `OPEN` rows); long press and swipe do not go through that gate | tapping a row while the link is in flight has two meanings, and disconnect already has one entry point in the toolbar |
| Modal covers the list | `shape::Band` (`Header`/`Content`/`Controls`/`Overlay`, order = draw order) + `page::band`; `view::overlay`'s box is **written** solid with `canvas.fill_rect` | the panel has only one paper = the colour the ground flips to, and a reversed fill flips the text under it to the ground colour; what is missing is solidity, not z-order |
| Failure classes | `NetworkError` → `NOAP` / `AUTH` / `BUSY` / `NAME` / `MEM` / `DRV`; a failure reopens the keyboard automatically and keeps the draft | only the driver enum variants that can be defended are accepted; everything else falls to `Driver`. A wrong passphrase measured `FourWayHandshakeTimeout` → `AUTH`, **37.6 s** from handing over the credential to being rejected (the driver's own four-way handshake timeout) |

The state layer has four invariants: `keyboard ⇒ entry.is_some()` (otherwise the keyboard draws on an empty draft and the whole page hits nothing), `entry.is_some() ⇒ selected.is_some()`, `confirm == Some(Leave) ⇒ link.is_leavable()`, `rescan_wait ⇒ !link.is_leavable()`. `state::tests::reachable::every_state_the_page_can_reach_keeps_its_invariants` starts from the boot state and does a breadth-first walk with the actions the page can really receive (capped at `SWEEP_CAP = 20_000`), checking all four on every new state.

The toolbar's `WAIT` is a cell that cannot be pressed (`Strip::command` returns `None` for `ControlKind::Wait`), and each of the three things it waits on has a clearing point: the worker sends `LinkIntent::Scan` after every scan round whether or not the list changed (`LinkWatch::note_round`), and the page clears `rescan_wait` and, outside `Connecting`, `join_wait` in `note_scan`; a status change still clears through `on_link`; leaving the page (`collapse`) resets all three waits. Clearing `rescan_wait` only on a changed `LinkStatus` is not enough: in browse state every round reports exactly the same status, `deliver`'s dedupe swallows it, and `SCAN` stays on `WAIT` forever. `[test]` `a_scan_round_ends_the_strips_wait`, `a_scan_round_ends_a_join_the_radio_never_reported`.

`TEST` appears only when `Connected` with an address; while `Connecting` the right cell is `WAIT`, because `stack.config_v4()` is still `None` and the page would only get `ERR LINK`. `refused` clears when a new attempt starts (`pick_row` / `scan_now` / `switch_host` / `close_setup` / `leave_link`) and survives leaving the page, since it is still that failure's explanation; `joining()` draws no overlay in setup mode, so a handed-over join cannot cover the setup page.

## A board with no panel: an open AP + a config page
**Touch events are only `Press` / `Drag` / `Tap` (fires on lift) / `Swipe` / `LongPress` / `Ghost`**: the old version stored a short lift in `chamber` and published only after `DOUBLE_CLICK_WINDOW_MS = 250` expired, so every tap was seen 250 ms late. The multi-tap window is left to hardware buttons only (the only way to change pages is a hardware triple-tap). `Tap` carries `at_ms`, and the position is reported at **the press edge**, not the lift coordinates (the panel is coarse and the lift drifts).

**A way to verify without a finger**: the `IOT_PANEL_BENCH` build (`PanelBench` in `bench/replay/mod.rs`, with `state::env`'s `BENCH` making `build_credentials()` return `None`) fires one tap per pass from the render loop, goes through the real `intent::translate` and `INTENT_BUS` ring, and at the panel's own coordinates walks the whole "tap a row → type the passphrase → OK → associate → disconnect → tap back into the saved row → forget → rescan". Reproduce:

```sh
IOT_WIFI_SSID=home IOT_WIFI_PSK=secret IOT_PORT=/dev/cu.usbmodem1422301 \
  moon run iot:flash-panel-typing-s3
```

It proves the state machine and the geometry; **touch feel and the pure black/backlight still need a human tap once**.

## A board with no panel: an open AP + a config page

C6 only has the WS2812 and the Boot key, and `PageId::Network` can be neither seen nor pressed on this board. What makes up for it is a front door: the device starts an **open** access point, DHCP hands out an address, DNS answers **any** name with itself (so the phone's "this network has no internet" probe jumps to the config page by itself), and HTTP serves one config page. The panel's door does not move: S3 is still "panel first, page at the same time".

> 2026-12-10: the old no-JS provisioning page (the `route` module, both `include_str!` HTML files, `/scan`, `/rescan`, `/submit`, `/done`, `/favicon.svg`) is deleted and the device SPA (`apps/iot-ui`) serves the page instead; AP, DNS, scanning and ending setup keep their semantics. The "Protocol" row and the routes paragraph below stay as they were before the deletion; the current route table is in `webui.md`.

| Layer | Location | What it is |
| --- | --- | --- |
| Protocol | `iot-core::provision` (`http` / `dns` / `route` / `scan` / `wire` + two `include_str!` HTML and icons) | request parsing, routing, answers, how names are answered, list JSON; **no allocation anywhere** (form decoding goes into the caller's stack buffer). 53 host tests |
| Device | `iot-app::provision` | four loops: DHCP server / name server / page / `embassy-net` runner |
| Wiring | `iot-app::network`'s `setup_session` | raise the AP, `select` the page and the panel together, hand credentials back to the `JOIN` channel |

Routes: `GET /` (and `/index.html`) serves the page (**with the list inlined**); `GET /scan` serves JSON, answers `503` + `Retry-After: 1` before the first round completes, then `200 []` even with no networks, and both completion answers carry `X-Scan-Generation`; `GET`/`POST /rescan` answers `202` with the current generation and wakes one scan round, **not answering with the previous round's list**; `POST /submit` takes credentials and returns the completion page **inline**; `GET /done` serves the completion page; `GET /favicon.svg` serves the icon and `/favicon.ico` answers `204`; everything else 302s back to `BASE_URL` — the redirect the phone's probe path gets is exactly the answer that delivers the user to the page.

RF: `Station`'s `begin_setup`/`end_setup` become `Config::AccessPointStation(StationConfig::default(), ap)` (**APSTA**, so scanning still runs while the access point is up) and `Config::Station(...)`. The access point's name comes from the board address (`vanling-<last two bytes of MAC>`), not a build constant: the same image flashed to two boards makes two networks in one room. **A board with a screen is always WPA2 + a random 10 characters** (`NO PASS` can make that round open instead), and the only criterion is "can this board show the passphrase to a human"; C6, with no screen, is always open, since that is its only provisioning entry.

**`NO PASS` takes the access point down and raises it again instead of changing security in place**: `[measured]` two runs of the same firmware on 2026-12-11 — switching to open 5.2 s after the access point came up left the page reachable; switching at 0.6 s left the phone showing "connected" while Chrome reported `ERR_ADDRESS_UNREACHABLE`, and not one HTTP request reached the device. Read as the in-place soft-AP restart swallowing whatever the phone was doing at that moment (its join, or its first DHCP Discover), after which Android only retries with backoff — so it sits "connected" with no usable address. Down and up takes the same path as the first entry (`end_setup` back to a station, one scan round, then `begin_setup`): the access point disappears and comes back, so the phone either joins it again or does not see it, never half-joined. `Station::retune_setup` therefore stays but the panel no longer uses it.

### The answer reaches the phone first, then setup mode ends

`provision::serve` returns `Infallible` and races against the panel's path in `setup_session`: **whichever produces a credential first ends setup mode**, the page's path is dropped with the `select`, and the AP and the `Runner` go down together. The credential travels through the existing `JOIN` channel, and `hold`, persistence and `Origin` are all reused.

The page must publish the credential to `JOIN` only **after writing the answer and waiting for the peer's ACK** (`TcpSocket::flush`). Publishing to `JOIN` means the `select` resolves at once and the page future and the AP's `Runner` are dropped together, **with no next `interface.poll`** — bytes written into the socket buffer but not yet on the medium vanish with the stack, and the phone sees a request that never returns. `/submit` therefore inlines the completion page in the 200 rather than 302ing to `/done`: a redirect needs a second request, and the stack that the second request would wait on is already gone.

**Idle exit**: `SETUP_IDLE_MS = 180_000`, timed from when the AP mode comes up and reset on every request the page answers. A board with a screen returns to panel mode on expiry; a board without returns to its saved networks; a board with no screen and no stored network also closes the AP and returns to offline `browsing`. **`/exit` is not done**: there is no place for it on the page, the panel's `LEAVE`/`CLOSE`/`CANCEL` are the same thing more completely stated, and C6's entry is that one press on the splash page.

**Scanning no longer waits for the panel in setup mode**: setup mode's `scan` scans as usual (same pacing), and the pause's third branch uses `wait_for_return` rather than `wait_until_away` when `mode.is_setup()`, so a panel resting on the list does not eat the pause. There is one list slot (`Network::scan`'s `Scan`: `Retained<ApList>` + a generation), but two readers: the render loop `take()`s it, the provisioning page `peek()`s it / reads `generation()`; `/rescan` waits for the generation to advance, because the list alone cannot say whether the round ran or is the one from before.

### Connections and buffers: four traps that fail silently

- **One socket is one connection, and a phone has more than one**: with `Connection: close` every fetch is a new connection, and the phone also has connectivity probes, `mmtls` and preconnects in the background. On the S3 the device page runs `PAGE_SOCKETS = 13` (esp-idf's captive portal example uses the same) and `STA_PAGE_SOCKETS = 6` (the browser's per-host limit); the C6 takes 3/3 with a 128 KiB heap and a socket at about 14 KB (four segments); `SETUP_SOCKETS = 3 + PAGE_SOCKETS`. When the (N+1)-th SYN finds no listener the stack replies RST outright and the application layer never sees it.
- **One accept → answer loop per socket** (`join_array`): while one answers, the others keep listening. The old serial implementation used `armable`/`can_recv` to pick among held sockets, so nothing was listening while it answered and new SYNs were dropped.
- **Only `with_timeout` can deliver a read timeout, and a socket timeout must not be used**: `embassy-net`'s `read` has none, and `smoltcp::set_timeout` counts from `remote_last_ts`, which every received packet refreshes, so an idle keep-alive expires, aborts and RSTs the peer. `[measured]` thirteen preconnects were put into `Closed` 9,997 ms after the accept, and in a slow window a 3,687 B answer could not finish 10 s and became `ERR_CONNECTION_RESET`. Request reads are therefore wrapped in `embassy_time::with_timeout`: 10 s for the first request on the AP host (`[measured]` Chrome preconnects while the address is typed and sent the request 2.9 s later; the 3 s close killed that socket and the phone reported `ERR_EMPTY_RESPONSE`), 3 s on the station (`[measured]` 1 s closed requests that had already connected during a burst) and 2 s idle afterwards (longer than the SPA's 1.2 s `/state` poll); expiry ends through `close()` + `flush()`'s FIN rather than a RST, and a peer that stops ACKing is bounded by `ANSWER_BUDGET = 30 s` around the whole answer. `KEEP_ALIVE_REQUESTS = 8` only stops a client that never stops asking; recycling belongs to the idle timeout. **No pipelining support**: a second request in the same segment is dropped with the buffer.
- **`abort()` right after answering loses bytes the phone has not read yet via RST**: `close()` + `flush()` only waits until its own FIN is ACKed; if `abort()` follows immediately while `remote_endpoint` is still set, the stack sends RST, the peer kernel discards bytes in the receive queue the application has not read, and the browser reports `ERR_CONNECTION_RESET`. `close::settle` now gives `flush` `DRAIN_BUDGET = 1 s` (aborting with unacknowledged bytes is a truncation, and the old 10 s let a connection that could not finish own its slot too long), then waits `FIN_BUDGET = 500 ms` for the peer's FIN, and only aborts a socket still mid-FIN-exchange, leaving a debug log. `send` returning `Ok(0)` must log `an answer stopped N B short`, otherwise a peer reset mid-flight is silent.

**`REQUEST_BYTES = 2,048`**: Chrome on Android's request headers (UA + client hints + `sec-fetch-*`) are 700–1000 B; at 768 B requests that did not fit were closed silently, and the phone side saw "spin, blank page, refresh and it is fine again". This buffer lives in the setup-mode future (on the heap), not on the main stack.

**One refresh opens one connection**: the icon is inlined as a `data:` URI and the first-screen list is inlined into the document (the `route::SEED_AT` slot, into which `network.scan.peek()`'s JSON is written at send time, with `Content-Length` computed live by `page_len(aps)`; both the header and body halves have tests). The page no longer wakes a scan on every `/scan`: the setup-mode AP is APSTA and a per-channel scan interrupts clients; only pressing "rescan" goes through `POST /rescan`. **The current SPA follows the same rule**: on 2026-12-11 it briefly rescanned on mount, taking the radio off the AP's channel as the page opened; the list is now scanned before the AP comes up, and opening the page only runs `GET /scan`.

**After submit the AP stays up 2 seconds longer** (`LEAVE_GRACE`): from the answer to the AP going down was originally only 68 ms, but an ACK only means the phone's kernel took the bytes, not that the browser drew them. `page()` waits 2 s before `JOIN.publish`, then `pending().await`, and another submit press in those 2 s will not push a second credential.

### Compared with ESP-IDF's provisioning

| Thing | ESP-IDF | This device | Cost |
| --- | --- | --- | --- |
| When service stops | stops only **after connecting**, letting the client read status | **stops as soon as the credential arrives** (first in the `select` wins) | on a wrong passphrase the phone is kicked off the AP, and the device has to re-enter setup mode on its own |
| How to scan under SoftAP | the docs warn that a per-channel scan interrupts clients and offer a channel-grouped scan (`[as-reported]`, difference not reproduced) | per-channel scan (APSTA) | the phone did not drop in several bench rounds; the page no longer scans on its own |
| How credentials travel | protocomm session + PoP + encryption | plaintext form; a board with a screen has a WPA2 AP | a client on the same AP can still read the form and change a credential for the device; a board without a screen can only be open |

## Setup mode: two frontends, one open at a time

Setup mode is a mode that is visible on the panel and can be left. The **two frontends** are `SetupHost::Panel` and `SetupHost::AccessPoint`, only one open at a time; `setup_session` shares `pick`, `ScanHistory`, the list, the page and `JOIN`/`FORGET`/`CANCEL` across both, and `SetupHost` only decides which one is open now — splitting them into two paths would make "switch back" a second implementation.

| Thing | Rule |
| --- | --- |
| A board with a screen enters setup mode | the panel frontend first (`SetupHost::Panel`), the AP not raised |
| Want to switch to the phone | the toolbar's right cell `AP`: the AP comes up and the list is covered by the box; `CLOSE` or `PANEL` returns to the panel frontend |
| A board with no screen (C6) | reset + hold BOOT on the splash page enters `SetupHost::AccessPoint`; booting with no credentials is **offline**, no scanning and no AP broadcast |
| AP passphrase | a board with a screen gets WPA2 + a random 10 characters each time it enters (not remembered), including from the splash entry; `NO PASS` takes the access point down and raises it open, for that round only; C6 is always open |
| Nobody looks at the page | after 3 minutes with no page request, the AP is torn down and the panel returns |
| Touch is broken | in setup mode, a long press of Boot on any page = switch frontend |

- **The passphrase is generated and held by the station**: `begin_setup(ssid, secured)` says once and for all which kind to open, `status()` reads back `setup_password`, and the log records only the length, never the value. `SetupPass` is a fixed-length narrow type (`[u8; 10]`), not an `Ssid` — the link status copies one every window. The alphabet drops `0/o/1/l` (31 symbols × 10 ≈ 49.5 bit).
- **`CLOSE` and `CANCEL` are not the same thing**: `CLOSE` only tears down the AP and returns to the panel frontend; `CANCEL` leaves setup mode and goes back to joining stored networks, and is drawn only when there is a way back (`NetworkMode::is_cancellable()`). With no way back, the panel frontend's left cell becomes `SCAN`, and the access-point frontend is just `PANEL`.
- **Requests carry which frontend they were sent from**: `NetworkCommand::{LeaveSetup, SwitchHost, SetupOpen} { from: SetupHost }`, and each frontend's loop only accepts the ones `applies_to(its own frontend)`. `NetworkCommand` is a `Signal`; raising the AP takes about 1 s, and another tap in that time would let a stale request be read by the next frontend — the channel itself does not remember which frontend it was sent to.
- **Each scan round must write the frontend back**: `scan` publishes `station.status().with_mode(mode)`. If it publishes only `LinkStatus { setup: true, ..station.status() }` after scanning, the station status does not know which frontend it is on, `front` falls back to the default `Panel`, and the box closes itself once per scan round. All four publish sites go through `with_mode(front, cancellable)`.
- **Leaving a link returns to the panel frontend, not the phone frontend**: the panel's `LEAVE` returns to the build's starting frontend (screen = panel; no screen = AP), and a rejected credential leaves the current frontend.
- **`LEAVE` does not write the destination**: with a link, that cell used to be written `SETUP`, hiding the cost that "entering setup mode means leaving this link"; it now says `LEAVE`, the box asks `LEAVE "<name>"?` with body `THE LINK GOES DOWN`. Switching frontends still writes the destination (`AP`/`PANEL`).

**Light language for boards with no screen** (`DeviceState::link_notice`, blink curves in `NoticeKind::light_at`, effective only on boards with "radio, no screen"): priority is **one-shot notice > AP provisioning mode > connection attempt with unsaved credentials > page light**.

| State | Light |
| --- | --- |
| Never provisioned (after the splash ends) | amber blink 3× (160/160 ms), then the page light |
| AP up, waiting for the phone | blue slow breathing (2 s) |
| Unsaved credentials associating / waiting for an address | blue fast breathing (0.8 s) |
| Association succeeded | green blink 3× (100/100 ms) |
| Failure: no AP found (`NotFound`) | amber blink 3× |
| Failure: passphrase rejected etc. | red blink 3× (120/120 ms) |
| Provisioned online / temporarily offline | unchanged, the page light; an outage is announced only once |

Success/failure fires only on the tick where the phase jumps; `outage_announced` idempotently locks out one outage and unlocks on `Connected`. Automatic reconnect of saved credentials (`saved == true`) never shows the blue "connecting". **Light language is timed by the wall clock, not by frame count**: association occupies the executor for hundreds of milliseconds, and catch-up frames once compressed three 100 ms green blinks into 19 ms.

## Splash page and entry

Both boards draw a **1.5 s** splash page at boot, and only holding Boot enters setup mode. `SPLASH_MS = 1_500` (the long-press threshold is 600 ms, which still fits one complete hold); the window is "**begin** holding within 1.5 s", not finish. The criterion is that the press instant is inside the window: if the clock expires while the finger is still down (`InputSource::held()`), it waits for release before closing. `Splash` is not in the cycle, `next_page(Splash)` returns `Ambient`, and the only exit is `BusinessIntent::Navigation(NavigationIntent::SplashOver)`.

- **No link is built during the splash**: `link()` first waits for `NetworkCommand::SplashOver`, and no `joining`/`leaving` appears in the window. If setup was requested it goes straight to `SetupHost::AccessPoint` and does not associate at all.
- **The landing point is `boot_page`, unless requested**: `SplashOver` reads `setup_requested`; if requested and this board has networking, it lands on `Network`, otherwise on `boot_page`. The splash itself does not change `state.page`.
- **No credentials = usable offline**: when `first_saved()` is empty, `browsing()` catches the device — it scans only while `PAGE.shows(PageId::Network)`, stops when the page leaves, and only `hold`s when `JOIN` arrives (persisting only then). It does not enter setup mode automatically or raise an AP; the panel page still has its two cells (`SCAN | AP`), and only tapping `AP` raises the AP. C6 has no panel, so provisioning still means reset then hold BOOT on the splash.

## Features and layering

`wifi` is a **component feature (module axis)**, one module per file in `iot-bsp-esp`, gated in exactly one place in `components/mod.rs`; both boards' board features aggregate it. `iot-core` has zero cfg, and capability is injected at the composition point (`HasWifi`). `components/wifi.rs` only takes `peripherals::WIFI` and the driver types, and compiles for both chips.

- **`take_wifi()` must not be done in `Board::new`**: the driver's start needs the scheduler already running (`esp_rtos::start()` in the app entry), so what the board hands out is **the peripheral**, not the station.
- **`Station`'s methods return `impl Future` via RPITIT, not `+ Send`**: the network worker is a task on the core 0 executor, started by the local `Spawner` (which accepts non-`Send` futures). `Speaker` needs `Send` because its feed is on a separate high-priority executor.
- **`take_wifi()` is written once in each board's board module**, and the `esp-radio` blob is chosen by the board feature (`esp-radio/esp32s3` / `esp-radio/esp32c6`); `esp-alloc`'s chip feature moved from the `radio` component feature to the chip feature (`esp-alloc?/<chip>`), because only the chip feature knows "which part is being compiled". `scripts/iot-feature-check.sh` compiles this combination once per chip.
- `iot-chip-esp`'s two chip features each forward five chip features (`esp-hal` / `esp-rtos` / `esp-println` / `esp-backtrace` / `esp-bootloader-esp-idf`), and the console is a separate axis (`console-auto` / `console-uart`). Any build **without the app present** must write these out itself, or it dies in someone else's build script.

## Probes and reproduction

`wifi-probe` exists for both chips, and credentials are **build-time input** (`option_env!` reads `IOT_WIFI_SSID` / `IOT_WIFI_PSK`, both names in `scripts/iot-xtensa.sh`'s `FORWARDED_ENV`; the host test `build_env.rs` fails when a name "was read but not forwarded"):

```sh
IOT_WIFI_SSID=home IOT_WIFI_PSK=secret moon run iot:probe-wifi-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-wifi-s3
```

It still runs without the variables set; it just says "this build did not tell me to connect to anything" — which is the answer to "does scanning work at all", and does not pretend to be a connection test. The C6 one uses a **normal reset** rather than `-a watchdog-reset` (reason in `@/development/iot/flashing.en.md`).
