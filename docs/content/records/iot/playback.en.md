+++
title = "Playback Implementation Record"
weight = 10
sort_by = "weight"
[extra]
source_file_hash = "b54769db3b25d736970ac657c3bbc86aa773688b"
translated_at = "2026-12-22T08:12:47Z"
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

## Master mixer: independent channels, one-shot slots and a saturating bus

The core lives in `crates/core/src/drivers/mixer.rs` and knows audio-domain concepts only: a fixed pool of 8 stream channels (`MAX_STREAMS`) and 4 one-shot source slots (`MAX_SOURCES`). Each stream is fed 16 kHz mono i16 through a `MixHandle`; filling interpolates it 3× with integers to 48 kHz, each channel has a Q16 `Gain` for 10 ms linear fades, and channels and source slots sum in saturating i32 before clamping to `DEFAULT_PEAK = 23_000`. `Mixer::fill` runs in the feed interrupt with integer arithmetic only, no allocation, no logging and no long lock (see `Cp0Disabled`).

Channels are claimed from the pool by `Mixer::open`; first use allocates zeroed memory straight on the heap (`StreamRing::alloc_zeroed`). Closing fades the channel over the ramp first and returns the ring to the pool once the fade completes; at pool capacity a new connection may reuse a still-fading channel (cutting the remaining tail). `idle()` requires `!stopping && !flowing && !releasing && current == 0 && previous == 0` and no queued samples (`at == len && ring.behind(last) == 0`), so `done()`/`Finished` waits out the three-second hold and fade.

A gap holds the last sample; after `SILENCE_RELEASE_SAMPLES = 48_000` input intervals (three seconds) the channel enters `releasing`, fades to 0 over the ramp and releases (`flowing=false`, state cleared); a new packet during the fade restores its level. Tests: `a_gap_holds_the_last_sample_until_three_seconds_pass`; start/close fades: `a_stream_fades_in_on_start_and_fades_out_on_close`; gain ramp: `gain_ramps_to_the_requested_level`; interpolation: `a_stream_is_interpolated_three_to_one`; two-source sum and headroom: `two_sources_sum_and_the_bus_holds_its_headroom`; stacking sources and refusing a full pool: `sources_stack_and_a_full_pool_refuses_without_dropping_the_rest`; one channel's flush not touching another: `a_flush_cuts_one_stream_and_leaves_the_other_alone` and `a_flushed_stream_fades_out_then_in_at_its_new_position`; refusing a whole write to a full ring and counting it: `a_full_ring_refuses_pushes_and_counts_them`; channel reuse not playing the old tail: `a_closed_channel_can_be_reused_without_hearing_the_old_cut`.

`[test]` Business layer: after authentication each control WS session opens one live and one file channel (an 8-channel pool is up to 4 sessions); `sessions_allocate_lanes_per_packet_kind_and_flush_only_the_file_lane` pins lazy live/file packet lanes per session, `flush_file` resetting only the file decoder and cursor while keeping the live lane packets, and slot release on close; `a_file_batch_yields_each_packet_and_rejects_malformed_bytes` pins the 1–200 packet / whole-frame <32 KiB validation, `full_packet_lanes_reject_a_whole_batch_and_count_it` pins whole-batch refusal on a full lane, and `decode_leaves_a_packet_queued_when_the_mixer_ring_is_full` plus `decode_rotates_sessions_and_alternates_live_and_file` pin PCM-ring room throttling and fair rotation; `a_stream_attachment_marks_the_bus_active` and `a_channel_gets_its_own_ring_and_releases_it` pin the persistent mixer's attachment/activity and channel pool reuse. The old `Mix`/`Live`/`CUE` types and global speaker lane are gone.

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

`[tested, 2026-12-17]` Entering the Media page used to reset the volume to 60%: the page effect sent `{audio, volume:60}` as soon as it mounted, and the device's `media` handler applied `set_volume` unconditionally; tab switches also re-sent commands because React Activity re-ran effects. Now `playback::Output` remembers the accepted level and publishes it in `WebState.volume`; the page slider follows device state and sends `{volume}` only on commit. `control_media` handles only fields that are present, so a `volume`-only message leaves the microphone alone; after the multi-device console rewrite views sit on a per-device `DeviceSession`, so mounting or switching views does not resend media commands. Tests: `a_volume_change_is_remembered_for_the_page`, `a_volume_only_media_message_does_not_touch_the_microphone`, and `does not send media commands merely by booting or switching modules` in `boot.spec.tsx`.

## An underrun holds the last sample, then fades out

`[test]` `a_gap_holds_the_last_sample_until_three_seconds_pass`: when a stream runs dry it holds the last sample instead of stepping to 0 (a click); after three seconds without input it fades out over the ramp and releases; a packet during the fade pulls the gain back to its level, and a fully released stream fades in from 0 again. The implementation is in the master mixer section above.

## Half speed, an octave down, and a pop: one slot too many under MONO

`[measured]` A file played from the browser sounded twice as slow, turned a female voice into a low male one, and added a periodic pop. The byte rate on the wire was right (≈16 kB/s), so the problem was not the network but the speaker's DMA ring: `Channels::MONO` puts **one** active slot into the buffer (`BYTES_PER_FRAME` = 2 B), while the TX ring wrote two slots = 4 B per frame, and the DMA played the second slot as frames of its own — **every sample played twice**, hence half speed and an octave down. The ring then took in 16 kB/s and gave out 8 kB/s, overflowing every 105 ms, which is exactly the pop you hear (`[measured]` ring 8,000 B/s against a 16,000 B/s lane).

The fix sets `BYTES_PER_FRAME` to 2 B, makes `pack_mono` write only the active slot, takes `CHUNK_BYTES` from 960 to 480 (still a multiple of `BYTES_PER_FRAME`, so a descriptor holds whole frames) and deletes the now-redundant `CAPTURE_BYTES_PER_FRAME`. `[measured, S3 2026-12-15]` afterwards `media tone` reports `47760 bytes taken in 3.03 s = 15773 B/s, 0.99x real time` and `media audio` reports `63255 samples over 4.01 s = 15947 Hz, 98 frames, longest gap 93 ms`.

## Playback controls: two-second prefill, 200 ms batch catch-up, progress as estimated playback position

The device only knows "a byte stream plus one clear signal", so files are cut into 20 ms 48 kbit/s Opus packets in the browser (live voice stays at 24 kbit/s) and sent as `0x15` batch messages (`[0x15][count u8][u16 BE len + opus]...`, `count` 1–200, the whole frame including the lane byte <32 KiB, see `@/records/iot/https-ws.en.md`). The browser prefills 100 packets (2 s; 50-packet batches by default, with 10/25/50/100/200 selectable), then every 200 ms sends up to "estimated played + 2 s" based on `origin + elapsed`: a deficit of at most 2 s (100 packets) is caught up within bounds; once the wall clock reaches the sent frontier, it re-anchors the origin to that frontier and holds there until encoding/sending catches up — it **no longer flushes the device or skips packets that have not been encoded yet**. The encoder's `output` only stores packets; sending and progress are owned by the 200 ms pump, and `reportFile()` dedupes on `sent/total/frameMs/playing` so each encoded packet no longer pushes a React state update. A failed `sendBinary` does not advance `fileAt` and stops this tick's catch-up until the next; `flushSpeaker` reports success and pause, seek-while-playing, resume and stop handle it consistently. `FileStatus.sent` and the progress bar are therefore the **wall-clock estimate of playback progress capped by the sent frontier**, not sent bytes or packets, and cannot pass what is actually playable while encoding lags. Pause rolls the position back to `min(total, origin + floor(elapsed / 20 ms))` before flushing; resume prefills from that position and flushes; seeking while playing restarts the timer and prefill at the new position and flushes; stop rewinds to zero, stops the timer and flushes. After the last packet is sent the tail is not flushed early: the page waits until the estimated playback position reaches the whole file before clearing state and calling `onFileEnded`; that verdict relies on the device consuming at 16 kHz in real time and reads no device acknowledgement. File preparation is progressive: after decoding, one encoder emits packets in prefill-sized chunks, playback starts and `playFile` resolves once the prefill packets exist (or encoding finishes), and encoding continues in the background; switching tracks, stopping or seeking during playback invalidates the old encode task and closes its encoder, while a session token discards stale decode/encode output so a previous track cannot leak packets into the next or wedge its start. A background encode failure stops playback and reports `onError`; a failure before start rejects `playFile`. `onFileProgress` accepts `FileStatus | null` and emits `null` when no file is loaded, so the controller clears playback fields while keeping a new prepare in flight. `[test]` `media.spec.ts` covers the 200-packet / 32 KiB caps, batch options, immediate prefill, 200 ms top-ups, bounded catch-up, holding at the sent frontier without flushing or skipping while encoding lags, progress deduplication, send failure not advancing, pause/seek/stop/resume and flush-failure branches, plus progressive start, background encode failure, decode cancellation and stale encoder output on track switch; `mediaController.spec.tsx` covers background-failure state reset. The progress bar also shows elapsed/total time as `mm:ss / mm:ss` (`h:mm:ss` from an hour up, previewing the target time while dragging), formatted by `formatClock` from `FileStatus.sent/total × 20 ms`; `formatClock` covers zero, minute and hour boundaries.

On the device `0x15` is validated whole by the sender session's `push_file_batch` (`file_batch`: `count` 1–200, each packet non-empty and ≤ 1,276 B, the whole frame including the lane byte <32 KiB, no trailing bytes; malformed, truncated or oversized batches are dropped whole, never partially enqueued) before pushing into that session's lazily allocated 256-slot file packet lane (about 5.12 s at 20 ms, leaving 56 packets of headroom beyond a whole 200-packet batch); if the lane cannot hold the whole batch, the batch is refused whole and counted. The S3 control WS receive buffer is raised to 33 KiB for a 32 KiB batch plus masked-frame headroom; the C6 has no speaker and only 184 KiB of DRAM, so it stays at 8 KiB. `0x12` remains one packet per message into a 32-slot live packet lane. After authentication each control WS session opens live + file channels from the mixer's 8-channel pool, each with its own Opus decoder and a 32,768-sample (2.048 s) PCM ring; decoding first checks that the ring can hold a whole 320-sample frame and otherwise leaves the packet queued for the next tick; each coordinator tick decodes a bounded `AUDIO_BURST_FRAMES = 10` budget rotating across sessions and alternating each session's live and file lanes, with the decode inbox cut to 1 packet (saving about 11 KiB of heap). `MixHandle::push` refuses and counts a full ring instead of overwriting old samples; `{"t":"speaker"}` flushes only the sender session's file channel (clears its PCM channel and resets its file decoder/cursor), and the mixer fades the old position to zero over the ramp before fading in the new one, keeping saturating i32 summing and the `DEFAULT_PEAK = 23_000` clamp. `query:true` returns the mixer's consumed input-sample count `samples`, the refusal count `dropped` (packet-lane/batch refusals plus mixer PCM refusals), the count of whole file batches refused `rejected_batches`, the flush count `flushes`, the mid-stream PCM gaps that resumed `pcm_underruns` and missing input milliseconds `pcm_underrun_ms` (excluding tail release and flush-discarded gaps), and the device time `ms`; `VoiceHub` exposes dropped/rejected_batches/flushes. Every 2 s `playback::control_loop` logs `[PLAY] cadence` with this window's `PCM underruns <n> (<ms> ms)` at debug, promoting it to a warning on late gaps, new PCM underruns or cadence below 95%. A board with no speaker (C6) opens no channels and allocates no packet lanes or PCM rings; a PCM ring is zero-filled onto the heap when its channel opens, while packet lanes and decoders are created lazily via zeroed heap allocation on first use. The coordinator stays awake while packets are queued or a silent/fade output is still pending.

`[measured, S3 2026-12-16]` **Explicit zeroed heap allocation is mandatory**: when lazy allocation used `Box::new(Lane::new(Packet::ZERO))`, the 123,276-byte `Lane` temporary landed on the main stack first, corrupted allocator state, and reset the board with `memory allocation of 123276 bytes failed`; the same applied to the 65,536-byte `speaker()` lane. Now packet lanes (file 256 slots, live 32 slots) and each mixer PCM ring (32,768 samples ≈ 64 KiB) use `alloc_zeroed` / `Lane::alloc_zeroed()` straight to the heap with no same-sized stack temporary. `StreamChannel`'s scratch is trimmed to `MIX_FRAME.div_ceil(3) = 80` input samples (at most 80 inputs consumed per 240-output-frame chunk), shrinking the stack peak when constructing `MixerState`.

## The 1.2 s call dropout is not the codec: one TLS handshake holds core 0

`[measured, S3 2026-12-16]` `media audio --secs 8` twice gave 13,732 / 13,825 Hz with a single 1,222 / 1,274 ms gap (`longest gap`), at a different place each time. In that window the serial log carries `[TLS] the handshake refused the client: AlertReceived(CertificateUnknown)`; the run instrumented with `[WS] voice relay resumed after …` showed 1,182 ms, immediately before the same pair of TLS lines — the moment the handshake ends.

`[measured]` 32 s of idle serial capture, no client running: four failed handshakes, 6.0–9.3 s apart (something on the link keeps connecting and rejecting the certificate, which a browser tab's automatic retry does on its own). Host side, one handshake measures 1.48 / 1.77 / 2.98 s through Node's `tls.connect`.

So the gap is not the encoder overrunning its budget (5.7 ms per 20 ms frame; the 512 ms lane plus ten-frame bursts only cover gaps in the 200 ms class). The handshake holds core 0's executor in one piece, and the handshake, the WebSocket sessions, the coordinator, the codec and the paint all share that core. Related readings on the same image: `media video --fps 2` gives 4 frames in 2.91 s = 1.37 fps (baseline 1.8–2.2 fps), and `media remote --fps 2` breaks the pipe after 6 frames in 6.5 s.

`[measured, same day]` The fix was the handshake itself, not moving the codec: suites narrowed from `*_SHA384` to `*_SHA256` (SHA-384 costs 82 ms per 3 KiB on this core, SHA-256 1 ms), key exchange kept to X25519, and TLS 1.3 resumption turned on; an Ed25519 leaf was tried but browsers leave `ed25519` out of `signature_algorithms` (the handshake fails with `NoSignatureSchemesInCommon`), so the leaf stays P-256 (the derivation is in `records/iot/https-ws.md`). Audio windows on the final build: idle 15,893–16,132 Hz / 88–89 ms; one fresh handshake mid-stream 15,905–15,971 Hz / 285–397 ms; one resumed handshake 16,117–16,154 Hz / 152–215 ms; a simulated page load (one fresh plus six parallel resumed) 15,635 Hz / 324 ms; a reconnect every 1.4 s 16,077 Hz / 252 ms (619–770 ms and 9.5–11.5 kHz before). `media video --fps 2` is back to 1.82 fps, `media remote --fps 2` 2.00 fps, and `media tone` 1.02x after a reset.

`[measured]` An unrelated reading that misleads if you take it at face value: running `media tone` right after a browser-voice session gives 0.68x (the browser session's channels still occupied the master mixer with residual playback); after a reset the same command gives 1.02x. Measure playback rate from a clean boot.

`[measured, same day as Round 11]` After the four same-socket head-of-line fixes (control tick sends audio before state, `diff` paced at 100 ms, each message written as one whole frame in one TLS record, the Media page narrowing its diff subscription while full `state` stays complete), S3 `media audio --secs 8` three runs gave 15,392 / 15,680 / 16,028 Hz with longest gaps of 344–379 ms (ping max RTT 117–220 ms during the window; one further run under jitter failed at 2,105 ms), and `media remote --fps 2` held 2.00 fps with the lane still open; the user confirmed audio and picture normal in the browser. Under link jitter `media tone` read 0.80–0.92x (the tool sends on a 20 ms cadence, and a WiFi stall drains the speaker ring), 1.00x on a quiet link; rule out link jitter before reading the playback rate.

## The codec has nowhere to go: no internal stack, and `.stack` cannot grow

`[measured, S3 2026-12-16]` Moving `VoiceSystem` to core 1 failed on all three routes:

- `esp_rtos::thread::ThreadSpawner::try_new(32 KiB)` fails: the 6 MB general heap is PSRAM, a thread stack needs internal DRAM, and the serial log has only `[IOT] no 32768 B internal stack for a second-core thread`; `try_new` returns `None` and the codec stays in the coordinator.
- Growing `.stack` instead: esp-hal's link assertion requires a main stack of at least 57,344 B, 19 KiB trips `stack.x cannot move location counter backwards`, and the ceiling is about 17 KiB.
- An async task on the core-1 executor (16 KiB): `LoadProhibited` inside `esp_rtos::embassy::handle_interrupt::<2>`, followed by heap corruption.

`[measured]` Staying in the coordinator is not tight: `[VOICE] encode base 20036 B of 69960 B`, leaving about 50 KB of main stack. So `VoiceSystem` is a coordinator system and the "second stack" branch is gone.

`[measured]` Another instrument dropped in the same round: `esp_rtos::start_with_idle_hook`'s callback never ran on the S3 or the C6 within 5 s, and `start_second_core` installs its own default hook on core 1, so an "idle time" reading is not available at all; the whole `[CPU]` report was removed.

## Round 14 master mixer on-device verification (2026-12-17)

`[measured, final S3 + C6 build, changes uncommitted]` S3 and C6 were rebuilt and flashed with their own partition tables; both boot without a panic: S3 `[VOICE] encode base 19304 B of 69936 B`, `[STACK] core 1 peak 4668 B of 8192 B`; C6 `[PLAY] no speaker wired`.

- S3 three-way concurrency (Node WSS `/ws`): session A sent 50 `0x12` silent Opus frames (20 ms / 320 input samples each), session B sent five ten-packet `0x15` batches (50 frames total), and session C sent `{"t":"op","op":"playback","action":"next"}` mid-stream. `{"t":"speaker","query":true}` read 0 → 32,000 input samples after 1.8 s, exactly two lanes × 50 × 320 (the device cue consumes no input samples); 250 ms after only the file batches, it read 4,480, showing the file channel consumed independently first; `{"t":"speaker"}` on the file session then flushed only its file channel, and after 10 more live packets the counter advanced another 2,560, so the live channel was unaffected by the other session's flush. Serial had no panic or warnings.
- C6 (no speaker): the same `media`/`0x12`/`0x15`/`speaker` query sequence returned `samples: 0` with no panic or warnings on serial.

Limits: the probe used silent Opus frames, so it proves concurrent channel consumption and flush isolation, not audible mix quality or timbre; worst feed work under multiple streams was not measured here (needs the `audio`/`echo_room` probes).

## Round 15 mixer hardening and 6 KiB file frames on hardware (2026-12-17)

`[measured, S3 + C6 final build, changes uncommitted]` Both boards were flashed with their own partition tables (S3 app 4,669,968 / 6,291,456 B, C6 3,054,880 / 6,291,456 B) and booted without a panic: S3 had 6,186,352 B of heap free before the page server mounted and a core 1 stack peak of 3,020 B of 8,192 B; C6 logged `[PLAY] no speaker wired` and had 150,988 B of heap free before the page server mounted (after the control WS RX was raised to 8 KiB, the no-speaker path still allocates no channels, PCM rings or packet lanes).

- S3 `media file --secs 4` (48 kbit/s Opus, 50 packets per batch, whole frame including the lane byte ≤7 KiB, over the 8 KiB control RX): 63,680 samples / 4.04 s = 15,775 Hz (0.99× real time), 5 batches totalling 22,629 B, an average of 4,526 B per frame, `dropped 0`, `flushes 0`.
- On S3, after one malformed `0x15` (lane byte only), the `speaker` query showed `dropped` 0 → 1 with `samples` unchanged (64,640); a following `{"t":"speaker"}` moved `flushes` 0 → 1 with `samples` unchanged. No panic or warning on serial.
- On C6 the same malformed batch and `speaker` flush sequence returned `samples 0, dropped 0, flushes 0`, with no panic or warning on serial.

Limits: `media file` sends a 1 kHz tone Opus stream, proving only the consumption rate and counters for 50-packet 48 kbit/s batches over the 8 KiB RX; this round did not verify mixer timbre with concurrent streams, real browser network stalls/burst resynchronisation, or worst-case multi-stream feed ISR time. C6's lack of channel allocation rests on the no-speaker path and the free-heap reading, not a per-item heap diff. Probe scripts and logs were deleted, both boards were reset, and the changes remain uncommitted.

## Round 16 file-lane underrun fix (2026-12-17)

`[measured, S3 with temporary probes, changes uncommitted]` When the user reproduced the stutter, serial showed only `starve file` and no `starve live`; one session accumulated `gaps=57 total_ms=1215 max_ms=420`, with 5 ms gaps interleaved with large gaps caused by TLS `CertificateUnknown` handshake warnings (about 350 ms each). Temporary probes (per-role mixer-ring underruns, batch gaps/queue depth, coordinator frames over 100 ms) split the cause into two structural defects:

- File prefill was only 50 packets (1 s), while one TLS handshake holds the device executor for about 350–420 ms; a controlled `media file --secs 4` measured `64000 samples in 4.43 s = 14444 Hz` (0.90×), and serial recorded a late batch `gap_ms=1389` followed by `starve file gaps=3 total_ms=380 max_ms=365`, so a 1 s prefill cannot absorb a handshake stall.
- The mixer and packet-lane read path used `take_next`'s even/odd `seq` guard; producers using `try_push`/room-checked appends never overwrite unread data, but a concurrent append made `take_next` return 0 for the whole read, producing 5–10 ms holds. Serial recorded `aborts=1` and `aborts=2` while `ring=2320` and `ring=9120` samples were still buffered.

Fix: added `take_next_committed`, which reads append-only lanes without a `seq` abort (`StreamRing` and live/file packet lanes use it; unchecked-`push` lanes such as `MIC`/`Outgoing` keep `seq` protection); after a flush, unread old samples stay reserved until the feed observes the cut and advances its read cursor, so the producer cannot overwrite a slice the feed may still be copying. Browser file prefill is now 100 packets (2 s, two batches of 50), and the catch-up/re-anchor threshold is 2 s; `media file` prefills 100 packets too.

`[measured, S3 after the fix, temporary probes]` `media file --secs 4` gave `65120 samples in 4.07 s = 16008 Hz` (6 batches, 27361 B, 4560 B/frame, `dropped 0`, `flushes 0`) with no `starve`/`aborts` on serial; repeating under repeated TLS `CertificateUnknown` handshake warnings still gave `64800 samples in 4.05 s = 16004 Hz`, with only TLS warnings and no underrun records. The final S3 build with probes removed measured `65040 samples in 4.06 s = 16004 Hz`, and `65120 samples in 4.07 s = 15996 Hz` under concurrent TLS warnings; both gave 6 batches, 27361 B, 4560 B/frame, `dropped 0`, `flushes 0`, with no panic or underrun log on serial. The final C6 build booted with `[PLAY] no speaker wired` and no panic.

Limits: end-to-end browser listening was not re-tested after the fix; `media file` is still a 1 kHz tone, proving only file-lane consumption rate and counters. Temporary probes and logs were deleted, and all changes remain uncommitted.

## Round 17 cue completion edge, progressive file encoding and 200-packet batches (2026-12-22)

`[test]` The root cause of cues staying silent while a file or live stream plays was a completion check that watched the whole mixer for idleness: streams keep `sounding` active, so a cue's `Finished` never fired, `PlaybackState` stayed `Playing`, and later `Play` requests were dropped as replays. The fix gives `Output` its own one-shot completion edge (`cue_started`/`cue_done` plus `Mixer::has_sources()`), and `take_finished()` consumes both cue and stream edges together: a cue alone reports once, and a cue finishing beside a stream reports without marking the stream idle. `playback::`'s 25 host tests and the mixer test cover all three cases.

`[test]` Browser file playback now encodes progressively: one encoder emits packets in prefill-sized chunks, playback starts and `playFile` resolves once the prefill exists or encoding ends, and encoding continues in the background; `fileToken` invalidates stale decode/encode output after stop, track switch or seek, `failEncoding` handles pre- and post-start errors, and the progress callback can emit `null` so the controller clears playback state while preserving a new track's prepare state. The send window is `max(prefillPackets(frameMs), fileBatch)` (bounded by encoded length and total), so beyond the default 2 s prefill, switching to batch 200 lets initial play, seek and catch-up send real 200-packet frames, still split by the 32 KiB byte cap; the 200 ms pump only tops up elapsed packets, and when encoding lags it re-anchors the clock to the sent frontier and holds there without flushing or skipping unencoded packets, with `FileStatus.sent` and the progress bar never passing the sent frontier. Seeking beyond the encoded frontier while playing or paused cancels the old encode segment, starts a fresh segment at the target (stale output discarded by token), flushes the device and holds status at the old position until the target prefill or EOF is ready, then starts from the target; status never pretends the target was sent before it is ready. Seeking back before the current segment's `fileBase` must make `fileTargetReady()` return false first; otherwise it counted the unencoded `target..fileBase` range as available packets, skipped restarting the segment, and `sendFile()` refused every send at `local < 0`; backward drags now restart the encoder segment too. `[test]` `media.spec.ts`'s `sizes the lookahead to the larger batch and tops up only elapsed packets`, `catches up a window when the batch grows mid-playback`, `caps a batch at 200 packets and 32 KiB`, `holds at the encoded frontier and resumes without skipping when the encoder is slow`, `seeks beyond the encoded frontier by restarting the encoder at the target`, `restarts the encoder when a seek goes back behind the current segment`, `holds a paused seek beyond the frontier at the old position until resume`, `cancels each stale encoder segment across rapid repeated seeks`, `stops playback and reports a background encoder failure` and `drops stale encoder output and starts the next track cleanly` cover window/batch switching, beyond-frontier seek restart, backward past the segment start, stale output, holding without skipping and background failure; `mediaController.spec.tsx` covers clearing state on background failure. `iot-ui:test` passed 41 files / 357 tests and `iot-ui:typecheck` passed; `boot.spec.tsx` sets only a 15 s suite timeout (no assertion change) because the first whole-app import after `vi.resetModules()` had passed 5 s under parallel full-suite load; both `--maxWorkers=4` and default concurrency passed all 357.

`[test]` The Media page's advanced-popover Selects could not be changed because the outer Mantine `Popover` and the `Select`'s inner `Combobox` both use portals: the option list mounted under `document.body`, the click counted as an outside click, and the Popover unmounted before `onChange` ran. The fix adds `comboboxProps={{ withinPortal: false }}` to the three file Selects (frame duration, bitrate, packets per batch) and the two live-mic Selects (frame duration, bitrate), keeping options inside the popover DOM. `[test]` `mediaPanel.spec.tsx` drives both popovers with real clicks: open advanced parameters, expand the dropdown, choose `200`/`40 ms`/`96 kbit/s` or `32 kbit/s`, and assert the controller's `audioConfig` updates while the popover stays open.

Device and tool moved the `0x15` batch limit to 200 packets / whole frame <32 KiB, expanded the file packet lane to 256 slots, and raised the S3 control RX to 33 KiB (C6 stays at 8 KiB); the S3 inbound TLS record buffer remains 16 KiB because a larger WS frame spans several TLS records and accumulates in the lane receive buffer. UI batch options add 100/200 (default remains 50); `iot-tool media file` now probes one-second (50-packet) batches to stay under lane capacity while the parser cap remains 200, and prints and checks `pcm_underruns`/`pcm_underrun_ms`/`rejected_batches` (any non-zero fails). The `speaker` query ack adds those three counters with an exact-JSON test, and the tool parser requires every counter. `[test]` New device tests cover the order of a new batch after flush, rapid repeated seeks retaining only the last batch, a 200-packet batch entering and draining in bounded ticks, a 120 ms maximum frame waiting for whole PCM-ring capacity, and mid-stream PCM underruns counted once only when data resumes (tail release and flush-discarded gaps do not count); `iot-core` passed 665 tests, `iot-app` host passed 1,097, `iot-tool --lib` passed 28; `moon run iot:check-s3`, `check-c6`, `check-host`, `cargo fmt --check` and the relevant `clippy -D warnings` runs passed.

`[measured]` The final S3 build's reset boot log was healthy (`[BOOT] 0 crashed boot(s)`, `[IOT] boot complete`, `[WATCHDOG] this boot is healthy`, `[INPUT] page is now Menu`, no panic): 6,181,876 B of heap free before the page server mounted, display stack peak 20,528 B of 69,216 B, and core 1 stack peak 2,716 B of 8,192 B. The C6 no-speaker path booted on this round's earlier build with `[PLAY] no speaker wired`; final changes are covered by `moon run iot:check-c6` compilation.

`[measured, S3 direct WS probe, 2026-12-22]` Real ffmpeg libopus packets sent over `/ws` tested the file lane: a single 200-packet `0x15` batch (23,459 B) was accepted and `samples` rose 0 → 64,000 in about 4.17 s with `dropped=0`, `flushes=0`, `pcm_underruns=0`, `rejected_batches=0`; after a flush plus a 200-packet batch and two more rapid flush/seek restarts, `samples` kept advancing with no refusals or underruns; after 2.5 s idle a 100-packet batch advanced `samples` by 32,000 with no underruns.

`[measured, S3 browser end-to-end, 2026-12-22]` The bench listener served only the plain HTTP page on port 80 (port 443 refused connections), so Chrome drove `http://…/` and `ws://…/ws` while another authenticated session queried `speaker` every 250 ms over a 12 s 16 kHz mono WAV with batch 200/10 switching: batch 200 opened with frame counts `[100,107,3,10,…]` and `samples` rose 26,080 in 1.6 s; a 50% seek sent one 200-packet frame (24,602 B) with flush +1, progress reached `0:07 / 0:12` and `samples` kept rising; switching to batch 10 mid-playback and seeking 25% produced 16 frames all of 10 packets with no 200-packet frame; switching back to 200 and seeking 99% ended cleanly (`paused`, `0:00 / 0:12`), replay opened with `[100,105,5,10,10]` and a 40% seek after replay sent a 200-packet frame; rapid drags `80/20/65/10/50` at batch 200 produced flush +5 and frames `[10,120,200,200,200,200,10,…]` while `samples` kept rising; dragging while paused and resuming sent a 200-packet frame first. Throughout, `dropped=0`, `pcm_underruns=0`, `pcm_underrun_ms=0`, `rejected_batches=0`, `requestfailed=[]` and the probe exited 0; a passive serial capture during playback exited normally with no log lines (normal cadence is debug, and there were no warnings).

`[measured, S3 backward-seek fix, 2026-12-22]` After rebuilding the UI/firmware and flashing, the S3 reset boot log was healthy (`[BOOT] reset reason Some(CoreUsbUart); 0 crashed boot(s)`, `[IOT] boot complete`, `[WATCHDOG] this boot is healthy`, `[INPUT] page is now Menu`, no panic). Browser end-to-end with a 12 s WAV at the default batch 50: dragging right to 90% during playback (beyond the encoding frontier then) sent frames `[10,4,50,10]` with flush +1 and progress `0:11 / 0:12`; dragging back left to 25% then sent 14 frames `[50,50,10,…]` with flush +1, returned progress to `0:05 / 0:12`, and the two `samples` readings rose by 21,360 and 20,560, with `dropped=0`, `pcm_underruns=0`, `rejected_batches=0` and `requestfailed=[]` throughout.

Limits: S3 was verified only over plain HTTP/WS on port 80 this round; TLS/WSS was not retested, and no real network stalls or jitter were injected on the low-latency LAN, nor was human listening done. The final C6 no-speaker build was covered only by `check-c6` compilation and was not re-flashed after the final observability changes; heap/stack headroom for the 33 KiB control RX with an active WS session remains unmeasured. `cargo test -p iot-tool` still has three pre-existing `module_boundaries` failures unrelated to this round (`text/mod.rs` theme lookup, duplicate `shared/` bucket, and `host-smoke/board.rs` constructing `ScreenContext`); those paths were not touched.
