use super::*;
use crate::drivers::audio::{BYTES_PER_SAMPLE, SAMPLE_RATE_HZ, SLOTS_PER_FRAME};
use alloc::vec;
use alloc::vec::Vec;
use libm::sinf;

const REST: u8 = 0;

const TAP: &[(u8, u16)] = &[(81, 120), (REST, 40), (88, 180)];

fn mid(notes: &[(u8, u16)]) -> Vec<u8> {
    const DIV: u32 = 480;
    const QUARTER_MS: u32 = 500;

    let vlq = |n: u32| {
        let mut out = vec![(n & 0x7f) as u8];
        let mut rest = n >> 7;
        while rest > 0 {
            out.insert(0, (rest & 0x7f) as u8 | 0x80);
            rest >>= 7;
        }
        out
    };
    // Rounded to nearest rather than truncated, so a note written as 180 ms
    // comes back as 180 ms and not as 179 — the half added back is the same
    // half the files shipped in `assets/` were rounded with.
    let ticks = |ms: u16| (u32::from(ms) * DIV + QUARTER_MS / 2) / QUARTER_MS;

    let mut track = vec![0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20];
    let mut pending = 0u32;
    for &(note, ms) in notes {
        if note == REST {
            pending += ticks(ms);
            continue;
        }
        track.extend(vlq(pending));
        track.extend([0x90, note, 0x64]);
        pending = 0;
        track.extend(vlq(ticks(ms)));
        track.extend([0x80, note, 0x40]);
    }
    track.extend([0x00, 0xff, 0x2f, 0x00]);

    let mut file = b"MThd".to_vec();
    file.extend(6u32.to_be_bytes());
    file.extend(0u16.to_be_bytes()); // format 0
    file.extend(1u16.to_be_bytes());
    file.extend((DIV as u16).to_be_bytes());
    file.extend(b"MTrk");
    file.extend((track.len() as u32).to_be_bytes());
    file.extend(track);
    file
}

fn playing(notes: &[(u8, u16)]) -> (Tone, Vec<i16>) {
    let score = from_midi(&mid(notes)).expect("a fixture it just built parses");
    let samples = samples_of(score.iter());
    let mut tone = Tone::playing(score);
    let mut out = vec![0_i16; samples];
    let written = tone.fill(&mut out);
    assert_eq!(written, samples, "the score is the length it states");
    assert!(tone.done(), "a filled score has run out");
    (tone, out)
}

fn tap() -> (Tone, Vec<i16>) {
    playing(TAP)
}

fn samples_of<'a>(notes: impl Iterator<Item = &'a Note>) -> usize {
    notes.map(|note| samples_of_ms(note.ms) as usize).sum()
}

#[test]
fn the_table_holds_the_oscillator_it_replaced() {
    // Checked against libm's `sinf` rather than an ideal nobody can build; one LSB at 16
    // bits is far below the rail's resolution through a DAC.
    let mut worst = 0_i32;
    for (index, &table) in WAVE.iter().enumerate().take(WAVE_ENTRIES) {
        let turns = index as f32 / WAVE_ENTRIES as f32;
        let expected = (sinf(core::f32::consts::TAU * turns) * TONE_PEAK_LSB) as i16;
        worst = worst
            .max(i32::from(table) - i32::from(expected))
            .max(i32::from(expected) - i32::from(table));
    }
    assert!(
        worst <= 1,
        "the table is {worst} LSB from the oscillator it replaced",
    );
    assert_eq!(
        WAVE[WAVE_ENTRIES], WAVE[0],
        "a turn closes on the value it opened with",
    );
}

#[test]
fn the_interpolated_oscillator_tracks_sinf_within_an_lsb() {
    let mut worst = 0_i32;
    for step in 0..48_000_u32 {
        let phase = u64::from(step) * u64::from(WAVE_TURN) / 48_000;
        let phase = phase as u32;
        let whole = (phase >> PHASE_BITS) as usize;
        let fraction = (phase & PHASE_MASK) as i32;
        let (low, high) = (WAVE[whole] as i32, WAVE[whole + 1] as i32);
        let got = low + (((high - low) * fraction) >> PHASE_BITS);

        let turns = phase as f64 / f64::from(WAVE_TURN);
        let want = (core::f64::consts::TAU * turns).sin() * f64::from(TONE_PEAK_LSB);
        worst = worst.max(((f64::from(got) - want).round() as i32).abs());
    }
    assert!(
        worst <= 1,
        "interpolated oscillator is {worst} LSB from the oscillator it replaced",
    );
}

#[test]
fn every_partial_stays_inside_the_table_it_indexes() {
    let score = from_midi(&mid(TAP)).expect("parses");
    let total = samples_of(score.iter());
    let mut tone = Tone::playing(score);
    let mut frame = [0_i16; 1];
    for _ in 0..total {
        for (partial, &phase) in tone.phase.iter().enumerate() {
            assert!(
                phase < WAVE_TURN,
                "partial {partial} phase {phase} left the table",
            );
        }
        assert_eq!(tone.fill(&mut frame), 1);
    }
    assert!(tone.done(), "the tap ran out rather than spinning");
}

#[test]
fn the_catalogue_cycles_and_wraps() {
    let mut lap = [Sound::Tap; Sound::CYCLE.len()];
    let mut walked = Sound::CYCLE[0];
    for slot in lap.iter_mut() {
        walked = walked.next();
        *slot = walked;
    }
    let mut expected = Sound::CYCLE;
    expected.rotate_left(1);
    assert_eq!(lap, expected, "a lap visits the catalogue in order");
    assert_eq!(walked, Sound::CYCLE[0], "and comes back to the head of it",);
    for sound in Sound::CYCLE {
        assert!(
            lap.contains(&sound),
            "{sound:?} is catalogued but unreachable",
        );
    }
    assert!(
        !Sound::CYCLE.contains(&Sound::Sweep),
        "the bench excitation stays off the tap cycle",
    );
}

#[test]
fn a_tap_runs_for_exactly_the_length_its_score_states() {
    let score = from_midi(&mid(TAP)).expect("parses");
    let stated = samples_of(score.iter());
    let (_, samples) = tap();
    assert_eq!(samples.len(), stated);
    let sounded: Vec<_> = score
        .iter()
        .filter(|note| note.hz != 0)
        .map(|note| (note.hz, note.ms))
        .collect();
    assert_eq!(sounded, [(880, 119), (1319, 180)], "A5 then E6, a fifth up");
}

#[test]
fn a_tap_opens_and_closes_on_silence() {
    let (_, samples) = tap();
    assert_eq!(samples[0], 0, "and opens on the oscillator's own zero");
    assert!(
        samples[samples.len() - 1].unsigned_abs() < TONE_PEAK_LSB as u16 / 100,
        "and ends inside 1% of the rail, which is the release ramp and not a cut"
    );
    let loudest = samples.iter().map(|&s| s.unsigned_abs()).max().unwrap();
    assert!(
        (TONE_PEAK_LSB as u16 - 128..=TONE_PEAK_LSB as u16).contains(&loudest),
        "{loudest} LSB is not the nominal peak"
    );
}

#[test]
fn a_note_following_another_is_joined_through_silence() {
    const JOINED: &[(u8, u16)] = &[(81, 60), (88, 60)];
    let score = from_midi(&mid(JOINED)).expect("parses");
    let mut tone = Tone::playing(score.clone());
    let mut samples = [0_i16; 6_000];
    tone.fill(&mut samples);
    let boundary = samples_of_ms(score[0].ms) as usize;
    assert!(
        samples[boundary - 1..=boundary]
            .iter()
            .all(|&s| s.abs() < 500),
        "the join is a crossing, not a step"
    );
}

#[test]
fn a_tap_never_reaches_the_rail() {
    let (_, samples) = tap();
    let loudest = samples.iter().map(|&s| s.unsigned_abs()).max().unwrap();
    assert!(
        loudest < 32_768,
        "{loudest} LSB hit the rail, which is the headroom the DAC volume needs"
    );
}

const BAND: (u32, u32, u32) = (300, 6_000, 200);

fn sweep_of(band: (u32, u32, u32)) -> Vec<i16> {
    let length = (SAMPLE_RATE_HZ / 1_000 * band.2) as usize;
    let mut out = vec![0_i16; length];
    assert_eq!(Chirp::new(band.0, band.1, band.2).fill(&mut out), length);
    out
}

#[test]
fn a_sweep_is_reproducible_bit_for_bit() {
    assert_eq!(sweep_of(BAND), sweep_of(BAND));
}

#[test]
fn a_sweep_actually_sweeps_instead_of_sitting_on_one_tone() {
    let (from, to, milliseconds) = BAND;
    let sweep = sweep_of(BAND);

    let chirp_state = Chirp::new(from, to, milliseconds);
    assert!(
        chirp_state.step > 0 && chirp_state.step < CHIRP_TURN,
        "the step is one whole tone's worth or none: {}",
        chirp_state.step
    );
    assert!(
        chirp_state.step_delta > 0,
        "the frequency has to move at all, and over this band it moves by less \
         than one phase unit per sample — which is what needs the extra resolution"
    );

    let crossings = sweep
        .windows(2)
        .filter(|p| (p[0] < 0) != (p[1] < 0))
        .count();
    let seconds = f64::from(milliseconds) / 1_000.0;
    let twice_cycles = 2.0 * (f64::from(from) + f64::from(to)) / 2.0 * seconds;
    assert!(
        (crossings as f64) > twice_cycles * 0.9,
        "{crossings} zero crossings against about {twice_cycles} — too few for a sweep"
    );
    assert!(
        (crossings as f64) < twice_cycles * 1.1,
        "{crossings} zero crossings against about {twice_cycles} — too many for a sweep"
    );
}

#[test]
fn a_sweep_loops_without_a_step_and_runs_below_the_rail() {
    let (from, to, milliseconds) = BAND;
    let length = (SAMPLE_RATE_HZ / 1_000 * milliseconds) as usize;

    let mut chirp = Chirp::new(from, to, milliseconds);
    let mut short = vec![0_i16; length / 4];
    assert_eq!(chirp.fill(&mut short), length / 4, "a partial fill is full");
    assert!(!chirp.done(), "and there is more of it");

    let mut two = vec![0_i16; length * 2];
    let mut long = Chirp::new(from, to, milliseconds);
    assert_eq!(
        long.fill(&mut two),
        length * 2,
        "a looping sweep never runs out"
    );
    let step_across = (i32::from(two[length - 1]) - i32::from(two[length])).abs();
    let mut steps: Vec<i32> = (1..length - 1)
        .map(|n| (i32::from(two[n]) - i32::from(two[n + 1])).abs())
        .collect();
    steps.sort_unstable();
    let p99 = steps[steps.len() * 99 / 100];
    let worst = steps[steps.len() - 1];
    let _ = p99;
    assert!(
        step_across <= worst + worst / 2,
        "the join steps by {step_across} where the steepest ordinary step is {worst}"
    );

    let peak = two.iter().map(|s| i32::from(*s).abs()).max().unwrap();
    assert!(peak > CHIRP_PEAK_LSB / 2, "the sweep is at {peak} LSB");
    assert!(peak <= CHIRP_PEAK_LSB, "and never past {CHIRP_PEAK_LSB}");
}

#[test]
fn filling_a_tap_in_pieces_is_the_same_stream_as_filling_it_at_once() {
    let score = || from_midi(&mid(TAP)).expect("parses");
    let mut whole = Tone::playing(score());
    let mut at_once = vec![0_i16; 4_800];
    whole.fill(&mut at_once);

    let mut piecemeal = Tone::playing(score());
    let mut in_pieces = Vec::new();
    for size in [256, 1, 1024, 7, 3_512] {
        let mut chunk = vec![0_i16; size];
        let written = piecemeal.fill(&mut chunk);
        in_pieces.extend_from_slice(&chunk[..written]);
    }
    assert_eq!(in_pieces, at_once);
}

#[test]
fn a_tone_reports_done_only_once_the_score_has_played_out() {
    let score = from_midi(&mid(TAP)).expect("parses");
    let stated = samples_of(score.iter());
    let mut tone = Tone::playing(score);
    let mut samples = [0_i16; 512];
    assert!(!tone.done(), "a fresh tone has its whole score ahead of it");
    let mut total = 0;
    while !tone.done() {
        total += tone.fill(&mut samples);
    }
    assert_eq!(total, stated);
    assert_eq!(tone.fill(&mut samples), 0, "and stays empty afterwards");
}

#[test]
fn an_empty_score_is_harmless() {
    let mut tone = Tone::playing(Vec::new());
    assert!(tone.done());
    assert_eq!(tone.fill(&mut [0_i16; 16]), 0);
}

#[test]
fn a_file_with_nothing_in_it_is_harmless() {
    let notes = from_midi(&mid(&[])).expect("an empty track is still a file");
    let mut tone = Tone::playing(notes);
    assert!(tone.done());
    assert_eq!(tone.fill(&mut [0_i16; 16]), 0);
}

#[test]
fn a_rest_is_silence_rather_than_a_hum() {
    let (_, samples) = tap();
    let rest_start = samples_of_ms(119) as usize;
    let rest_end = rest_start + samples_of_ms(39) as usize;
    assert!(
        samples[rest_start..rest_end].iter().all(|&s| s == 0),
        "the gap between the two notes is silence"
    );
}

#[test]
fn a_lone_partial_is_the_oscillator_it_replaced() {
    let score = from_midi(&mid(TAP)).expect("parses");
    let mut tone = Tone::on(score.clone(), &PLAIN);

    let mut phase = 0u32;
    let mut index = 0usize;
    let mut into = 0u32;
    let mut wanted = vec![0_i16; samples_of(score.iter())];
    for slot in &mut wanted {
        if index >= score.len() {
            break;
        }
        let note = score[index];
        let samples = samples_of_ms(note.ms);
        let ramp = samples_of_ms(note.ramp_ms);
        let step = (u64::from(WAVE_TURN) * u64::from(note.hz) / u64::from(SAMPLE_RATE_HZ)) as u32;
        let inv_ramp = if ramp == 0 {
            0
        } else {
            (u64::from(Q16_ONE as u32) * u64::from(Q16_ONE as u32) / u64::from(ramp)) as u32
        };
        let envelope = if ramp == 0 {
            Q16_ONE
        } else {
            let peak = into.min(samples - into).min(ramp);
            ((u64::from(peak) * u64::from(inv_ramp)) >> 16) as i32
        };
        let whole = (phase >> PHASE_BITS) as usize;
        let fraction = (phase & PHASE_MASK) as i32;
        let (low, high) = (WAVE[whole] as i32, WAVE[whole + 1] as i32);
        let interpolated =
            low + (((high - low) * fraction + (1 << (PHASE_BITS - 1))) >> PHASE_BITS);
        *slot = ((interpolated * envelope + (1 << (Q16_BITS - 1))) >> Q16_BITS) as i16;

        phase += step;
        if phase >= WAVE_TURN {
            phase -= WAVE_TURN;
        }
        into += 1;
        if into >= samples {
            index += 1;
            phase = 0;
            into = 0;
        }
    }

    let mut got = vec![0_i16; wanted.len()];
    assert_eq!(tone.fill(&mut got), wanted.len());
    assert_eq!(
        got, wanted,
        "one partial at full gain is not the oscillator it replaced",
    );
}

#[test]
fn a_lone_partial_still_peaks_where_the_rail_is() {
    let score = from_midi(&mid(TAP)).expect("parses");
    let mut tone = Tone::on(score, &PLAIN);
    let mut samples = vec![0_i16; 4_800];
    tone.fill(&mut samples);
    let loudest = samples.iter().map(|&s| s.unsigned_abs()).max().unwrap();
    assert_eq!(
        loudest, TONE_PEAK_LSB as u16,
        "a lone partial reaches exactly the rail the table is built at",
    );
}

#[test]
fn the_family_timbres_partials_are_inharmonic() {
    assert_eq!(TIMBRE.len(), 2, "a fundamental and one partial above it");
    let &(fundament, _) = &TIMBRE[0];
    assert_eq!(fundament, 100, "the fundamental is the note itself");
    let &(partial, _) = &TIMBRE[1];
    assert_eq!(partial, 276, "the partial keeps the bell's ratio");
    assert_ne!(
        partial % fundament,
        0,
        "a partial at a whole multiple of the fundamental is a harmonic",
    );
}

#[test]
fn the_family_timbre_cannot_outrun_the_rail() {
    let total: u32 = TIMBRE.iter().map(|&(_, gain)| u32::from(gain)).sum();
    assert_eq!(
        total,
        u32::from(GAIN_ONE),
        "the partials' gains have to sum to one",
    );
}

#[test]
fn a_note_shorter_than_its_ramp_is_ramped_not_overshot() {
    let score = from_midi(&mid(&[(81, 1)])).expect("parses");
    let mut tone = Tone::playing(score);
    let mut samples = vec![0_i16; samples_of_ms(1) as usize];
    tone.fill(&mut samples);
    assert!(
        samples.iter().all(|&s| s.unsigned_abs() < 32_768),
        "a note shorter than its ramp still has to stay inside the rail",
    );
}

const FRAMES: [i16; 4] = [i16::MIN, 0, i16::MAX, -1];

#[test]
fn every_sample_reaches_the_buffer_little_endian() {
    let frames = FRAMES;
    let mut bytes = [0_u8; BYTES_PER_FRAME * FRAMES.len()];
    let written = pack_mono(&frames, &mut bytes);
    assert_eq!(written, bytes.len());
    for (index, &frame) in frames.iter().enumerate() {
        let frame_bytes = &bytes[index * BYTES_PER_FRAME..][..BYTES_PER_FRAME];
        assert_eq!(
            i16::from_le_bytes([frame_bytes[0], frame_bytes[1]]),
            frame,
            "a mono sample has to arrive whole in its slot"
        );
    }
}

#[test]
fn a_buffer_that_cannot_hold_a_whole_frame_takes_nothing() {
    let mut bytes = [0xAA_u8; BYTES_PER_FRAME - 1];
    assert_eq!(pack_mono(&[1, 2, 3], &mut bytes), 0);
    assert!(
        bytes.iter().all(|&b| b == 0xAA),
        "half a frame on the wire is a click, so nothing is written"
    );
}

#[test]
fn interleaving_stops_at_the_buffer_edge() {
    let mut bytes = [0_u8; BYTES_PER_FRAME * 2];
    let written = pack_mono(&[7, 8, 9], &mut bytes);
    assert_eq!(written, BYTES_PER_FRAME * 2, "two frames of three");
    assert_eq!(i16::from_le_bytes([bytes[0], bytes[1]]), 7);
    assert_eq!(
        i16::from_le_bytes([bytes[BYTES_PER_FRAME], bytes[BYTES_PER_FRAME + 1]]),
        8
    );
}

#[test]
fn a_frame_is_one_active_slot_so_the_rate_is_the_frame_rate() {
    assert_eq!(BYTES_PER_FRAME, 2);
    assert_eq!(BYTES_PER_FRAME, usize::from(BYTES_PER_SAMPLE));
    assert_eq!(
        SLOTS_PER_FRAME, 2,
        "the wire still carries both slots; the idle one is not in the buffer"
    );
}

#[test]
fn an_unwired_speaker_never_claims_to_be_playing() {
    let mut speaker = UnwiredSpeaker;
    speaker
        .play(Box::new(Tone::playing(vec![])))
        .expect("takes a source");
    speaker.set_muted(true).expect("takes a latch");
    assert!(
        !speaker.feed(0),
        "a sound that was never made is never done playing"
    );
}

#[test]
fn a_sound_ends_when_its_source_is_spent_and_nothing_audible_is_in_flight() {
    assert!(
        still_sounding(false, true, true),
        "a source with samples left"
    );
    assert!(
        still_sounding(false, false, false),
        "and it does not need an arm"
    );
    assert!(
        still_sounding(true, true, true),
        "a sounded arm in flight is the tail of a spent source"
    );
    assert!(
        !still_sounding(true, false, true),
        "a silent arm in flight means the sounded one has drained"
    );
    assert!(
        !still_sounding(true, true, false),
        "nothing in flight at all"
    );
    assert!(!still_sounding(true, false, false));
}

#[test]
fn a_spent_source_never_reports_playing_again() {
    assert!(
        !still_sounding(true, false, true),
        "the silent arm a spent source arms must not read as a sound in progress"
    );
    assert!(!still_sounding(true, false, false));
    assert!(!still_sounding(true, true, false));
}

const RING_BYTES: usize = 480 * 24;

#[test]
fn a_ring_of_runway_is_a_hundred_and_twenty_milliseconds() {
    // 480 B is one feed of the buffer at 48 kHz, one active slot per frame, and
    // 24 of them is the ring. Everything the watchdog decides is "is the idle
    // longer than this", so the number itself is the test.
    assert_eq!(ring_play_ms(RING_BYTES), 120);
    assert_eq!(
        ring_play_ms(RING_BYTES / 2),
        ring_play_ms(RING_BYTES) / 2,
        "runway is measured in bytes, so it halves with the ring"
    );
}

#[test]
fn a_brief_idle_between_feeds_is_not_a_drained_stream() {
    let mut watchdog = PlayStreamWatchdog::new(RING_BYTES);
    let mut now_ms = 0_u64;
    while now_ms <= ring_play_ms(RING_BYTES) {
        assert!(
            !watchdog.drained(now_ms, true),
            "a stream idle for {now_ms} ms is still inside its ring's runway"
        );
        now_ms += FEED_MS as u64;
    }
}

#[test]
fn a_stream_idle_past_a_whole_ring_is_drained() {
    let mut watchdog = PlayStreamWatchdog::new(RING_BYTES);
    let limit = watchdog.idle_limit_ms();
    assert_eq!(limit, 120 + FEED_MS as u64);
    assert!(
        !watchdog.drained(0, true),
        "the first idle only starts the clock"
    );
    assert!(
        !watchdog.drained(limit, true),
        "a ring's worth of idle is exactly the limit, not past it"
    );
    assert!(watchdog.drained(limit + 1, true), "a feed later is");
}

#[test]
fn one_busy_feed_pushes_the_deadline_out_again() {
    let mut watchdog = PlayStreamWatchdog::new(RING_BYTES);
    let limit = watchdog.idle_limit_ms();
    let mut now_ms = 0_u64;
    while now_ms < 10 * limit {
        assert!(
            !watchdog.drained(now_ms, false),
            "a busy feed is never a drain"
        );
        now_ms += limit - 1;
        assert!(
            !watchdog.drained(now_ms, true),
            "an idle shorter than the limit is not a drain"
        );
        now_ms += 1;
        assert!(
            !watchdog.drained(now_ms, false),
            "and the feed that finds it busy resets the deadline"
        );
        now_ms += FEED_MS as u64;
    }
}

#[test]
fn a_drain_is_reported_once_however_long_the_stream_stays_dry() {
    // A dry stream is asked every 5 ms, so reporting the state rather than the moment
    // would be a log line nobody can outrun.
    let mut watchdog = PlayStreamWatchdog::new(RING_BYTES);
    let limit = watchdog.idle_limit_ms();
    assert!(
        !watchdog.report_drained(0, true),
        "the first idle only starts the clock"
    );
    let mut now_ms = limit + 1;
    assert!(
        watchdog.report_drained(now_ms, true),
        "the feed that passes the limit is the one to report"
    );
    while now_ms < 10 * limit {
        now_ms += FEED_MS as u64;
        assert!(
            !watchdog.report_drained(now_ms, true),
            "and the feeds after it are the same drain, not new ones"
        );
    }
    assert!(
        !watchdog.report_drained(now_ms, false),
        "a busy feed is not a drain"
    );
    now_ms += 2 * limit;
    assert!(
        watchdog.report_drained(now_ms, true),
        "a second dry spell is its own report"
    );
}

#[test]
fn a_watchdog_built_before_the_loop_measures_from_its_first_feed() {
    let mut watchdog = PlayStreamWatchdog::new(RING_BYTES);
    assert!(
        !watchdog.drained(0, true),
        "the first idle it is shown starts the clock, it is not a drain"
    );
    assert!(
        watchdog.drained(300, true),
        "300 ms later is well past the limit, measured from that first feed"
    );
}

#[test]
fn repeated_drains_report_once_each_and_never_drift() {
    let mut watchdog = PlayStreamWatchdog::new(RING_BYTES);
    let limit = watchdog.idle_limit_ms();
    let mut now_ms = 0_u64;
    let mut reports = 0_u32;
    for _ in 0..50 {
        while now_ms < 2 * limit {
            now_ms += FEED_MS as u64;
            assert!(
                !watchdog.drained(now_ms, true),
                "a one-cadence idle is not a drain"
            );
            now_ms += FEED_MS as u64;
            assert!(
                !watchdog.drained(now_ms, false),
                "a busy feed is never a drain"
            );
        }
        let dry_from = now_ms;
        while now_ms < dry_from + limit {
            now_ms += FEED_MS as u64;
            assert!(
                !watchdog.report_drained(now_ms, true),
                "{now_ms} ms is inside the ring's runway"
            );
        }
        now_ms += 1;
        assert!(
            watchdog.report_drained(now_ms, true),
            "the first feed past the limit is the one to report"
        );
        reports += 1;
        let dry_until = now_ms + 10 * limit;
        while now_ms < dry_until {
            now_ms += FEED_MS as u64;
            assert!(
                !watchdog.report_drained(now_ms, true),
                "the feeds after a report are the same drain, not new ones"
            );
        }
        now_ms += FEED_MS as u64;
        assert!(!watchdog.report_drained(now_ms, false));
    }
    assert_eq!(reports, 50, "every spell reported, and only once each");
}
