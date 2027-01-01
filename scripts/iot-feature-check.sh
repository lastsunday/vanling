#!/usr/bin/env bash
# Checks that every component and virtual component builds on its own.
#
# `features.md` rule 5 requires every feature subset to compile, and the rule was
# written down without anything enforcing it: a virtual component that reaches for
# a part its own feature list does not name still compiles as long as every board
# feature happens to enable both. That is how `screen` was found importing
# the backlight while not depending on it — a class of defect the documented
# builds cannot see, because a board feature is by construction the union of the
# things a board wires.
#
# So each feature is checked alone rather than in combination. The split follows
# what the crate can build: the four pure `embedded-hal` components check on the
# host, and everything that reaches for `esp-hal` checks against the bare-metal
# target through iot-xtensa.sh. `cargo hack --feature-powerset` is the general
# answer but is not in the devshell; this is the subset that actually matters here,
# and it needs no new dependency.
#
# Board features are not listed: each is built by check-c6 / check-s3 already.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BSP="iot-bsp-esp"
TARGET="xtensa-esp32s3-none-elf"
C6_TARGET="riscv32imac-unknown-none-elf"

# Pure `embedded-hal` drivers: no chip HAL, so the host builds them.
HOST_COMPONENTS=(pca9557 qmi8658 es7210 es8311 ft6336 gc2145 bmp180 ds3231 pcf8591 dht12)

# Everything that needs `esp-hal`, and therefore the bare-metal target. The chip
# feature is what the board features normally contribute; named here so each
# subset can stand on its own.
CHIP_COMPONENTS=(
  "backlight"
  "button"
  "ws2812"
  "st7789"
  "screen"
  "audio"
  "audio-out"
  "camera"
  "sdcard"
  # The radio, alone. Four things make it the case rule 5 exists for: it reaches into
  # the chip layer (`iot-chip-esp?/radio`, which is the driver's heap), so a build
  # listing only `wifi` proves the component names the heap itself rather than
  # relying on a board that happens to enable both; its blob is per-chip, so the
  # feature the board would normally contribute has to be named here too; the chip
  # layer it reaches is per-chip, so *that* has to be named too; and it is the first
  # component to reach a crate (`iot-chip-esp`) that pulls in `esp-println`, whose
  # build script fails unless both a chip and a console are named — which an image
  # normally does on the app's behalf.
  "wifi,esp-hal/esp32s3,esp-radio/esp32s3,esp-bootloader-esp-idf/esp32s3,iot-chip-esp/esp32s3,iot-chip-esp/console-auto"
)

# The radio is the one component that reaches a part's memory layout as well as its
# blob: the heap it hands the driver comes out of a region only some parts have, so a
# build that checks one part's wiring has checked half of what the component assumes.
# Named per chip rather than per feature because only this one is per chip.
C6_COMPONENTS=(
  "wifi,esp-hal/esp32c6,esp-radio/esp32c6,esp-bootloader-esp-idf/esp32c6,iot-chip-esp/esp32c6,iot-chip-esp/console-auto"
)

failed=()

for component in "${HOST_COMPONENTS[@]}"; do
  if (cd "$ROOT/apps/iot" && cargo check -p "$BSP" --no-default-features --features "$component") >/dev/null 2>&1; then
    echo "  ok   $component (host)"
  else
    echo "  FAIL $component (host)"
    failed+=("$component")
  fi
done

for component in "${CHIP_COMPONENTS[@]}"; do
  if (cd "$ROOT/apps/iot" && bash "$ROOT/scripts/iot-xtensa.sh" check \
        -p "$BSP" --no-default-features --features "$component,esp-hal/esp32s3" \
        --target "$TARGET" -Z build-std=core,alloc) >/dev/null 2>&1; then
    echo "  ok   $component (bare-metal)"
  else
    echo "  FAIL $component (bare-metal)"
    failed+=("$component")
  fi
done

# The C6 subsets stay on the dispatcher even though this target has a prebuilt
# `core`/`alloc` and the container therefore buys the *check* nothing: with
# `check-c6` now on the host toolchain, they are the only task that runs in CI
# handing iot-xtensa.sh a non-S3 target, and that is what holds the S3-only
# `ESP_HAL_CONFIG_DATA_CACHE_SIZE` export honest. The failure is loud when it
# breaks (esp-config rejects an option that is inactive for the chip), but nothing
# else would raise it — `probe-wifi-c6` is neither in CI nor in `moon check`.
for component in "${C6_COMPONENTS[@]}"; do
  if (cd "$ROOT/apps/iot" && bash "$ROOT/scripts/iot-xtensa.sh" check \
        -p "$BSP" --no-default-features --features "$component" \
        --target "$C6_TARGET" -Z build-std=core,alloc) >/dev/null 2>&1; then
    echo "  ok   $component (c6)"
  else
    echo "  FAIL $component (c6)"
    failed+=("$component")
  fi
done

# The app's own capability layers: page-model, raster, panel and remote must compile in
# every combination, because the C6 product runs snapshot/scene without pixels or a panel,
# a page-model-only host runs the same snapshot/scene path, and the S3 panel plus host
# tests run the full stack.
for features in "page-model" "host" "host,raster" "host,panel" "host,localpage"; do
  if (cd "$ROOT/apps/iot" && cargo check -p iot-app --lib \
        --no-default-features --features "$features") >/dev/null 2>&1; then
    echo "  ok   iot-app ($features)"
  else
    echo "  FAIL iot-app ($features)"
    failed+=("iot-app:$features")
  fi
done

# The C6 board now enables `remote` -> `page-model`, so the page-less, remote-off product
# branch needs an explicit combination to stay compiled.
c6_page_less="esp32c6,iot-bsp-esp/esp32c6-devkitc-1,wifi,tls,console-auto"
if (cd "$ROOT/apps/iot" && cargo check -p iot-app --lib \
      --no-default-features --features "$c6_page_less" \
      --target "$C6_TARGET") >/dev/null 2>&1; then
  echo "  ok   iot-app (c6 page-less, remote off)"
else
  echo "  FAIL iot-app (c6 page-less, remote off)"
  failed+=("iot-app:c6-page-less")
fi

if [ ${#failed[@]} -gt 0 ]; then
  echo >&2
  echo "these features do not build alone: ${failed[*]}" >&2
  echo "each must name every part it reads, so a board feature is an aggregation" >&2
  echo "of what that board needs rather than what the component happened to rely on" >&2
  exit 1
fi