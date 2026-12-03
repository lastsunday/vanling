+++
title = "Motion Implementation Record"
weight = 50
sort_by = "weight"
[extra]
source_file_hash = "f49c50ca6b9ee05f63eaf5b6414c653bb6bedebf"
translated_at = "2026-12-03T14:46:49Z"
+++

<!-- doc-audience: ai -->

# Motion Implementation Record

Current constraints and rejected approaches on the motion-detection path in `apps/iot`. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** a unit test covers it, **`[measured]`** there is a hardware measurement with a reproduction, **`[as-reported]`** not reproduced, recorded only as a lead.

## The QMI8658A's tap engine is unusable; knock detection lives in core

`[measured]` At the **moment it is enabled** the tap engine latches a tap bit that never releases and freezes `TAP_NUM`: from about 0.4 s after power-on `STATUS1.TAP` is permanently `0x02`/`0x42`, `TAP_STATUS` is frozen at `0xB0`, and a real knock can no longer reach the registers; the driver only publishes a 0→1 rising edge, so a latched bit never falls and the publish path never fires.

Three refuted hypotheses (check these before raising them again):

1. **Is the ODR too slow?** Three window lengths (5/9/18) × two `UDMThr` tiers (`0x0190`/`0x0300`) at 224.2 Hz behaved identically.
2. **Raise it to 896.8 Hz** (the first 6DOF tier above 500 Hz), with the parameters back in line with the manual's example and the only working public reference, WaveShare's TapDetectionExample. Still identical.
3. **Do the signal and threshold not hold?** Mirroring the engine's `sq`/`pk` to the bench: a real knock lands at 2.4–4.9 g², passes the 0.8 g² `PeakMagThr`, then falls back. Signal, threshold and timing all hold.

The blocker is the state machine itself. The same mathematics does hold on core's 20 ms stream, so the knock semantics are carried by `core/src/drivers/motion/recognizer.rs`; `QMI8658_CAPABILITIES` does not declare `TAP` — attributing what core computes to the hardware would break the capability set's only purpose (letting the panel tell "cannot be reported" apart from "the threshold was not reached").

`ODR` stays at 896.8 Hz no longer for taps, but for the No-Motion window counting and the gyro yaw diagnostic.

Bench check of the chip engine (the driver no longer takes this path; kept only for re-verifying chip behaviour): knock once → `TAP` counts 1, `2T`/`3T` unmoved, `TR` jumps to about 250–4800 mG; two quick knocks → `2T` counts 1, three → `3T` counts 1; pick up-pause-put back → `TAP` does not report; at rest `LR` sits at tens of mG.

## Knock detection uses the raw acceleration magnitude, not minus a gravity estimate

`[test]` `recognizer.rs` covers knock, turn and the knock count.

A sliding gravity estimate was **rejected**: the estimate's error follows the whole run, and the desk/hand transition is exactly the signal being measured; the raw magnitude drifts only near the noise floor (measured rest swing 8–22 mG), and the 150 mG threshold band avoids both the error and the real transition.

The SDK's smoothed baseline must be frozen during a knock: a knock is a gravity-independent transient, and letting the baseline absorb it leaves an overshoot above the quiet threshold that starves the next knock's peak window.

## The peak window follows datasheet 10.1

`[test]` The `TapPhase` state machine in `recognizer.rs`.

The window follows datasheet 10.1's walk-through decay semantics: a peak that **does not fall back below the quiet threshold inside the window** is a press or a turn, not a knock. That is the only line between "one knock" and "holding a key down" within a single sustained motion.

`SHAKE_ON_MG`'s 2.0 g works the same way: what is compared is the vector residual and the count of **zero crossings**, not the time above the threshold — the difference between a knock (a single impulse) and a shake (one impulse per half-cycle) is count, not amplitude. The W3C 2.5 g / 60 Hz single-axis magnitude does not apply: the recognizer only gets one sample every 20 ms and misses peaks; a 3 g shake leaves only about 2.5 g of residual at 5 Hz.

> `SHAKE_ON_MG` and the stillness threshold are `[as-reported]` — not re-measured on hardware, values taken from `SR`.

## aLPF measured irrelevant, so it is off

`[measured]` The same set of gestures, aLPF on and off, passed twice, with resting noise and knock readings **identical**: the attenuation comes from structure and coupling, not from the filter.

`CTRL5` clears `aLPF_EN`, keeping the full 896.8 Hz bandwidth — a knock is a broadband transient and the filter can only shave the peak early. The recognizer's thresholds (peak 250 mG / quiet 150 mG) were calibrated on the unfiltered stream, so **turning the filter back on requires re-calibrating the thresholds at the same time**. The gyro filter is off too; no semantic reads its peaks.

## No-Motion is a level, not an event

`[test]` `a_still_bit_held_across_polls_reports_the_transition_once` (`bsp-esp/src/components/qmi8658.rs`).

The engine sets `STATUS1.bit6` on **every** poll while the device is still; publishing that directly as an event would report `Still` continuously at the frame rate. So only the 0→1 rising edge is published: a bit held high across polls is no longer reported.

The raw `STATUS1` value still rides up with the frame, so the panel's `ST` row can tell "a latched event bit" apart from "the engine really re-raising it" — dropping the register once the events are decoded would lose that distinction.
