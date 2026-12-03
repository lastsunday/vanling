+++
title = "Echo Cancellation Implementation Record"
weight = 70
sort_by = "weight"
[extra]
source_file_hash = "fc21e2e462d0c13efae91a33b0f10824e1f2c1dc"
translated_at = "2026-12-03T14:46:34Z"
+++

<!-- doc-audience: ai -->

# Echo Cancellation Implementation Record

The current conclusions, traps and rejected approaches from `apps/iot/crates/core/src/drivers/aec/`. **AI-produced, not reviewed by a human** — see the [parent note](@/records/_index.en.md).

Each judgement is marked with its basis: **`[test]`** a matching unit test exists, **`[measured]`** a measurement with a way to reproduce, **`[as-reported]`** not reproduced, kept only as a trace.

Linear AEC does one thing: model the acoustic path travelled by the samples sent out to the speaker, and subtract it from the microphone. Nonlinear suppression (NLP) is not part of it.

## The first numbers on the board: the pairing holds, the cancellation is zero

`[measured]` `moon run iot:probe-echo-s3` → `flash-probe-echo-s3` (with both boards plugged in this task has no `--port` and will pick one itself), capture 30 seconds:

| Reading | Measured | Judgement |
| --- | --- | --- |
| paired / unpaired | 160–200 / **0** | ✅ both streams hold in step |
| worst single poll | 15.3–16.6 ms / 30 ms | ✅ half the budget gone |
| feed | 200 times/s, 0 late | ✅ |
| **ERLE** | **0 dB for all 60 s** | ❌ |
| delay | `None → 16 → 50 → 6`, bouncing around the 64-sample window | ❌ |

**The jumping delay is the point, not the zero ERLE.** A real path has a fixed delay; it converges and stays there. A value that changes every second says there is no stable relationship between the reference and the microphone, so the filter never converges on anything — and it converges **very quietly**.

### A/B: the microphone really does hear the speaker

`[measured]` An ERLE of 0 has two meanings: the reference is mispaired, or there is no echo at all. The probe separates them by **flipping the amplifier's mute every 6 s**.

The first A/B said −76…−90 dBFS with the amplifier on against −43 dBFS off, a 45 dB difference, and judged it "no measurable path". **That conclusion was wrong; it was an artifact of the measurement design**: the envelope level is 200 columns × 20 ms = a **4-second rolling window**, while the first version flipped every 1 s, so the two states were averaged into a beat. After moving to 6 s and printing only once the window falls wholly inside one state, the same reading no longer reproduced.

Print the **per-poll peak** (20 ms, unaffected by the window) sample by sample and it **rises and falls in step with the reference peak** (reference 22971/17100/9178 LSB against microphone 2180/2220/1413), with the microphone about 15 dB below the reference. **The acoustic path is real; ERLE = 0 and the jumping delay are the AEC's own problem.**

### The capture hands over only half the audio

`[measured]` The probe reports `capture rate`:

```
41 polls in 1007 ms, 8424 paired = 8365 samples/s of the 16000 the canceller runs, 205 per poll
```

The poll period is 24.6 ms; at 16 kHz that should be 394, and 52% arrived. The delay search has to correlate across 256 ms of history while the microphone hands over only half of it per poll: **the two streams cover spans that are not proportional**, so the correlation peak lands on no grid point and `best_lag` picks noise every time.

Root cause: **the RX has one sample per frame; the driver counted two.** The share of 4-byte groups whose two halves were equal measured 4‰/16‰ (effectively zero). esp-hal 1.2.2's `Channels` documentation: `Inactive channels do not consume or write data in the DMA buffer`; `fill` is ignored in the receiver unit. `MONO = new_impl(2, 0b01, None)` — slot 0 is active, slot 1 **does not occupy DMA buffer space on the RX side**:

| Direction | Per frame | Mechanism |
| --- | --- | --- |
| TX | 2 samples = 4 B | `fill=None` → an inactive slot **repeats** the previous active slot |
| RX | **1 sample = 2 B** | an inactive slot **consumes no** DMA data |

`48000 ÷ 2 ÷ 3 = 8000`, exactly the pre-fix measurement. The wrong model came from the `SLOTS_PER_FRAME` comment in `core` (which asserts both slots reach the DMA), and the driver only copied it — **what gets fixed is the model itself**.

After the fix: capture rate 15,561 samples/s, paired/poll 442, `None` no longer appears in delay — but **ERLE is still 0**: alignment is a separate problem.

### A second failure and the root constant

Right after the frame width was corrected the probe panicked (`LoadProhibited`, in `Es8311Tx::new`), unrelated to frame width: `BYTES_PER_POLL` also used `SLOTS_PER_FRAME` to size the capture bytes, so every derived capture-side buffer doubled, the pairing scratch grew from 1601 to 3201 `i16`, and `Board::new` returning by value blew the main stack.

**`BYTES_PER_POLL` is the root constant**: the capture ring depth, the poll drain budget, the lag conversion and the scratch all derive from it. Changing it to `SAMPLE_RATE_HZ × CAPTURE_BYTES_PER_FRAME × CAPTURE_MS` (3840 → 1920) made the panic disappear. The two tests written against the old constant became **counted in polls** (`BYTES_PER_POLL * 2 + offset`), so the next frame-width correction cannot silently void them again.

`[measured]` `SAMPLES_PER_COLUMN` used `SLOTS_PER_FRAME` too, while `push_bytes` decodes one sample per two bytes — **every envelope column actually holds half the samples its stated duration claims**; the Audio page has been drawn at half speed in every version to date.

### The delay search is not measuring wrong; there is simply no peak

`[measured]` Widening `MAX_DELAY` from 64 to 256 (diagnostic only; 8× the cost would blow the budget) turned the delay into 223–255 at once: **it pegs at whatever it is widened to**. `best_lag` takes the highest-scoring grid point, and the score climbs monotonically toward the edge — no correlation peak, only a slope.

`[measured]` Reporting the winning score `delay_peak` explains the whole chain of symptoms at once:

```
delay None     peak 215 per mille
delay Some(53) peak  89
delay Some(64) peak 271
delay Some(60) peak  78
delay Some(55) peak 193
```

**The gate `MIN_CORRELATION = 300` is never crossed even once**, `estimate` is never updated, and every reported delay is stale; "stably pegged at 64" after the frame-width fix was not convergence, it was a leftover. The DC-offset hypothesis is refuted at the same time (that would make every lag ~1000; the measured maximum is 271).

**What is actually true: the microphone and the reference are essentially uncorrelated within ±64 samples.** The delay search is not broken; it is correctly answering "no correlation measurable here". The gate's comment already said "0.3 is a guess with headroom; I want a bench number" — and now there is one: this board's path reaches only 78–271‰.

## There is no usable public recording for validation

`[measured]` The plan called for "measuring how many dB a fixed-point linear AEC takes off using the official test vectors". After searching: **no clean (reference, microphone) public recording of a real linear acoustic echo path exists.**

- **Espressif's `aec_in_far.wav` / `aec_in_near.wav`**: the two are not synchronous; over the whole 53 s the maximum normalised cross-correlation is **0.137**, and a single-tap fit explains only 0.08 dB. This implementation gets −14.4 dB on the pair — exactly the result of "subtracting an uncorrelated signal".
- **Espressif's `audio_mic_file` / `audio_ref_file`**: synchronous (correlation 0.743), **but there is no echo path in them**. The offline least-squares bounds at 32/64/128/256 taps are −1.04/+0.04/+0.42/−4.97 dB, the kernel peak always falls on the **last tap**, with no decaying structure and no bulk delay.
- **Microsoft ICASSP AEC-Challenge `real_doubled`**: 10,000 real environments; 40 GUIDs scanned and not one has a linear echo relationship (the best 128-tap Wiener bound is −0.42 dB, the maximum correlation 0.137). Cutler et al. §4.1: consumer audio stacks may **already run their own AEC and noise suppression**; the same section says ERLE is not this dataset's metric either (only 0.31 PCC with subjective quality).
- **ITU-T G.168 (04/2015)** points exactly the right way: Annex D gives explicit impulse-response tables for eight paths, no audio file needed. **But the transcription cannot be verified**: the first column of each row is swallowed by text extraction, the reading order is ambiguous, and both readings violate the standard's own "the scaled magnitude response must not exceed 0 dB" (by 1–11 dB). A table that cannot be verified is not data a test should be built on. G.168's Test 12 note seals it: real acoustic echo test vectors are **for further study**.

### The reference becomes "the offline optimum on the same path"

Rather than borrow an external path, **solve least squares on the spot** for each path and report the best result any filter of the same length can reach. Reproduce:

```sh
cd apps/iot && cargo test -p iot-core --test aec_erle -- --nocapture
```

| Path | Taps | Offline optimum | This implementation | Gap |
| --- | ---: | ---: | ---: | ---: |
| short, fast decay | 16 | 62.9 | 61.0 | 1.9 |
| medium | 48 | 58.8 | 57.2 | 1.6 |
| long tail, slow decay | 192 | 38.9 | 38.8 | **0.1** |
| **tail longer than the filter** | 256 | **14.4** | 13.2 | 1.2 |

### The 15 dB bar is about the path, not the algorithm

When the tail is longer than the filter the offline optimum itself is only 14.4 dB — no 128-tap linear filter can reach 15 dB. So the acceptance criterion changes from "a fixed dB" to "**within ≤3 dB of the offline optimum**", with 15 dB applied only to paths the filter can hold in full.

Two limits stay: **clearing 15 dB is necessary but not sufficient** (PCC 0.31); **the paths are generated, so what is tested is the model, not a room** — this board's loop gain, bulk delay and thresholds still need the board.

## A generated path must have a direct reflection

`[measured]` In the first version every tap was the same order of random value, with no "onset"; every lag correlated about equally and the delay search could not lock: the 12-tap path reported 15, the 4-tap path 22, and the filter, aiming at the wrong place, got only **0.4 dB**.

A real room impulse response has **one clear direct reflection** above every reflection after it. With that added (direct 30,000, the rest ±8,000), the correlation peaks of all four paths land **exactly on the true value** (8/12/6/4), and ERLE goes from 0.4 dB to 61 dB.

The same mistake also appeared in an assertion: testing "the talker is not learned as echo" cannot use **the share of energy outside the path** (a 48-tap path with a 128-tap filter already has 46% of its energy outside the path) — **it must measure the growth**.

## The freeze stops sustained damage, not the first half second

`[measured]` The coherence meter's time constant is about 512 samples, so after the talker starts the filter still adapts at full speed for about 543 samples before it freezes:

| | Value |
| --- | --- |
| Freeze coverage | 31,457 / 32,000 samples (98%) |
| Energy outside the path, while quiet | 3.203e10 |
| When the freeze takes effect | **1.176e17 (3.7e6×)** |
| At the end | 1.176e17 (no further growth once frozen) |

The design is **partly** effective: the freeze stops the damage from growing, but not the first stretch (about 3.6% of gain is learned into taps that should be zero). **The root cause is the meter's lag, not the threshold**; shortening the hold window does not fix it — it needs a shorter meter dedicated to the freeze decision. `[as-reported]` How bad that half second sounds has not been measured.

## The step must not be scaled by the residual level

`[measured]` Valin's variable step takes the residual (the microphone itself) as feedback before convergence: on a 12,000 LSB synthetic room the opening step is pressed to 1/48 of full speed, yielding **−0.5 dB**; a fixed full-speed step gives 20 dB. So the step in `gate.rs` is a constant: full speed, or zero while frozen. The residual is used only for the decision it can answer uniquely.

"Full speed" is a choice: NLMS is stable within `(0, 2)`, `1 << 29` (0.5 in Q30) is the conventional pick, with headroom below it.

## Freezing cannot look at the residual level alone

`[test]` An absolute threshold on the residual freezes the filter during its own startup. What separates the two is **coherence**: while converging, the error is mostly echo not yet explained (highly correlated with the reference ≈1); while someone speaks, the error is speech (≈0).

This is Gänsler's coherence double-talk detection (the threshold depends on background noise and talker level). It sits beside the filter, because the filter already computes the three running means; one extra multiply per sample.

Both thresholds in `gate.rs` are marked `[as-reported]`: `LEAKAGE_FREEZE = 1<<24` (about 4096 LSB RMS, taken from the calibration of 30 cm speech peaking at 80 dB SPL), `MAX_COHERENCE = 0.6`. Both must be re-measured on the bench with a real person.

**The `has_path` layer was removed**: it used "is the prediction big enough" in place of coherence, and a filter that predicts the entire microphone also has a big prediction — it has in fact learned nothing. Coherence alone is enough.

## The numerator of coherence is a signed mean

`[test]` `coherence = |E[e·x]| / (rms_e · rms_x)`. The first version squared `e·x` before the running mean, giving **magnitude-squared coherence**, which cannot distinguish "the path is inverted" from "the path does not exist". Same cost, one multiply; the benefit is that it can tell them apart.

`power.rs` therefore gains a `SignedMeter`: **the ±1 floor when truncating** is the only way it can actually converge to its target rather than stopping half a step short, and on a signed quantity that matters twice over — a mean that cannot reach zero is not a mean.

## `Noise::new(seed | 1)` folds neighbouring seeds onto the same sequence

`[test]` An xorshift state of zero is stuck forever, so it has to be replaced; **but only nonzero is needed, not odd**. `seed | 1` folds both 2 and 3 onto 3, so "two independent noise sources" are actually the same signal, coherence reads 1.0 (the correct value is 0), and the test still runs — it just asserts a false number.

The same rewrite also found the test generator's uniform noise wrong: an `i32` LCG with `n >> 16` — the arithmetic shift makes half the values negative, the sample range becomes [−24000, −1], and the mean square is 6.8× too large. Everything now uses `signal::Noise`.

## Hard constraints on the delay search

- **There must be a confidence gate.** A path farther away than the window correlates at about zero at every lag inside it, so the search returns the largest of them — the maximum over noise. Without a gate, a path beyond range was answered with a random lag inside the window (measured 2, true 84). With `MIN_CORRELATION = 300` the answer becomes "not found" and `settled()` stays false. Outside the window it returns `None`, not the "confident-looking" wrong number at the window edge.
- **It must be rate-limited.** One search is `(2·SEARCH+1)·WINDOW = 65 × 256 = 16,640` multiply-adds, roughly two thirds of the adaptive filter's work on the same samples; run per sample, finding the delay costs more than cancelling with it. The delay is a property of where the board sits, so run it once per 40 ms (`REFRESH_SAMPLES = 16 × WINDOW`); the first one happens immediately when the history fills. Before the throttle `cargo test -p iot-core aec` took 45 s, after it 0.14 s. `DelayEstimator::searches()` reports the actual count.
- **Thinning the grid is rejected.** With a delay of 1, not even the adjacent lags 0 and 4 correlate — against a broadband reference the correlation peak is one sample wide. `LAG_STEP = 1` plus a compile-time assertion makes the next person who wants to thin it delete a declaration that says why not.

## ERLE steady state and whole-file value

`[measured]` Same audio, same filter, two numbers answering different questions. The AEC Challenge rule agrees (Cutler §7): for far-end single talk only **the second half** is scored, avoiding initialisation, convergence and initial delay estimation. So **reporting only the second half is the standard practice**, and the whole-file figure is demoted to an aside.

The first version compared "the whole-file sum" with "the end-state instantaneous reading", saw them 51 dB apart, and went off suspecting the meter. **Convergence and steady state must be reported separately.** The per-second curve (16 → 19 → 21 dB) is the evidence for how fast it converges. The meter's reading (63.0 dB) and the sample sum (57.2 dB) differ by 6 dB, inside tolerance (different windows).

## A few places the arithmetic tripped

`[test]` All were wrong first, then overturned by measurement:

- **A `PowerMeter` step floor must not use `max`**: `max` takes the larger value, so a falling level moves 1 LSB per sample instead of 2⁹, and the meter holds the level about 1000× too long. Take ±1 only when the shift result is zero.
- **The ring buffer must advance before it writes**, otherwise `tap(0)` is off by one slot and every peak lands a tap late.
- **Integer `log2` mantissa extraction**: when squaring the mantissa the carry is `squared >> 1`, not `>> (LOG_FRACTION+1)`.
- **`ErleMeter`'s ratio must not be Q-scaled**: scaling the numerator by 2¹⁶ adds sixteen octaves.
- **The hold counter must be capped**: `above` growing freely saturates to `u32::MAX`, after which it decrements by 1 per sample and the filter freezes permanently.

## CPU: measure the clock first, then talk

`[measured]` The first version shipped a table it could not stand behind (L=128 costing 74.7 ms/tick, 219 cycles/MAC), **both wrong for the same root: I had never read what this chip is actually configured to.**

The reference loop (a 256-coefficient × 1024-sample integer FIR, no bounds checks, no `&mut self` — exactly Espressif's `dsps_fir_f32` benchmark case) measured **12 cycles/MAC** against an expected 1.7. `esp_hal::clock::cpu_clock()` read back **80 MHz**: `CpuClock`'s default arm is `_80MHz`, and `Config::default()` gives 80 MHz — the earlier claim that it "sets the highest frequency" came from an Arduino-ESP32 blog, not from esp-hal.

After the correction: reference FIR 12 cycles/MAC, AEC convolution 31.6, coefficient update **119** (not 219). The attribution "5.4× comes from bounds checks and stack reloads" was wrong too.

### Block adaptation: it passes

The coefficient update is the biggest single item (7.7 ms at L=16, 49 ms at L=128); run it once every 4 samples (`UPDATE_STRIDE`, counted with `head % 4`):

| | per sample | stride 4 |
| --- | ---: | ---: |
| L=16 coefficient update | 7,699 µs | **1,880 µs** (−76%) |
| L=16 whole filter | 9,803 | **3,945** (−60%) |
| **L=16 overall** | 15,531 | **9,680 µs** |
| L=128 | 70,945 | **34,911 µs** (−51%) |

Cost: **steady-state ERLE is bit-identical** (the gap is still 1.9/1.6/0.1/1.2), and **whole-file falls from 20.9 to 16.2 dB** — what got slower is convergence, not what comes after it.

### The frequency-domain route: write the FFT, measure, answer no

`[removed]` A 512-point radix-2 fixed-point FFT (twiddles generated by binary exponentiation, 7 tests including an f64 DFT cross-check) was measured and then deleted; zero references on the product path.

| | |
| --- | ---: |
| 512-point forward transform | **3,046 µs** |
| cycles/butterfly | **105.8** |
| 6 needed for one 320-sample tick | **18,276 µs = 182% of the AEC's entire budget** |

**The transform alone is 1.8× over budget**, before a single line of partitioned convolution, update or delay search. Smaller frames do not save it: the per-sample cost goes as `15·log(2M)`, an asymptotic constant; real-input packing halves it and still leaves 91%. RAM goes from 3,064 B to 6 KB.

### The second core: identical to the digit

`[measured]` The probe runs the same measurement on both cores one after the other (never overlapping, which would contend for the bus): FFT, reference FIR, L=128 overall, coefficient update — 20-odd measurements **all identical to the digit**. **A second core is worth nothing** — the two LX7 cores hit the same shared resource; this is not "core 0 is too busy".

### IRAM: not that either

`[measured]` Putting the butterfly in `.rwtext` (confirmed mapped to IRAM): 3,046 → **3,235 µs**, **6% slower. Instruction fetch is not the bottleneck.**

### Four loops, all at an IPC of 0.1–0.33

| Loop | cycles | instructions | IPC |
| --- | ---: | ---: | ---: |
| Reference FIR | 12/MAC | 4 | 0.33 |
| Convolution | 31.6/MAC | 5 | 0.16 |
| Coefficient update | 119/MAC | 12 | 0.10 |
| **FFT butterfly** | **105.8** | **10** | **0.09** |

The FFT butterfly is the cleanest code of the four (no clamps, no `&mut self`, no 64-bit accumulator chain) and has the **lowest IPC**. Fetch is ruled out, a second core is ruled out, so what is left can only be the memory system. `[as-reported]` Whether it is the flash controller, an absent data cache, or un-pipelined multiplication is untested.

### The delay search: the last fixed cost

`[measured]` One search costs about **32 ms**, runs once per 256 ms, amortising to **3.0 ms per tick** — 31% of L=16's 9,680 µs, and **on its own enough to blow the 30 ms `MAX_SINGLE_HOLD_MS`**.

The two remaining knobs, `SEARCH` (range) and `WINDOW` (the pitch structure), **both trade capability for time; neither is free**.

### Clock 80 → 240 MHz

`[measured]` 240 MHz runs, the USB Serial/JTAG console is fine throughout (measured once).

| | @80 MHz | @240 MHz |
| --- | ---: | ---: |
| L=16 overall | 9,735 µs | **3,248 µs** |
| **L=16 worst tick** | **39,594 µs (out of bounds)** | **13,287 µs** |
| **Delay search, worst** | **32,870 µs (out of bounds on its own)** | **10,957 µs** |
| L=128 overall | 34,911 | **11,639 µs** |
| **cycles/butterfly** | 112 | **112 (unchanged)** |
| **reference FIR cycles/MAC** | 12 | **12 (unchanged)** |

**The worst-tick problem disappeared on its own, and not one cycle count changed** — the clock is purely a divisor. `chip_init_at(CpuClock)` went into `iot-chip-esp`.

### The data cache and the FPU

ESPHome's AEC sdkconfig is 240 MHz + 64 KB data cache + 64 B cache line; the last two are verbatim the footnote on ESP-SR's performance table, and without them ESP-SR refuses to start outright. **But esp-hal 1.2 has no S3 cache configuration API**, and esp-metadata does not expose the eFuse field either — ESP-SR "refusing to start" rather than "configuring it" says the size is a boot-time property.

The IPC puzzle is not explained by it either: the reference FIR, with the smallest working set (5.2 KB), is the fastest, and **read-only beats read-write**; the S3 data cache is write-back, and writing back the same location every sample per tap is the worst pattern for one — which also explains why stride 4 saves 76% outright (writes divided by 4).

`[measured]` A same-shaped f32 reference loop runs **>120 seconds**, its i32 twin 140 ms, and the binary carries libgcc's soft-float helpers: **the FPU is off on `xtensa-esp32s3-none-elf`; floating point runs in software emulation.**

## The timer calibration was deleted

`[test]` Three versions of the calibration were rejected: `acc += 1` strength-reduced to `acc += 64` (reading 85 GHz); an LCG, which is exactly InstCombine's pop idiom (251 MHz); adding `black_box` stopped the folding but cost ~100 cycles per barrier (2.34 MHz).

**The software calibration of cycles/MAC was deleted in the end**; its replacement is the reference loop: do not guess the clock, run a known workload in the same image, on the same board, under the same build, and take the ratio back. The clock itself is read directly with `cpu_clock()`. Microseconds are reliable: the systimer runs off XTAL (40 MHz × 0.4 = 16 MHz, `ticks >> 4`), independent of the CPU clock.

## Literature alignment: three rejected, one that should not have been changed

- **PNLMS / IPNLMS: no.** The benefit appears only when the echo path is **sparse**, and the main application is line/network echo cancellers; a dispersive acoustic path gets essentially nothing.
- **Round-robin subset partial update: no, and it is a downgrade.** "Update once every P iterations" and "update P times per step" converge identically; the subset version actually loses and has to press the step from 0.004 to 0.001 to catch up. The current implementation is already the better one.
- **Hybrid open/closed-loop double-talk detection: changed, then withdrawn.** Three statistics compared sample by sample on one room path, **bit-identical at every level**; the binding constraint is the `loud` level gate, not correlation — with a talker peak of 4000 the residual mean square is 43% under the threshold and the correlation is never read at all. Withdrawn, `update` keeps two arguments; `a_talker_below_the_level_gate_is_not_detected` stays to pin the blind spot.
- **Two-filter Bi-LMSM: deferred.** Doubles the multiply-adds, and steady-state ERLE 61.0 dB against a 15 dB bar leaves no problem for it to solve.
- **Frequency domain / multi-delay filter: rejection stands.**

## The memory accounting was once a lie

`state_bytes()` counted `ring + taps` and **covered only the filter**:

| | what the old function reported | measured on the board | measured on host | under-reported |
| --- | ---: | ---: | ---: | ---: |
| L=16 | 450 B | **2,592 B** | 2,616 B | 5.8× |
| L=128 | 898 B | **3,040 B** | 3,064 B | 3.4× |

The board reads 24 B under the host (xtensa `usize` is 4 bytes) — **quoting this number requires saying which target it was measured on**. What it missed is `DelayEstimator`'s 2,096 B (two `[i16; 512]`). Two tests let it survive, because the assertions were the wrong function's definition (`assert_eq!(bytes, ring + taps)` is vacuously true; `assert!(bytes < 1024)` passes on the lie).

Now `state_bytes<L>()` is `size_of::<Canceller<L>>()`, with L a const generic — **a runtime argument would let the caller pass a number the compiler cannot check, which is exactly why it drifted**.

## The reference source: the write side is too early, so the read side follows the play cursor

`[measured]` "Take the digital tap from `render_slice`" does not work, and the reason is **the right quantity in the wrong place**: `render_slice` is the write side, the transmit ring is 24 × 960 B = 5,760 frames, which at 48 kHz is **120 ms of audio still in flight**; while the delay search covers only `MAX_DELAY = 64` samples = 4 ms, **thirty times outside the window**, so the search would answer "not found".

`[test]` The difference pins the threshold: an offset of 0 frames cancels normally, **1 frame still cancels**, `MAX_DELAY + 1` frames leaves the echo essentially intact. **The unrecoverable boundary lies outside the search window, not at one frame.**

The wiring shape:

- **The write side taps as before** (`render_slice` gives one sample per **frame** — both slots carry the same stream, and tapping per slot would halve the rate), while **the read side follows the play cursor**: `Es8311Tx::advance_play_cursor` derives how far the wire has travelled from the DMA's free space and feeds the delta to `ReferenceLog::played`. **No method is added to `Speaker`**; instead a shared cell is published downstream, one direction only, from the speaker.
- **The shared cell crosses two executors**: the feed is on the Priority2 interrupt, the folding in the cooperative `input_task`, so it is a `CriticalSectionRawMutex` cell (`bsp-esp/virtual_components/reference.rs`), **taken once per feed and once per poll, never once per sample**.
- **Where it sits**: the decimator in core (`drivers/audio/decimator.rs`, taking its phase from the frame number rather than a free-running counter, since a phase mismatch between the two streams is a silent failure), the reference shadow buffer in core (`drivers/aec/reference.rs`), the tap on the bsp transmit side, the pairing on the bsp capture side, and the wiring in `Board::new`.
- **Sizes computed from geometry**: `REFERENCE_SAMPLES = ⌈(5 760 + 2 880 + 192) / 3⌉ = 2 944`, with a `const _: () = assert!` pinning that it holds the whole runway; the capture side has another assertion that its ring is three polls deep.

`[test]` `at_play_cursor`'s **index unit**: the ring is addressed in **kept samples** while the counter counts **frames**. The first version used `written % N` with `written` incrementing per frame, so only one slot in three was ever written — **every test green, every sample zero**. It now asserts specific sample values (`frames(n) = n × 97`) rather than indices.

### Three errors that read perfectly normally and produce nothing but garbage

1. **"Free space" is an occupancy, not a position**: the DMA frees ring bytes and the CPU refills them at once, so free space measures **how much is queued**, not where the wire is. Treated as a position, at boot the ring holds a whole ring of prefilled silence with not a byte sent, yet the reading says the wire is a whole ring ahead — `played` starts at 5,760, every pair is garbage, and the logs look normal. The fix moves the arithmetic into core (`wire_position`) and counts the prefill: `wire_position = pushed_frames − (ring_frames − free_bytes / frame_bytes)`. Two tests: at boot it must read 0, not 5,760; and a freed amount greater than the pushed amount must never report ahead of the pushed count. **The two numbers must be taken at the same instant.**
2. **The two streams run in opposite directions, and zipping them directly mispairs the whole run**: the microphone walks forwards (`scratch_mic[0]` is the oldest frame), while the reference log can only be read backwards (`out[0]` is the newest frame on the wire right now). Zipped directly, the oldest microphone pairs with the newest reference, every pair is wrong by the length of the run, and the filter still converges on something. The fix **reverses** the reference back into time order in `pair`. `a_reference_run_read_newest_first_pairs_once_reversed` pins it.
3. **The microphone ring's latency was not counted, a 60 ms skew**: when the ring is drained, its newest frame was captured 3 poll periods = 60 ms ago, while `far[0]` is what is on the wire right now. Pairing directly pairs every sample with a reference **60 ms newer** — **fifteen times outside the search window**. The fix passes the ring depth measured before the drain into the pairing as a lag and reads the reference from `play_cursor − lag`; converting to kept samples **rounds up** (rounding down misaligns by less than one sample). The sizing had already paid for it: `2 944 − 960 = 1 984` samples of headroom.

**L is fixed at 16**: at 240 MHz an L=128 worst tick is 21.6 ms, while the input tick already takes 17–25 ms against a 30 ms bound — 128 taps do not fit. Going bigger is a design change.

### Off by default in the product firmware

`[measured]` A problem this work introduced itself: **the envelope still folds the raw microphone and the canceller's output is discarded**, while the canceller runs on every poll — exactly "low fidelity at high cost".

The root cause is a rate mismatch: the canceller runs at 16 kHz while the envelope is specified at 48 kHz, two slots per frame; folding the residual back in would require resampling, and **resampling for a level meter is a measurement decision nobody has made** (the 6th-order A-weighting IIR would be looking at a staircase). So it gets a compile-time switch, default false (not a Cargo feature: one measurement is not a product variant). `echo-probe` turns it on explicitly; the state stays resident at 2.6 KB — that trades time, not a branch. The panel gains **no** ERLE row.

### 12.7 KB of new resident memory

| Part | Bytes |
| --- | ---: |
| Reference log | 5,888 (2,944 `i16`, a `&'static` cell) |
| Canceller at L=16 | 2,592 |
| Microphone scratch | 1,282 |
| Reference scratch | 3,202 (960 of ring latency + 641 of this run) |
| **Total** | **12,964 (12.7 KB)** |

One-time and off the heap — `feed` may not allocate, so the log cannot be a `Vec` and its size is written down. PSRAM is still off, and these 12.7 KB do not need it.

## MIC3 as a hardware reference: the registers were read right, the link still produces nothing

`es7210.rs`'s original comment said "`REG_SDP_INTERFACE2` bit1 selects TDM", and the constant name `SDP2_NO_TDM` fixed the misunderstanding in place. The datasheet: **0x12 bit1 is `TDMIN_PDN_OFF` — the TDMIN pin's internal pull-down switch, unrelated to the serial format**; writing `0x02` turns the pull-down off, the codec stops driving the data line, and capture reads all zeros. The format is **`SP_PROTOCAL` in 0x11 (11 = DSP)**, and the channel count is **`LRCK_RATE_MODE` in 0x08 (2 = four channels, meaningful only when `SP_PROTOCAL = 11`)**. The old code wrote `0x00`, which happened to keep the pull-down on: **right result, wrong reason**.

`[measured]` With TDM on the part holds `mode 0x20`, `serial 0x63`, `interface 0x00` — exactly what the datasheet says, yet the capture reads 0 on all four slots, over the same clock table as the two-channel path. **The suspect falls on the receiver** (whether esp-hal's slot count and MCLK divider stop the ES7210's sample-rate detection from locking); this route is closed and `USE_MIC3_REFERENCE` stays off.

The diagnostic value it does have: under the two-slot configuration the four slots read almost bit-for-bit equal (2557/2558, 946/949), so **a peak cannot tell a copy from a split channel**, and the drain therefore also reports **the peak of the difference between the two slots** (zero if it is a copy).

## The delay is measured for the first time, and A/B defaults to on

`A_B_RUN` used to be off, on the grounds that only with it off can the microphone's floor with no echo be measured. But it hid something: **with the speaker silent for the whole run the canceller gets a silent reference, there is nothing to compute a correlation from, and the delay search always returns `None`** — which reads exactly like "the board has no echo path".

`[measured]` With A/B on:

```
[amplifier on — reference peaked 22876 LSB, microphone peaked 936 LSB]
321 paired this poll | ERLE 0 dB, delay Some(17), tap 13 ..., adapting
```

**The delay settles at 17 samples = 1.06 ms**, exactly the order of a desk-to-speaker distance plus a codec round trip, and the correlation clears the gate. **The path exists and the pairing works.** So A/B now defaults to on: the muted floor is still reported every window, and the delay is no longer blocked by a silent reference.

## Wide scan and path profile

`SEARCH` is only 64 samples (4 ms), so it could not distinguish "the room has no echo" from "the echo is beyond 4 ms". `DelayEstimator::scan_wide(reach)` scans out to 256 samples (16 ms), and **the grid must step one sample at a time** (the correlation peak is one sample wide).

`PROFILE_BANDS = 8`, `PROFILE_BAND = 32` (2 ms per band) accumulate each lag's normalised cross-correlation into delay bands, and `unreachable_by(taps)` gives the share of correlated energy a filter of `taps` cannot reach. `echo-probe` prints:

```
[PATH] out of reach of a filter of — 16 taps N%, 64 taps N%, 128 taps N%, 256 taps N%.
```

**Nothing is written to disk, so there is no hole; no deconvolution, so no reconstruction error; it sits beside the module that produces the correlation, so it has 79 unit tests.** It is coarser than an impulse response:

- **It is not an impulse response.** It is the correlation accumulated by lag, smeared by `WINDOW` and quantised to a band; its job is "how much of the path lies where a filter cannot reach", and one band is enough resolution for that.
- **It must not be accumulated behind a per-lag gate**: a 300‰ gate admits only the main lobe, and any room would report "a tail of zero"; it accumulates whole and subtracts the quietest band as the noise floor at read time.
- **The bottom resolves only to a few percent**; "near 0" means "below what this can resolve", not "none"; what it can resolve is the difference between two rooms.
- **It counts the correlated share**; energy uncorrelated with the reference is not something a linear filter could hold anyway.
- **Resolution is one band (2 ms).**

`[test]` Pinned: more taps never reach less; a damped room leaves far less than a live one; no path and no scan both return −1 rather than 0; the loudest band is the one the direct reflection falls in.

**Those four numbers have not been produced on the board yet**: `PATH_RUN` is off by default. **It answers "how many taps does this room need", not "what the impulse response looks like"** — the latter still does not exist, and the former is already enough to decide L.

## "Measure the impulse response" is itself a dead end

`[measured]` Dumping the microphone and deconvolving on the host broke twice, and neither failure was in the code.

1. **Clipping, and the conclusion drawn at the time was "the sweep's clock is unreliable"**: `SWEEP_PEAK_LSB` was 11,500 and the microphone recorded **32,767**, so the ADC clipped, and four analyses gave four contradicting answers. The reason given — "two independent crystals must be aligned" — does not hold on this board: both codecs are slaves sharing one MCLK, built from the same `I2S0` handle, and what goes into the DAC and comes back from the ADC is **the same sequence under the same clock**. A sine cannot measure a path (it gives the transfer function at one frequency only). The real fix was lowering `SWEEP_PEAK_LSB` to **2,500** — clipping harmonics cannot be removed by deconvolution.
2. **The control port cannot carry 16 kHz**: `B115200`, no flow control, 64 hex characters per sample per line; `log::info!` waits on the USB FIFO, and a slow host blocks the firmware — on the executor that still has to poll the capture; the capture ring is only 60 ms deep. The first version did not even report loss, and a signal with holes deconvolves into "a room shape smeared by the holes" — an ordinary, slightly wrong answer.

**Conclusion**: the only number this route can deliver has to prove it has no holes first, and the proof has to come over that already-marginal serial port. So the measurement moved back onto the board (the path profile).

## Once the delay locks: it locks, ERLE still has no number

`[measured]` Locking the delay (the first search result becomes the lock, after which it may only be dragged by `DRIFT_SAMPLES`, yielding only after `MISSES_BEFORE_MOVING` consecutive disagreements):

| Reading | Before | After |
| --- | --- | --- |
| delay | `None → 16 → 50 → 6` jumping | **26, not once moved**; 53 → 42 after moving the board, one move only |

Reproduce: `probe-echo-s3` → `flash-probe-echo-s3` → attach the serial port after reset for 30 s or more, and count how many values delay takes. Across both runs, 28 polls, only two distinct values. **"The delay search jumps around" is closed. The ERLE story is not.**

`[measured]` One intermediate firmware dumped 512 points of three channels, and the PC computed 12.3 dB (`mic_rms 20.7`, `res_rms 5.0`). **But the probe's ERLE column read `--` at the time**, the dump code has been deleted and the log was not kept, so it is **not reproducible**; the firmware's ERLE meter has **never produced a non-zero reading on the board to this day** (36 polls rechecked, all 0, including with the amplifier on). The residual waveform idea itself is right, but it needs a reproducible measurement.

## What can and cannot be said

- **Can say**: on this board the delay locks — two measurements, two placements, one move across the whole run.
- **Cannot say**: how much the linear AEC cancels on the board. Whether 12 dB is enough depends on how it sounds, and that has not been measured; this device is quiet, and in a quiet room that difference is the most audible thing there is.
- **Still missing**: nonlinear suppression. Harmonics from class-D clipping are outside what the linear model predicts, so they remain in the residual no matter how well the linear part converges.
- **The next thing to measure is the ERLE meter itself**, not the filter: it has never produced a number, so first find out why it does not accumulate.

## Open, and the edges

- **CPU passes across the board**: `@80 MHz` + stride 4 puts L=16 at 9,680 µs; at 240 MHz L=16 is 3,248 µs, L=128 11,639 µs, worst tick 21.6 ms, all inside the 30 ms bound. The USB console measured fine. The cost is slower convergence.
- **The clock is now 240 MHz, and the product firmware moved too** (`app/src/main.rs` uses `chip_init_at(_240MHz)`); the `17–25 ms` input tick was measured at 80 MHz, so read it with 3× headroom. 240 MHz's long-term stability has been measured once.
- **The update's 119 cycles/MAC is unexplained**: decimation routes around it, the root remains. Fetch and a second core are both ruled out; what is left is the memory system.
- **The onset half-second freeze defect is not fixed**; `LEAKAGE_FREEZE` and `MAX_COHERENCE` are not calibrated on this board.
- **RAM measures 3,040 B on the board** (L=128), 2,592 B at L=16, budget 4 KB.
- **The reference source is wired in but has not run in a real room**; `echo-probe` exists for that.
- **LTO is the release default for the whole workspace**, making the AEC 9.6% faster, at the cost that the probe's timing brackets get optimised away, so `AdaptiveFilter::process` carries `#[inline(never)]` — **whoever removes it makes the next CPU numbers fake**.
- **The fixed floor is not attacked**: of L=16's 9,680 µs the filter is only 3,945; the rest is the delay search 3,059 + meters 1,839 + unattributed 2,731.
- **The decimation phase** is 0 on both sides today (the transmit side arms first, frame 0 pairs to frame 0); a board that arms the microphone first must report the offset to both the reference log's phase and the capture-side decimator — **that is not automatic**.
- **`echo-probe` reports "ERLE looks good but the pairing is broken"**: with zero pairs the ERLE is always 0 (a log that does not move measures nothing), and a lapped log can leave ERLE looking normal. `EchoReport` bundles them so they cannot be read apart.
