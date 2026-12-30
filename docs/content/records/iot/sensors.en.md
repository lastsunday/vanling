+++
title = "I²C sensors, the Env page and RTC setting"
description = "BMP180, DS3231, PCF8591 and DHT12 on the shared 100 kHz product bus: four drivers, a 2 s polling worker, 12 physical slots, the Env page and Web availability states, and full DS3231 date/time writes with OSF clearing and readback verification; bench measurements and open items."
weight = 86
sort_by = "weight"

[extra]
source_file_hash = "0e77dd55e745032a6e75a718e43d184a0b5bbd45"
translated_at = "2026-12-30T16:03:11Z"
+++

<!-- doc-audience: ai -->

# I²C sensors, the Env page and RTC setting

Drivers, board wiring, the polling worker, the device Env page and Web control for the four bench I²C modules. Drivers live in `crates/bsp-esp/src/components/`, shared-bus wiring in `crates/bsp-esp/src/boards/lckfb_szpi_esp32s3/sensors.rs`, and the worker in `crates/app/src/runtime/workers/sensors.rs`.

## Bus, addresses and multiplicity limits

| Module | Address | Limit | Notes |
| --- | --- | ---: | --- |
| BMP180 | `0x77`, `0x76` | 2 | Pressure/temperature, chip ID `0x55`; both slots are polled |
| DS3231 | `0x68` | 1 | RTC, BCD time + temperature; clock only, never mixed into ambient temperature |
| PCF8591 | `0x48`..`0x4F` | 8 | 8-bit ADC + DAC, standard-mode part |
| DHT12 | `0x5C` | 1 | Temperature/humidity, 5-byte burst read (does not collide with DHT20 at `0x38`) |

- **One shared product bus, no second I²C instance**: when the S3 product feature enables `sensors`, `I2C_FREQ_HZ = 100_000`; builds without sensors keep 400 kHz. `Board::new` attaches `SensorSet` to the product's shared `I2C0/GPIO1/GPIO2` bus; `new_sensor_only()` is only for the standalone probe. PCF8591 is only guaranteed in standard mode, so the whole bus runs at 100 kHz instead of switching speed at runtime or adding a mux. Existing product I²C parts still come up at 100 kHz (below).
- **Fixed-address limits**: one DHT12 and one DS3231 per bus; at most two BMP180 (`0x76/0x77`) and eight PCF8591 (`0x48..0x4F`). More than that, or duplicate fixed addresses, needs an I²C mux or a second bus, not part of this round.
- **Power modules from 3.3 V**: breakouts often carry 5 V pull-ups, which pull SDA/SCL above the S3's 3.3 V I²C level.
- Each driver has one Cargo feature plus the aggregate `sensors`; the `lckfb-szpi-esp32s3` product feature pulls in `sensors`. `sensor-probe` is a standalone bin with `required-features = ["lckfb-szpi-esp32s3", "sensors"]`, checked separately by `check-s3` and built by `probe-sensor-s3`.

## Drivers and protocol traps

### PCF8591

The low two bits of the control byte select `AIN0..AIN3`; `write_dac` sends `0x40` + value. Reading a channel is a **single-byte read that first returns the previous conversion result** while starting the current one; the chip needs about 100 µs, so the driver writes the channel, reads 1 byte and discards it, waits 1 ms, then reads 1 byte for the value. Tests pin the control-byte write, the two single-byte reads and the discarded first byte. `SelfCheck` only writes the channel control byte and does not depend on read timing. The product only reads the channel and never treats unwired ADC counts as valid environment data: with a PCF online the Web availability is "hardware present but no valid data", and the Env page says the chip is online while channels are unconfigured.

### DS3231

`read_time` validates BCD ranges, 12-hour AM/PM and full calendar dates (including leap years); the century bit covers `2100+`; `set_time` writes the same format back. The status register `OSF` set means the oscillator has stopped; polling marks it `Invalid` and never treats the time as a trustworthy calendar, and Web availability says "present but invalid". Temperature returns hundredths of a degree Celsius at `0.25 °C` resolution as a driver capability only; the Env page does not show it as ambient temperature.

### DHT12

Reads 5 bytes from `0x00`: humidity integer + tenths, temperature integer + tenths, checksum (sum of the first four bytes). The temperature sign is bit 7 of byte 2 and applies to the whole value; a checksum failure or bad format/range marks `Invalid`, while a bus error marks `Fault` and becomes `Absent` after two consecutive failures. Reads must be at least 2 seconds apart; the worker polls every 2 seconds, and the probe waits 2 seconds before its first loop because bring-up already read once.

### BMP180

`init` reads chip ID (`0x55`) and the 22-byte calibration block, defaulting to standard oversampling; `read` uses the datasheet integer compensation, with a test covering the datasheet example (`150` = `15.0 °C`, `69964 Pa`). Product polling must reuse the same initialized instance: constructing a fresh `Bmp180` loses calibration and returns `Uncalibrated`; the first product bring-up showed `0x77` as `absent` for this reason and recovered `ready` after the instance was retained. A slot whose init fails stays `Absent` and retries every poll, so hot-plug can recover without a reboot.

## Polling, states and shared model

- `SensorSet::poll()` reads 12 physical slots each time (2×BMP180 + DHT12 + DS3231 + 8×PCF8591). Missing slots stay `Absent` in the list and keep being retried, so reinserting a module needs no reboot. State transitions only log one `[SENSOR] ...` line when `Absent/Ready/Invalid/Fault` changes.
- `sensor_task` owns all blocking I²C calls: it publishes one snapshot at startup, then calls `poll()` every 2 seconds and sends `SystemIntent::Sensors(SensorSnapshot)`; pages and the coordinator never touch I²C. RTC writes arrive through a one-slot `SensorClock` channel handled serially by the worker, so a write never blocks the coordinator; the worker publishes `Saving/Confirmed/Failed` via `SystemIntent::ClockWrite` so the page reports the result instead of only logging it.
- `SensorSnapshot` holds `SensorEntry` records: `kind/address/state/[u8;8]` is 11 bytes, at most 12 entries. Packing keeps the `Intent` ring inside the audio capture window budget (see `packed_entries_keep_the_intent_ring_inside_its_budget`).
- Web state exposes `env_availability` / `clock_availability`: `0` unsupported, `1` board supports it but no hardware, `2` hardware present but invalid/no valid data, `3` valid; it also carries full `clock_year/month/date/hour/minute/second` (local time using `timezone_minutes`), `timezone_minutes` (default `480`) and `clock_write` (`0/1/2/3` idle/saving/confirmed/failed). `env_sensors` lists non-`Absent` environment slots by physical source (`kind/address/state` plus applicable `temperature_c10/humidity_rh_x10/pressure_pa`, without DS3231 or raw PCF ADC), and reading changes also drive the diff. `sensors` is a JSON field group (`FIELD_SENSORS = 1 << 19`) and diffs as a whole.
- The device Env page scrolls through Temperature, Humidity, Pressure and ADC only, one row per physical slot with chip name + address and its own state/value; multiple sources for one quantity are listed separately, never averaged or overwritten. `Absent` slots are hidden by default; the in-page "show missing slots" toggle only flips local view state (off by default, not persisted, not synced), and when on lists all physical slots with "No hardware" for missing rows. Present-but-invalid/fault slots remain visible in both modes; DS3231 is not an environment slot and appears only on the Clock page.
- The Clock page is a separate device scroll page showing local date/time, `UTC±HH:MM`, RTC availability (ready/invalid/unsupported/no hardware) and the write result (idle/saving/confirmed/failed). Timezone prev/next buttons step by 15 minutes and work without an RTC; `Date`/`Time` buttons reuse the existing Picker dialog (month grid or date wheels, plus time wheels), where `OK` only updates the local draft and `Cancel` discards it, and writing converts that draft to UTC; without an RTC the picker and timezone still work but the write button is disabled with a no-hardware note.
- Web integration: the device card's feature-area sections show Environment and Clock according to availability (`1` no hardware, `2` invalid, `3` ready); clicking opens the inline `EnvironmentPanel`/`ClockPanel`, with pinning, collapsing and reordering. `EnvironmentPanel` shows fixed physical slots grouped by Temperature/Humidity/Pressure/ADC by default hiding `Absent` rows; the missing-slot checkbox is component-local state. There is no Open Env page button; the list view keeps read-only capability badges and no longer offers Env/Clock modal entries.

## Clock display and setting

- Fixed UTC offset `UtcOffset` covers `-720..=840` minutes in 15-minute steps, default `+480` (`UTC+08:00`); there are no IANA zones or daylight-saving rules. `CivilTime::valid()` and BSP `set_clock()` both validate month, month length and leap years.
- Device internals and the RTC/DS3231 always store UTC; display and calendar input convert through `CivilTime::to_utc`/`from_utc` using the device offset, so changing timezone changes display only. Footer/local clock, Web `clock_*` fields and device/Web pages share the same offset. RTC local wall values written by old firmware are reinterpreted as UTC after upgrade and need one user re-sync.
- Timezone is stored in the existing credentials store (version 2, still reading v1 and defaulting missing timezone to `480`), adding no partition or dependency. Web `{"op":"timezone","minutes":...}` and the device Clock page emit `SystemIntent::SetTimezone`, persisted through `NetworkCommand::SetTimezone`.
- A valid RTC is authoritative; SNTP is only a fallback when there is no valid RTC and no pending manual write, so it never overwrites a manual RTC. Write path: Web local date/time → `{"op":"clock", ...}` converted to UTC using state timezone → `SystemIntent::SetClock(CivilTime)` → `SystemCommand::SetClock` → one-slot `SensorClock` channel → sensor worker → BSP `SensorSet::set_clock()`. BSP writes the full date/time (including weekday), clears `OSF` and reads back; the worker publishes `Confirmed/Failed` via `SystemIntent::ClockWrite`. `SystemService` rejects invalid `CivilTime`.
- Web `ClockPanel` shows local date/time and availability; timezone selection/save is separate from time writing with its own feedback; timezone saving is allowed without an RTC while time writing is disabled. "Use current time" converts the browser instant using the device timezone into the local time input.

## Bench measurements and current state

Rerun on 2026-12-30 with the four external modules attached (S3 product target, shared 100 kHz bus):

- **Standalone probe baseline**: scan found `0x18 0x19 0x38 0x41 0x48 0x57 0x5C 0x68 0x6A 0x77`; repeated reads gave `bmp180 temp=19.1C pressure=100726..100732Pa`, `ds3231 time=2000-01-01 02:34:48 weekday=1`, `pcf8591 ain0..3=128`, `dht12 temp=19.3C humidity=37.0%`.
- **Product firmware boot**: the first `[SENSOR]` poll logged `Bmp180 0x77 ready`, `0x76 absent`, `Dht12 0x5C ready`, `Ds3231 0x68 invalid` (`OSF` set), `Pcf8591 0x48 ready`, `0x49..0x4F absent`; Wi-Fi joined, `/api/v1/hello` and `/api/v1/state` answered, no panic. The initial BMP180 `0x77` failure was the fresh-instance calibration bug above; after the fix it stays `ready`.
- **Web state**: `env_availability = 3`; `env_sensors` lists `kind=0,address=0x77,state=1,temperature_c10=188,pressure_pa=100733`, `kind=1,address=0x5C,state=1,temperature_c10=188,humidity_rh_x10=387`, and `kind=3,address=0x48,state=1`; DS3231 and raw PCF ADC are not in `env_sensors`. `clock_availability` moved from `2` before the clock write to `3` after it.
- **Inline panels in the device-served page** (headless Chromium against the SPA actually served by the device): the feature area showed `Environment · online` and `Clock · online`; clicking Environment rendered grouped readings directly: Temperature `BMP180 0x77 18.8 °C`, `DHT12 0x5C 18.8 °C`; Humidity `DHT12 0x5C 39.1 %`; Pressure `BMP180 0x77 1007.3 hPa`; ADC `PCF8591 0x48 芯片在线 / 通道未配置`. There is no "Open Env page" button, only the section heading pin/collapse controls. The Clock section showed `2027-03-01 12:37:18 · online`, a `datetime-local` input, "Use current time" and "Set time".
- **DS3231 write and readback**: `POST /api/v1/action` `op=clock` rejected `2027-02-29` and `2027-02-30` (HTTP 400) and accepted leap day `2028-02-29`; writing `2027-03-01 12:34:56` logged `[SENSOR] Ds3231 0x68 ready`, state read back the date/time and kept ticking, and `OSF` was cleared. After a reset the first poll still logged `Ds3231 0x68 ready`; the time persisted and advanced (e.g. `2027-03-01 12:35:19`). Writing `2028-02-29 12:00:00` from the Web Clock panel read back `2028-02-29 12:00:02 · online`; submitting an empty input showed "invalid date/time"; "Use current time" then wrote and read back `2026-12-30 21:08:51`.

**Unverified items / limits**:

- No module was physically unplugged/replugged in this run, so the physical hot-plug `absent/ready` transition logs were not directly observed on the bench; the polling retry path and mock/unit tests exist, but reflashing is not hot-plug evidence.
- PCF8591 inputs have no known voltage source, so `128` is neither calibration nor proof of channel switching; Web/Env only shows "chip online / channels unconfigured".
- BMP180, DS3231 and DHT12 temperature/humidity/pressure were not compared against an independent calibrated instrument; DS3231 temperature is not mixed into ambient temperature.
- Duplicate fixed addresses (multiple DHT12/DS3231) need an I²C mux or a second bus and are not supported in this round.
- Timezone persistence, Clock-page local-time writing and the Env missing-slot toggle have not yet been physically validated on the latest S3 firmware; only host unit/UI/compile checks passed in this round.
- Fixed offsets do not support DST; old RTC local wall values have no recoverable timezone and are reinterpreted as UTC after upgrade, requiring one re-sync.
- Missing-slot mode is local view state: not persisted, not device configuration, not synced.

## Running and checks

```sh
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:flash-probe-sensor-s3
IOT_PORT=/dev/cu.usbmodem1422301 moon run iot:tool -- log s3 --secs 10 --idle 8 --out /tmp/sensor-probe.log
```

`IOT_PORT` is mandatory when both boards are attached. `probe-sensor-s3` only compiles, it does not flash; `check-s3` checks `sensor-probe`'s feature set separately. Host side: `moon run iot:test-bsp` includes the four new features, and `moon run iot:check-features` lists the four components in `HOST_COMPONENTS`; product/UI verification commands are in `apps/iot/moon.yml`.
