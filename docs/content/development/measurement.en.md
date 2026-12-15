+++
title = "Measurement and Evidence"
weight = 60
[extra]
source_file_hash = "bb10b57248cdf2d0a3c65151a96661e2eba31143"
translated_at = "2026-12-15T08:20:11Z"
+++

# Measurement and Evidence

This page sets when a number may be used as a premise. It governs the `[measured]` tag in the docs, the historical readings in `records/`, and every trade-off made from them.

**A bad reading costs more than no reading**: it becomes a premise, every later plan is built on it, and it can reproduce the same wrong number very reliably — repeatable is not the same as valid.

## Three failure modes

| Failure | Symptom | Example |
| --- | --- | --- |
| **Invalid instrument** | Measures a composite of instrument + path + load, then calls it a property of the subject | Reading 160 kB/s on a TLS, single-socket, render-preempted path and writing it as the radio ceiling |
| **Anchoring** | Once the first number lands, later judgement only nudges around it instead of questioning it | Every plan designed around 160 kB/s |
| **Rationalising** | Each contradiction gets another layer of explanation; the smoother it reads, the less anyone runs the experiment that could falsify it | "the S3 radio is weak", "the window is small", "a redraw takes seconds", stacked up |

There is a quieter one: **measuring only where it is easy**. What the existing tools can measure is not the same as where the answer lives.

## Hard rules

- **Measure the bound first**: a value one order of magnitude off a physical or architectural bound means suspect the instrument, not write a conclusion. A 72 Mbps PHY reading 1.3 Mbps, or a P-256 signature reading 1.4 s on a 240 MHz core, is an instrument problem until proven otherwise.
- **One variable at a time**: two numbers taken with TLS, clock, page or concurrency changed are not a comparison. Name any variable that moved besides A/B.
- **Independent instrument**: device against host reference (`iperf3`, `ping`), implementation against a second implementation (`opus1` against `opus-pure`). One implementation agreeing with itself is not validation.
- **Mechanism before magnitude**: a structural defect read from the code gets fixed directly; magnitude only orders priorities and sets parameters. Structural problems do not wait for a measurement.
- **Freshness**: check the build fingerprint and date before citing `records/`. `[measured]` does not stay valid as code moves; a new stack span, clock or TLS setting means re-measure.
- **Stop after two refutations**: when the same conclusion is overturned twice, stop adding explanations and read upstream issues, release notes and defaults — silent frame drops are often documented only there.
- **Never make a metric a target**: once a reading becomes a pass/fail condition, it starts framing the design.

## Record template

Any throughput or latency reading entering `records/` carries all four fields. Missing one means `[claimed]`, never `[measured]`.

| Field | Content |
| --- | --- |
| Date and build fingerprint | Commit or version, `iot:image` artefact name |
| Path | Which link the command actually covers: plain TCP / TLS, which page, which executor |
| Variables | Receive window, socket buffers, TLS on/off, concurrent tasks, clock and log level |
| Distribution | RTT as p50/p99 with sample count; throughput with window size and duration |

## Test

Every design decision must name which of the rules above its numbers satisfy. If it fails, measure first; if measurement is impossible, demote the decision to "open" instead of filling the gap with explanation.

Historical cases and conclusions live in the [development records](@/records/iot/https-ws.en.md) and the [camera records](@/records/iot/camera.en.md).
