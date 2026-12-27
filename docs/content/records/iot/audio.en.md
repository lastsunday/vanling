+++
title = "Audio Implementation Record"
weight = 40
sort_by = "weight"
[extra]
source_file_hash = "a76232fb17995c074290eabf9322fd7881ff4ccb"
translated_at = "2026-12-27T03:51:23Z"
+++

<!-- doc-audience: ai -->

# Audio Implementation Record

Current constraints and rejected approaches on the capture path in `apps/iot`. **AI-produced, not reviewed by a human** — see the [note above](@/records/_index.en.md).

Each judgement is labelled by its evidence: **`[test]`** a unit test covers it, **`[measured]`** there is a hardware measurement with a reproduction, **`[as-reported]`** not reproduced, recorded only as a lead.

## Silence must read as "unchanged"

`[test]` `a_silent_capture_stops_reading_as_changed_once_the_ring_has_wrapped` (`core/src/drivers/audio.rs`).

Once the window is full, `cursor` advances on every poll, and `#[derive(PartialEq)]` counted every advance as a change: across 600 consecutive silent polls, **0** compared equal. The consequence is not display jitter but the entire render diff pipeline repainting a whole frame at a 20 ms beat in a quiet room, and the 1.6 KB envelope embedded in `Diagnostics` being copied by value on every comparison.

`AudioEnvelope` hand-writes `PartialEq` and compares only **the part the panel can draw** (the committed column count and the drawn column values), never the write pointer. The test is "did anything the render layer can see change".

## There is only one place that can stop the capture chain, and stopping it means the microphone is dead

`[measured]` Reproduction: flash the default firmware, tap the screen rapidly and continuously so the Camera page is entered and left repeatedly (no `IOT_BOOT_PAGE`), and read 220 s of serial. The tell is `[INPUT] held … worst source: … capture N ms` going from 17–20 ms to **0 ms** and staying at 0.

**`0 ms` is not "cheaper", it is "no ring to drain".** In the failing run there were 0 `[AUDIO]` lines for 130 s, input occupancy dropped from 52% to 27%, and all 46 `[DEMAND]` lines said `capture on` — the demand had not switched it off; the chain itself was gone.

The failure shape (quiet and irreversible): the watchdog decides the capture has gone silent → the repair path **takes its own chain away first** and then arms, so arm finds nothing → the ring and the codec are dropped together, with no log → `sample()` returns early at "no chain", and the watchdog sits out of reach after that → silent forever, never alarming. **The early return shields the watchdog outside itself**, which is why "the chain is gone" presented as "everything is fine, there is just no sound".

The fix makes the invariant structural: **only `arm()` may stop a running chain.** `Chain<A>` holds both the "on the wire" half and the "assembled and standing by" half, and its only emptying method, `take_to_arm()`, always calls `stop()` first. The type lives in `iot-core` (which already has `CaptureWatchdog` / `CaptureBacklog` / `SampleStream`), because the I2S DMA transfer truly worth holding cannot be built on the host — and before this, `set_collecting` / `arm` / `restart` had not a single test.

`[test]` `parking_and_arming_returns_the_same_chain`, `repairing_a_stalled_capture_never_drops_the_chain`, `a_capture_with_the_demand_off_is_parked_and_not_lost`, `a_re_arm_that_refuses_reports_itself_rather_than_going_quiet`, `parking_nothing_is_not_a_second_park`. The second one fails against the code before the fix.

`[as-reported]` Not reproduced on hardware after the fix: under the same stretch of operation the load was heavier (183 page switches vs 46, camera chain re-arms 74 vs 9), capture stayed at 12–20 ms throughout and never fell to 0, and the watchdog never fired once — **the fix itself is unverified on hardware**; all that has changed is that it can no longer drop the chain silently.

`sample()` now distinguishes "parked by demand" from "the chain is lost", logging the latter as one error and only once — the two look exactly the same from inside `sample()`; the only difference is whether anything is still parked.

## The calibration walk hangs off a demand-gated poll

`[measured]` `[AUDIO] HPF corner walk` (`HPF_CORNER_WALK`, which production builds should turn off) is stepped by `sample()`, and `sample()` is a demand-gated poll, so the walk's completion time is set by the cadence:

| Build | audio demand | Walk expected | Measured corner reports |
| --- | --- | --- | --- |
| default | `Continuous@Secondary`, 20 ms | 24 s | one every 3 s |
| Camera page + motion batched to 30 s | 30 s | ~240 s | 0 in 40 s |
| `audio=off` | chain parked | never completes | 0 in 40 s |

This explains why the `build-s3-thrift` (`audio=off`) log has no corner reports after `capture stopped` — it is not "not advancing", it is **never getting there**.

**If a future calibration must finish on time, it cannot live inside `sample()`** — that function gets switched off by the demand.

## A device's marginal cost

`[measured]` Five builds differing only in `IOT_DEMAND`, each reading 45 s of `[INPUT] held` (median of 8 five-second windows):

| `IOT_DEMAND` | `[INPUT] held` | Less the floor |
| --- | --- | --- |
| `motion=off,audio=off,display=off` | 10.87% | interaction floor |
| `audio=off,display=off` | 23.4% | 12.52% (motion running alone) |
| `audio=off,display=on-change` | 26.6% | 15.73% (motion + panel awake) |
| `motion=off,display=off` | 34.0% | 23.13% (audio running alone) |
| default | 49.4% | — |

- **Contention depends only on whether another task is awake, not on how much it does.** The gap between `display=on-change` and `display=off` is far smaller than between `OnChange` and `Continuous`: `Off` parks the render loop (`Activity::Idle`), while `OnChange`/`Continuous` both keep waking it and pay the contention anyway — **doing less is not waking less**.
- **A fixed multiplier conversion does not hold.** motion alone is 12.52%, and 15.73% with a waking task beside it (+26%), while the probe in isolation measured 11.40%. A budget built as "isolated value × factor" is wrong by more the more devices a scenario turns on.
- Differencing yields a **marginal** cost and it depends on context: one configuration, two numbers. Cited as "this device's cost" it stops being true as soon as the scenario changes.

## Throttling moves executor time from one place to another

`[measured]` motion batched to 30 s (`IOT_DEMAND='motion=on:30000,audio=on:30000,display=on:10000'`) against the default, 8 five-second windows each:

| Build | `[INPUT] held` | `[DISPLAY] held` | Both sides added |
| --- | --- | --- | --- |
| default | 49.5% | 45.3% (35 frames) | 94.8% |
| motion 30 s | 35.5% | 58.5% (45 frames) | 94.0% |

motion gives up 14.0 points, render takes 13.2 of them, and the device total barely moves. Every frame is still 26 ms (10 ms render + 16 ms whole-frame SPI write); what changes is the frame count.

**The shape "put a percentage ceiling on latency" is wrong**: the two percentages trade off against each other. Now that the panel transfer has moved to the second core, core 0's account is input + render and core 1's is panel — the two sides still may not be added, only the things being added have become two cores.

## The capture path cannot be throttled

`[measured]` Batching capture to 30 s as well:

```
WARN - [AUDIO] capture ring 10842 B deep, the input loop is behind the codec
INFO - [AUDIO] capture DMA had stopped, re-armed (1)
```

The ring fills in 60 ms and the I2S engine halts on its own; the watchdog only runs inside `sample()`, and `stalled()` only fires when "not a single byte arrived on this poll", so it only discovers on **the poll after the drain** that it has just connected a stopped chain. This is the same constraint as `audio=off` reached by two roads: `Off` stops the chain deliberately, and throttling is "not allowed to be rarer".

The fix is `InputSource::accepts_slower_poll()`, `true` by default and `false` from `Es7210Rx`, with `apply()` folding the plan's cadence back to the board's and printing it truthfully. After the fix the same build prints `motion on 30000 ms, capture on 20 ms`. `[test]` `a_device_whose_driver_needs_its_poll_is_not_stretched`.

## The poll side scales by cadence

The unit is a device's rate **at the board's cadence**, so a batched device is cheaper. The premise — that a cadence changes how often something happens, not what one occurrence costs — was measured by the probe: **2281 µs** per poll at the board's 20 ms, **2282 µs** in a 200 ms cell, 0.04% apart. After scaling, the poll side against whole-device runs: default 497,300 against a measured 494,600 (+0.6%), motion 30 s 340,104 against 354,800 (−4.1%); before scaling, thrift reported 40% high.

## The three depths of the capture backlog threshold

`[test]` `the_depth_a_healthy_capture_settles_at_is_not_called_a_backlog`.

A poll that arrives on time finds about one period of audio waiting; a loop running a fixed beat behind the wire is always one period deeper. Taking "two periods" as the backlog line makes a ring that never backs up report on every poll. Measured healthy depths were `7_708 / 7_934 / 8_188` B (capacity `24_576`); the warn and clear lines sit inside that range, one period apart.

`[as-reported]` The panel once declared the whole ring drained and rebuilt the DMA, dropping audio that was mid-play; the trigger was never isolated.

## The dBA table and the raw table

`[test]` `a_low_tone_drives_the_raw_columns_but_not_the_weighted_twin`, `a_mid_band_tone_reads_the_same_through_both_columns`, `spl_is_dbfs_with_the_microphones_own_reference_back`.

A-weighting is 0 dB at 1 kHz and about −26 dB at 62.5 Hz. The panel scope and PK/RMS read **unweighted** (the shape the codec handed over), and the corner readout reads A-weighted (so it can be compared with a dB(A) from elsewhere). `AWeight` runs its cascade once, and the peak columns and weighted columns absorb **the same batch** of samples — a second cascade over identical coefficients and zero state would give the same answer and only double the per-sample cost.

## Quantisation noise feeds a fake 65 dBA floor

`[test]` `a_quiet_floor_reads_quiet_instead_of_feeding_a_limit_cycle`.

A-weighting is nearly flat at low frequencies, with the filter poles close to the unit circle. When the fixed-point state is wide enough, quantisation noise is amplified by itself and recirculates: a board hearing nothing but its own codec floor reads a steady ~65 dBA. `STATE_FRACTION`'s width is derived backwards from that ceiling — a floor of a few dozen LSB must read as a few dozen LSB.

## 0 dBFS = 102 dB SPL is this microphone's calibration

Core measures dBFS, and the offset belongs to the board (`SPL_OFFSET_DECIBELS` in `bsp-esp`). `core` cannot depend on the board that carries this part, so `spl()` takes the offset as a parameter. `spl_is_dbfs_with_the_microphones_own_reference_back` also pins that the difference between the two readings must be **entirely** that offset.

## The two HPF registers cannot be swapped by stage order

`[measured]` Exchanging `0x22` (`REG_ADC12_FILTER_SET`, `0x2A`) with `0x23` (`REG_ADC12_FILTER_CLEAR`, `0x0A`) raised `PK` in a quiet room from about −40 to about −30, a floor about 10 dB higher — the opposite of "swapping fixes the offset".

The premise that they correspond to the first and second filter stages cannot be determined from any public material; the two values differ only in bit 5, and bit 5 carries no cutoff-frequency meaning: the swap did not exchange stage order, it only selected a worse mode. The driver is back on `esp-bsp`'s byte order, and the registers are named after the bits they carry rather than after a stage.

## A codec that does not answer does not take the Audio page away

`Es7210Rx::ensure_ready()` re-inits at most once per second while the page is open. Before it answers, `poll()` drains and discards the DMA samples, returning an `AudioSample` with a zero envelope and `fault: Some("the codec did not answer on I2C")`; the state maps that to `Health::Down`, and the page draws `NO IN` plus the reason instead of disappearing.

A codec that fails at boot is no longer dropped: `Board::new` always builds the RX transfer and the `Es7210Rx`, the boot-time `retry(3, 20 ms)` only logs, and `Backed.audio` stays true. `[test]` `a_capture_that_lost_its_codec_reports_it_and_clears_it_when_it_returns`.

`[measured]` A temporary patch made the first `ensure_ready()` fail, with `IOT_BOOT_PAGE=audio`: at 2.17 s it printed `ES7210 deferred, retrying while the page is open: forced`, and at 3.18 s `ES7210 answered, capture running` (exactly one retry interval later), after which the HPF corner walk resumed.

## The Audio page's view stack frame

`[measured]` On 2026-12-27, switching to the Audio page overflowed the S3 main-task stack: the `esp-rtos` stack guard `0xDEEDBAAD` was overwritten, followed by an `RST_SW_SYS` reboot. In the old ELF, `AudioBody::view` was `entry a1, 0x4b90` (19,344 B); the root cause was `AudioSnapshot` embedding the ~1.8 KiB `AudioEnvelope`, with the Audio page declaration chain passing it by value and capturing the whole snapshot in the paint closure. After borrowing `&AudioSnapshot` and capturing only the two sweep columns from `weighted_released_peaks()` / `weighted_rms_columns()` in the paint closure, the new ELF's `AudioBody::view` is `entry a1, 0x3710` (14,096 B). On-device page switches produced no PANIC, with `[DISPLAY] stack peak 50845 B of 68728 B` (17,883 B headroom).
