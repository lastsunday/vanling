+++
title = "Playback Implementation Record"
weight = 10
sort_by = "weight"
[extra]
source_file_hash = "c70fc8b760d815d50de51bb8e6f22c485c4b36a5"
translated_at = "2026-12-15T06:10:00Z"
+++

<!-- doc-audience: ai -->

# Playback Implementation Record

The current constraints and rejected approaches on the playback path in `apps/iot`. **AI-produced, not reviewed by a human** — see the [parent note](@/records/_index.en.md). The system description is in [Playback Semantics](@/development/iot/playback.en.md).

Each judgement is marked with its basis: **`[test]`** a matching unit test exists, **`[measured]`** a hardware measurement with a way to reproduce, **`[as-reported]`** not reproduced, kept only as a trace.

## `Cp0Disabled`: a synthesised sound crashes in the feed interrupt

`[measured]` Tapping the Speaker page to play a chime stops the device outright — screen and sound both stop, and **it does not reset**. It looks like "it hung". Root cause: `Tone::fill` executes an FPU instruction inside the Priority2 feed interrupt, raising `Cp0Disabled` (`EXCCAUSE: 0x20`), and the board stops on the first frame. **This is a property of the interrupt context, not of the arithmetic**: the same code on the cooperative executor is entirely fine.

Reproduction relies on self-triggering (send `PlaybackAction::Next` into `INTENT_BUS` every 1.2 s, taking the same path as a real light tap); the first chime crashes on its **first frame**. Automation makes every fix verification repeatable.

Two rejected hypotheses (both lead to the wrong fix):

1. **Synthesis is too expensive and starves the cooperative executor**: the worst single chime feed is 4434 µs (88.7% of the 5000 µs cadence), while Asset is just a 5 µs memcpy. So a 512-entry table plus linear interpolation was built, down to 5 µs (887×), **and the board still hung** — there is no "starves only after running a while" time condition.
2. **A table plus interpolation is enough**: the table is `f32` and the interpolation is done in `f32`, so the FPU is still executed. Temporarily reverting the oscillator to per-sample `sinf` (the only variable) **crashed the same way with the same exception**, which pinned the root cause to floating point itself.

The fix is pure integer at run time: the phase is an 8-bit fractional fixed-point index into a 1024-entry static table, the envelope is Q16, `inv_ramp` is precomputed once per note, and per sample only integer multiplies and shifts remain. The table is generated at compile time by `sine()` (`libm::sinf` is not a `const fn`); **fidelity is pinned by tests**:

| Test | What it holds |
| --- | --- |
| `the_table_holds_the_oscillator_it_replaced` | every entry within 1 LSB of `sinf` |
| `the_interpolated_oscillator_tracks_sinf_within_an_lsb` | still within 1 LSB after interpolation |
| `every_partial_stays_inside_the_table_it_indexes` | the phase never leaves the table range |

`[measured]` After the fix: 40 automated taps (20 chime + 20 asset), 0 panics, worst single feed **786 µs** (12% of the cadence), `[PLAY]` steady at 200 kHz, 0 ring dry / restart / watchdog.

**Lesson**: `audio-probe` stayed green throughout, because its feed runs on the **cooperative** executor; `HostSpeaker` in the host tests never reaches it either. **This class of bug only shows up on the interrupt executor**, so both investigation and regression have to live in the real interrupt context.

## The feed cadence owns an executor to itself

`[measured]` Under cooperative scheduling, "nothing else is running" does not hold: a capture costs 17 ms, one panel write 16 ms, and input diagnostics occupy 2470 ms of a 5000 ms window — all larger than the 5 ms cadence. In a 150-second warm-up soak the 120 ms of headroom was eaten twice, **the worst tap arriving 167 ms late**, draining the DMA outright.

So `feed_loop` goes on `FROM_CPU_INTR1` at `Priority2`, and `control_loop` (including I2C) stays on the cooperative executor. `[measured]` After the move, over 158 seconds: cadence 199.6–202.9 kHz (target 200 kHz), worst gap 6 ms, zero gaps over 20 ms, 0 ring dry / DMA restart. `Priority2` is a deliberate ceiling: one level higher would starve input and render instead.

## The boundary between the ISR and the cooperative side

`feed()` early on logged inside the interrupt (taking the log lock) and restarted the DMA (allocating a new ring): the interrupt can preempt a cooperative task holding the lock, and that task only releases after the feed returns — **a deadlock, with no reset to clear it**.

The fix splits them: `feed()` only **records** a `Recovery`, and `recover()` rebuilds on the cooperative side. `recover()` runs **under the same lock the feed interrupt also takes**, so it likewise must not log or allocate; the result comes back through `Recovery::repaired` / `restarts`, and logging stays outside the lock. The drain edge is reported by `Speaker::needs_recovery()` to the feed loop, which wakes the cooperative side with `FEED_WAKE`.

Three orderings that are counter-intuitive and easiest to get wrong:

1. `feed()` must **push before it records** — writing into a live transfer has exactly this one route, and a just-drained ring is entirely free, so this push primes the restart.
2. The buffer `stop()` returns must **never be pushed into** — it comes back whole with `pre_filled` already set, and a push would be handed the gap past the end of the ring.
3. `write()` replays the whole ring from the first descriptor — the point of priming in step 1 is that what gets replayed is this cadence's audio, not the sound that was playing when it stalled.

## Two decisions the host cannot see, so they are pure functions

`still_sounding(source_done, arm_sounded, arm_in_flight)` answers "is the sound still audible".

**Rejected**: treat a spent source as the end. **Wrong**: the arm that is playing its last frames (`arm_sounded`) has to finish first. Written the other way it is worse: a spent source keeps arming a silent ring every time, each of which answers "still going", so the phase never leaves `Playing`, and every later tap is recorded as "dropped against a sound already over" — and this error is **completely invisible on the host** (the arm only exists on the board).

The watchdog's version of the same error costs more: `tx_idle` goes high the moment the FIFO is momentarily empty, which is the normal state between two feeds; treated as a fault it tears down and rebuilds the DMA mid-sound, restarting the codec clocks and replaying a whole ring of stale audio.

`[test]` `a_spent_source_never_reports_playing_again` and `a_brief_idle_between_feeds_is_not_a_drained_stream` pin the two directions respectively; the latter walks a whole ring's play duration one cadence at a time.

## Cues add to a call

`[test]` `a_cue_adds_to_the_call_instead_of_cutting_it`: `Mix` sums the `CUE` and the playing `Live` source sample by sample with saturation, and `Finished` is reported only after both run out.

Before the change `start()` handed the page cue straight to the speaker: triggering a cue during a call left the page phase at `Playing`, the trigger was counted as a `dropped`, and the speaker kept playing the browser voice. With the mix the cue is heard during a call without cutting the voice; a cue on its own is still an ordinary single source, because `start()` brings up a `Mix` at once when the speaker is idle.

## Sound recipes

The recipe is now **the file itself**: the five `assets/*.mid` files total 488 bytes together, and any DAW can open them. **The source of truth is the `RECIPES` table in `crates/tool/src/midi.rs`**, and the `.mid` files are a build product it generates (checked in though). Changing a sound means editing one row of the table plus `moon run iot:gen-midi-assets`; if a DAW changed the file without the table, `the_files_are_what_the_recipes_generate` turns the build red.

Generating assets is not a test, so the recipe table and the generator moved out of `bsp-esp`'s test module into the dependency-free `iot-tool`. The cost is that **the two sides cannot see each other**: the only link left is the filename convention (`Rise` → `rise.mid`, and `sound_label` must say the same thing). Only `the_catalogue_names_the_same_files` can check that — it compares the `include_bytes!` list in `app/src/playback/sounds.rs` against the recipe table; without it, a rename done on one side only would pass silently and the device would play the wrong one.

**The cost of moving it out**: `lefthook.yml`'s `iot-clippy` is the last bare-metal `--workspace` in the tree, and `iot-tool` became the first std crate, so the bare-metal target immediately failed with `E0463: can't find crate for std`. **A feature cannot fix this** (`required-features` governs "which targets in a package participate in a build", not "the package itself"); the fix is `--exclude iot-tool`. The cost is that adding another host-side tool means adding one more line.

## Why the first version's five sounds did not sound like five

`[measured]` On the board the first version came back "not clear enough", and the causes quantify into three, each one landing on the earcon guidelines:

1. **`TAP` and `ERROR` used the same pitch** E6 = 1319 Hz, zero semitones apart — the only pair among the five that shares even a pitch, differing only in whether it goes up or down.
2. **The nearest pair among all 10 pairs fell within 0–5 semitones**, not one further than a perfect fourth; the total fundamental span was only 2 octaves, and four of the sounds crowded into E5–G6. The guideline asks for "two or three octaves".
3. **The note counts were `1/2/2/2/3`**, the guideline's most effective dimension, and three of the sounds take two; the lengths also clustered at 290/330/338.

The fix follows the guideline: note counts spread to 1/2/2/3/4, registers laid out a band of 3 semitones apart, no pitch shared at all, lengths spread to 200/262/312/350/384 ms. The one repeated "2-note" value falls on `ERROR` and `RISE` — the only pair whose contours are opposite.

### Why it fits: the five sounds use up the available range exactly

`[measured]` This was not designed, it was searched. Constraints: pitch 277–1760 Hz (the speaker cannot produce below that, and above it the ×2.76 partial passes 5 kHz), and neighbouring registers at least 3 semitones apart.

Result: **"bare octave + falling third + rising third", three shapes, twenty semitones in all, plus four gaps of 12, exactly 32, not one left over.** Raise the gap to 4 semitones and there is no solution.

This catalogue has no slack: move any one band sideways and it has to take its register from another. **There are only two ways to more distinctness — widen the frequency range, or reduce the number of sounds.** McGookin & Brewster 2004 measured about 30% correct identification when four earcons were presented at once.

### Why `TAP` went from two notes to three

This is the most expensive concession in this version. `TAP` is both the default sound and the boot sound, the most frequent interaction in the catalogue, and Google's rule is precisely that **the more often an interaction happens, the quieter it should be**. Three notes are 30 ms longer than two.

The guideline wants note counts, Google wants restraint, and each sits on the other's territory. `[judgement]` I chose the guideline, because the user feedback was precisely that the sounds could not be told apart; and **before listening on the board this version has not verified whether the sounds are pleasant** — this is the one change backed only by numbers, not by hearing.

### Why not an arpeggio

`RISE` was originally two rising notes, like `TAP`. The earcon guide says such a combination is easily confused, and its fix is "make the rhythms as different as possible" — **following that, the first version turned it into a four-note arpeggio** (the second version pushed the distinctness problem back once more, see the section above).

**That was wrong, and Google's own ten years of data refute it.** Their camera shutter sound originally "didn't sound anything like a shutter; it had a melody, and was very expressive", and later they deliberately subtracted:

> dialing up all individual sounds to that level often comes at the expense of the user experience. **Today, people don't really want to be hearing melodies when they're taking photos.**

> Good multisensory design often **disappears** — users might not actively notice it.

> **The more often an interaction happens, the less intrusive** that sound should be.

A functional sound that fires dozens of times a day turned into an arpeggio = draws attention = weakens the moments that really matter. **The earcon literature measures "can users tell A from B", which is a data interface; vanling is a desk companion device, and none of its five sounds binds a data parameter, so by Google's standard it should be made quieter.**

The fix became a **bare octave**, placed in the lowest register so it does not collide with `TAP`. **Why this is written down**: the basis is external product practice (Google's twelve-person full-time sound team, shipping across all its products), not an experiment of ours. The next time someone sees `TAP` and `RISE` close in register and thinks "make it more obvious", it will happen again — **overlapping registers on two sounds with different contours is not a defect, it is the design**.

### Why only two partials: the partial count is a cost

The partial count multiplies straight into the per-sample cost. `[measured]` On the board the cadence is 199.8–200.3 kHz and the worst single feed **583 µs** (11.7% of the cadence), leaving four times the headroom even with two partials. `583 µs` is lower than the 786 µs on record because `render_slice` changed from a per-frame call to a whole-slice call, saving 240 function entries per feed.

Eight partials would push the per-sample work past the 5 ms cadence. Then there are only two roads: cache a wavetable (accepting harmonics only → back to the buzzer), or lengthen the interval. **Re-measure the feed cost before adding a third partial.**

### Three names were changed

| Now | Was | Why |
| --- | --- | --- |
| `Tap` | `Chime` | `Chime` and `Bell` are near-synonyms in English and hard to tell apart side by side; `Tap` names the trigger rather than the shape of the sound |
| `Notice` | `Notify` | the old name is a verb, while `Warn`/`Error` in the same column are nouns |
| `Rise` | `Bell` | it is a bare octave rising, not a "bell"; all five share one timbre, so naming one by timbre mixes the column |

Against Google's official Material sound library: `TAP`≈`ui_tap-variant-*`, `NOTICE`≈`notification_simple-*`, `WARN`≈`alert_high-intensity`, `ERROR`≈`alert_error-*`, `RISE` has no counterpart. **What Material has and we lack is the paired state-flip sound (`ui_lock`/`ui_unlock`)**: `PlaybackAction::SetMuted` is entirely silent today, and adding that pair is a feature change. Material's three-part naming cannot be carried over: the panel's value slot is 7 glyphs, and 20 will not fit.

This page's `Cp0Disabled` section **keeps the old `Chime` spelling**: it is the record of a real fault, and renaming it would stop matching the serial log from then.

### Why MIDI rather than samples

Rejected direction: store the five sounds as PCM blobs. **The recipe at the time was a string of numbers in a comment in `audio_out.rs`**, which the build does not run, so the recipe and the code could drift apart with nobody noticing; and a 31 KB binary shows nothing at all in a `git diff`.

MIDI does not solve synthesis capability (it carries no timbre, and neither version has a per-note envelope); it solves **provenance**: a standard format, openable and editable, with changes readable in a PR. The cost is that `ramp_ms` retreats from declared to inferred.

### Why the partials must be inharmonic

`TIMBRE = [(100, 180), (276, 76)]`. **2.76 is the second-partial ratio of a real bell**; integer multiples only sound like a buzzer. `the_family_timbres_partials_are_inharmonic` pins 276 and asserts it is not a whole multiple of 100; `the_family_timbre_cannot_outrun_the_rail` pins that the gains sum to full scale (two partials that line up and push past full scale are a click at the end).

### A single partial must equal the synthesis it replaced

`[test]` `a_lone_partial_is_the_oscillator_it_replaced`: `Tone::on(score, &PLAIN)` goes through a single full-gain partial and is compared sample by sample against **the synthesis it replaced, written out verbatim in the test**, across the whole score (16,000 samples). Writing it as a reference implementation rather than pasting 16 numbers: a pasted array only pins 16 samples.

## Whether the tests really watch: the break test

A green test run only proves the code was executed. There is one way to tell whether a test is useful: **break the invariant it holds on purpose and confirm it goes red** (change the product code → run the test → restore → compare shasums to confirm the working tree is back).

`[measured]` 15 candidates **all turned red**, and the 4 added this time **all turned red**. Representative rows:

| Break | Test |
| --- | --- |
| one synth table entry off by 4 LSB | `the_table_holds_the_oscillator_it_replaced` |
| watchdog decides straight off `tx_idle` | `a_brief_idle_between_feeds_is_not_a_drained_stream` |
| HPF write order `0x0A`/`0x2A` swapped | `es7210` MockI2c trace |
| knock drops the quiet residual threshold | `recognizer` knock/turn |
| gesture pairing distance widened by 200 px | `input` double-tap window |
| partial ratio 2.76 changed to the integer 3 | `the_family_timbres_partials_are_inharmonic` |
| ramp inference `min(ms/4,40)` → `min(ms/2,40)` | `a_note_ramps_at_both_of_its_ends` |

**Conclusion: among the 342 there are no decorative tests, and not one was deleted.** A pass once grouped 4 "suspected duplicates" by name similarity, and reading each showed they test different objects (`spl()` calls `dbfs()` internally; the two `off_…` assert different counters) — **deleting tests by name deletes real coverage**. The count is not the problem, readability is: a new test must land in some row of the invariant index table; when a row goes from "turns red" to "always green", it is no longer a test.

## `signal_loopback` was once judged backwards because the measurement premise was wrong

`[measured]` The earlier documentation said `with_signal_loopback(false)` and asserted that `true` "restarts the capture DMA over and over". That measurement was taken while RX still owned the BCLK/WS pins: `rx_slave_mod=1` makes RX drive the pins while also being a slave, a self-contradictory combination — what broke was "pin ownership + slave mode", not loopback. With the pins handed back to TX, `loopback=true` is the only arrangement that feeds both codecs at once. The conclusion's direction was reversed once, so the development doc now explains it by mechanism rather than recording "measured: it blows up".

## First boot with an ES8311 that did not answer: the probe swallowed the init error

`[measured]` On the first boot after flashing, the log reported `[HW] speaker 0x18 absent`, `[PLAY] no speaker wired`, and the Speaker page was missing from the cycle entirely; after 4 resets all 7 devices were present.

Root cause: `probe_es8311` read `chip_id` and then ran `es8311.init().ok().map(|()| es8311)` — with the ID right and `init` NACKing, `ok()` dropped the error and returned `None`, leaving only "not found" in the log. More importantly, `Option<Es8311>` was treated as **the wiring fact** at the same time: one probe failure deleted the page from navigation, and the user saw "this board has no speaker".

The fix:

- `probe_es8311` no longer returns `Option`: `Es8311::with_alternate` comes back with both addresses, and the boot-time `retry(3, 20 ms)` only logs.
- `StartableCodec::ensure_started()` starts lazily on the first tap, tries both addresses and remembers the one that answers; the shared I2S clock is decided by board wiring.
- A page's absence is decided only by `Backed` (wiring); device health goes through `Health::Down(reason)` / `Speaker::fault()`, the page writes `NO OUT` + the reason, and a tap is the retry.
- The same shape applies to Audio (`NO IN`, retry every 1 s and discard stale samples) and Camera (`NO CAM`, retry `receive` + bring-up every 5 s).
- `plays` now counts worker-confirmed `PlaybackAction::Started`, so a failed attempt leaves no false "it played" reading.

`[test]` `a_codec_that_nacked_its_bring_up_starts_on_a_later_attempt`, `a_silent_part_is_named_as_not_answering`, the Speaker page refusal/retry tests, the Audio/Camera fault readout tests.

`[measured]` Temporarily made `ensure_started` fail the first 3 times and booted with `IOT_BOOT_PAGE=speaker`: the serial log showed `ES8311 deferred, retrying on the first tap`, `[HW] speaker 0x18 degraded: not running`, `[IOT] boot page is Speaker` (the page did not disappear); 3.16 s later, at the first `[PLAY] Tap`, it printed `codec answered after retry`.

## The volume slider did nothing: the default implementation swallowed the write

`[measured]` Sliding the UI to 0 and to 100 sounded the same, while the log claimed success. The cause was that `BoardSpeaker` forwarded `Speaker`'s playback methods but not `set_volume`, so the call fell through to the trait default `Ok(())` and `Es8311::write_volume` was never called.

The fix forwards `BoardSpeaker::set_volume` to `Codec` explicitly; `Silent` keeps returning `Ok` (a board with no codec should not report an error). `[test]` `the_board_output_passes_a_volume_to_its_codec` asserts the percentage really reaches the codec, `a_volume_percentage_slides_inside_the_usable_range` asserts it becomes a `REG_DAC_VOLUME(0x32)` value between 0x5B and 0xB3, and `a_board_with_no_codec_accepts_a_volume_without_one` pins the no-codec path.

## A call underrun holds the last sample

`[test]` `Live` no longer fills with 0 when there are no new bytes: the samples are contiguous, so a jump to 0 is an audible click. It holds the last sample until the three-second silence exit, and `pull` on the `ws` side follows the same rule. `a_gap_holds_the_last_sample_instead_of_dropping_to_silence` pins it.

## Half speed, an octave down, and a pop: one slot too many under MONO

`[measured]` A file played from the browser sounded twice as slow, turned a female voice into a low male one, and added a periodic pop. The byte rate on the wire was right (≈16 kB/s), so the problem was not the network but the speaker's DMA ring: `Channels::MONO` puts **one** active slot into the buffer (`BYTES_PER_FRAME` = 2 B), while the TX ring wrote two slots = 4 B per frame, and the DMA played the second slot as frames of its own — **every sample played twice**, hence half speed and an octave down. The ring then took in 16 kB/s and gave out 8 kB/s, overflowing every 105 ms, which is exactly the pop you hear (`[measured]` ring 8,000 B/s against a 16,000 B/s lane).

The fix sets `BYTES_PER_FRAME` to 2 B, makes `pack_mono` write only the active slot, takes `CHUNK_BYTES` from 960 to 480 (still a multiple of `BYTES_PER_FRAME`, so a descriptor holds whole frames) and deletes the now-redundant `CAPTURE_BYTES_PER_FRAME`. `[measured, S3 2026-12-15]` afterwards `media tone` reports `47760 bytes taken in 3.03 s = 15773 B/s, 0.99x real time` and `media audio` reports `63255 samples over 4.01 s = 15947 Hz, 98 frames, longest gap 93 ms`.

## Playback controls: progress, pause and stop live in the browser

The device only knows "a byte stream plus one clear signal", so progress, pause, stop and seeking are all computed in the browser: a file is cut into 50 ms frames on the `0x12` lane, the bar reads the bytes sent (the percentage only calls `setState` when it changes, so a 50 ms cadence does not repaint React every frame), pause stops sending, and stop stops sending and then sends `{"t":"speaker"}` so the device flushes what the speaker lane has not played yet (`media::flush_speaker()` / `take_speaker_flush()`). Without the flush a pause leaves up to a lane's worth (128 ms) behind, and a stop has to drain the whole queue.

`[test]` `a_flush_skips_the_old_position_but_keeps_what_came_after` pins that a flush only drops what sits before the position already written; the UI `media.spec.ts` covers the send cadence after pause, resume, stop and seek.
