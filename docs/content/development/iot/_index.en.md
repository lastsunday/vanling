+++
title = "IoT Firmware"
weight = 250
sort_by = "weight"
[extra]
source_file_hash = "7faf94042028670c858cf212b99e2b0c03e0d32c"
translated_at = "2026-12-29T12:26:06Z"
+++

# IoT Firmware

Layer structure, composition, and Cargo feature criteria for the Vanling ESP32 firmware (`apps/iot`).

Reading order: layers first (why they are cut this way), then the feature criteria (what may come in), then how to run it and what each path means.

- [Architecture](@/development/iot/architecture.en.md) — overview and boot flow, layers, three-axis orthogonal composition, the needs model and its transport, render plugability, add-board/chip-family flows
- [Cargo Feature Criteria and Cohesion](@/development/iot/features.en.md) — hard/soft feature definitions, four introduction criteria, six cohesion rules
- [Firmware Installation](@/development/iot/flashing.en.md) — browser one-click install, esptool/GUI, batch flashing and debugging
- [RAM Accounting](@/development/iot/memory.en.md) — `iot-tool elf ram`, static/heap/stack split, baseline and threshold checks, runtime log comparison
- [Hardware-free Emulation and Regression Smoke](@/development/iot/emulation.en.md) — host harness + esp-emu, decision matrix, console UART constraint
- [Audio Metering Semantics](@/development/iot/audio.en.md) — the capture semantics, screen readouts and scale, the log map's chord error, a derived release rate
- [Motion Semantic Framework](@/development/iot/motion.en.md) — the data/semantic dual path, three-family arbitration, capability declaration, the QMI8658A register binding
- [Remote Screen Protocols and Multi-Screen Model](@/development/iot/remote.en.md) — four-form boundaries, shared version fields, `Screen`/`Topology` and multi-screen invalidation, per-screen flow control, scene/hybrid fallback and multi-window
- [Playback Semantics](@/development/iot/playback.en.md) — the playback semantics, the phase of a one-shot, where the five MIDI sounds come from, the 20 ms DMA arm
- [UI Widgets](@/development/iot/widgets.en.md) — the three Widget/Cell/Controller shapes, states and theme roles/contrast, the footer status band, the widget list, cell drawing, i18n and budgets

Common commands and bench operations live in the [Cheat Sheet](@/roadmap/cheatsheet.en.md).
