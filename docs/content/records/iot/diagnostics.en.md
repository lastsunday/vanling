+++
title = "On-chip Diagnostics Record"
description = "Chip temperature, CPU load estimate, reset reason, consecutive crashed boots, S3 second-core stack peak and chip revision; hardware readings and threshold calibration."
weight = 73
sort_by = "weight"
[extra]
source_file_hash = "1d6f1653975d81a34a81a8c670241fb087207814"
translated_at = "2026-12-24T18:21:59Z"
+++

<!-- doc-audience: ai -->

# On-chip Diagnostics Record

On-chip diagnostics in `apps/iot` and `apps/iot-ui`: data sources, hardware readings, threshold calibration and limits. **AI-produced, not reviewed by a human** — see the [parent note](@/records/_index.en.md).

Each judgement is marked with its basis: **`[test]`** a matching unit test exists, **`[measured]`** a measurement with a way to reproduce, **`[as-reported]`** not reproduced, kept only as a trace.

## Integrated chip capabilities only

No external parts, no ADC/GPIO changes and no voltage divider, so there is **no voltage field**, and no pin reading is used to invent one. Temperature is labelled only as "chip temperature" and explicitly described as an internal chip sensor, never as ambient temperature. CPU load is an estimate from the coordinator loop, shown but never used for alerts. Missing fields or older firmware without the capability render as `—`, not `0`.

## Data path and boundaries

- `apps/iot/crates/core/src/diagnostics.rs`: cross-chip model `ChipDiagnostics`, `ChipRevision`, `StackPeak`, `ResetReason` (stable codes `0..6`: unknown/power-on/software/watchdog/brown-out/deep-sleep/other), `tenths_from_celsius()` and `LoadWindow`.
- `apps/iot/crates/chip-esp/src/diagnostics.rs`: on C6, `ChipDiagnosticsSampler` uses `esp_hal::tsens` (`Config::default().with_range(MeasurementRange::Plus20To100C)`) and accepts only the calibrated `to_celsius()` result, returning `None` when calibration is absent; it never calls `to_uncalibrated_celsius()`. On S3, `TemperatureSensor::new` keeps the peripheral/clock guards alive and configures the range DAC, but each sample first re-enables the TSENS clock and power through `SENS`, waits 20k TSENS clock cycles to settle, then polls `sar_tsens_ready` with a 10 ms timeout and returns `None` on timeout; Wi-Fi PHY init clears the TSENS power bits through `phy_xpd_tsens()`, and `esp-hal` 1.3.0's S3 `get_temperature()` waits on that bit without a timeout. Calibration comes from `esp_hal::efuse::temperature_sensor_calibration()`, and conversion uses the Plus20To100C formula (`raw * 0.4386 + 27.88 - 20.52 - calibration / 10`). Revision comes from `esp_hal::efuse::chip_revision()`, S3 reuses the second-core stack peak while C6 returns `None`, and reset reason / consecutive crashed boots come from `boot.rs` values saved after `note_boot()`.
- `apps/iot/crates/bsp-esp`: `TSENS` wiring and `HasDiagnostics` live only in the board modules; business code touches no pins or peripherals.
- `apps/iot/crates/app`: `WebSystem` samples every 2 s into `DeviceState.diagnostics`; `WebHealth` writes diagnostics into the `health` JSON with optional fields allowed to be `null`, and the worst-case buffer is `STATE_BYTES = 1920`. CPU load is measured by the coordinator loop over one-second windows using elapsed wall time.
- `apps/iot-ui`: `temperatureC10` is an integer number of tenths of a degree Celsius, rendered as `42.7 °C`; with older firmware the Monitor hides the curves while System and Overview still show diagnostics rows/cards and fall back to `—`.

## Hardware readings

Build fingerprint: the uncommitted 2026-12-25 working tree based on `8bcb9de7` (with the S3 TSENS re-power and timeout fix), flashed separately to S3 and C6 and read from the LAN `/api/v1/state` (hardware identifiers are not written into the repository).

| Board and scenario | Reading |
| --- | --- |
| S3 three consecutive resets | Every boot log showed `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start` and `[WATCHDOG] the first frame was shown and the network path settled; this boot is healthy` at about 2.98 s, with no 5 s watchdog reset |
| S3 Menu page idle for 18–23 s | Temperature **43.4 → 47.3 °C**; CPU load **1–5%**; second-core stack **3328 / 8192 B**; revision **0.2** |
| S3 Camera page for 60 s (2026-12-22 working tree) | Temperature **46.4 → 47.3 °C**; CPU load rose to **28–33%** after entering; second-core stack stayed **3328 / 8192 B** |
| S3 watchdog reset check (2026-12-22 working tree) | Manual `watchdog-reset` gave `resetReason=3`, `crashedBoots=1`; a normal software reboot restored `resetReason=2`, `crashedBoots=0` |
| C6 boot (headless) | Log showed `[BOOT] reset reason Some(CoreUsbUart) (6); 0 crashed boot(s) in a row; Normal start` and healthy at about 2.1 s; API `resetReason=6`, `crashedBoots=0`, `stackUsed=null`, `stackTotal=null` |
| C6 idle 43 s after boot | Temperature **62.0 °C**; CPU load **9%**; revision **0.2** |

This C6 board has only WS2812 and the Boot button and no product load path, so there is no C6 loaded thermal reading. The C6 idle chip temperature is about 15 °C above S3; that is a measured fact for this board and does not imply ambient temperature.

## Threshold calibration

The UI thresholds remain **70.0 °C warning** and **85.0 °C critical** (`CHIP_TEMP_WARN_C10 = 700`, `CHIP_TEMP_CRITICAL_C10 = 850`).

- The highest measured normal idle temperature is C6's 62.0 °C, 8.0 °C below warning and 23.0 °C below critical; the S3 loaded peak is 47.3 °C, 22.7 °C below warning. Current readings do not cause false alerts.
- These are UI warning tiers, not a vendor junction-temperature limit; the CPU load estimate does not participate in alerts.
- Not measured: C6 loaded temperature rise and the difference between ambient and internal readings. If C6 approaches the warning line at higher ambient temperature, measure before changing the threshold.

## Tests and reproduction

- `[test]` `core/src/diagnostics.rs` covers reset-code round trips, temperature rounding and the load window; `shared/snapshot/web/tests.rs` covers diagnostics JSON, `null` values, diff and worst-case buffering; UI `deviceHealth.spec.ts` covers the 70/85 tiers and that CPU load raises no alert, while `deviceOverview.spec.tsx`, `monitorPanel.spec.tsx`, `systemPanel.spec.tsx` and `telemetry.spec.ts` cover missing fields as `—` and the curves.
- `[measured]` `moon run iot:check-s3`, `check-c6`, `check-host`, `check-features`, `iot:test`, `iot:test-nopage`; `moon run iot-ui:typecheck`, `iot-ui:test`, `iot-ui:build`. Flashing and state-reading commands are in the [flashing doc](@/development/iot/flashing.en.md); reading `/api/v1/state` needs the device's own `X-Device-Key`.
