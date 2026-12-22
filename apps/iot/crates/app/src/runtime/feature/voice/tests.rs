use super::*;

fn signal() -> Vec<i16> {
    (0..OPUS_FRAME_SAMPLES)
        .map(|index| {
            let phase = (index % 36) as i32;
            let triangle = if phase < 18 { phase } else { 36 - phase } - 9;
            let ripple = (index % 5) as i32 - 2;
            (triangle * 1_300 + ripple * 400) as i16
        })
        .collect()
}

#[test]
fn audio_takes_keep_the_newest_burst_frames_and_carry_the_tail() {
    assert_eq!(audio_batch(0), (0, 0, 0));
    assert_eq!(
        audio_batch(OPUS_FRAME_SAMPLES - 1),
        (0, 0, OPUS_FRAME_SAMPLES - 1)
    );
    assert_eq!(audio_batch(OPUS_FRAME_SAMPLES), (0, 1, 0));
    assert_eq!(
        audio_batch((AUDIO_BURST_FRAMES + 3) * OPUS_FRAME_SAMPLES + 17),
        (3 * OPUS_FRAME_SAMPLES, AUDIO_BURST_FRAMES, 17)
    );
}

#[test]
fn a_partial_tail_survives_the_next_take_and_whole_frames_are_dropped() {
    let mut samples = vec![0i16; AUDIO_SAMPLES];
    for (index, sample) in samples.iter_mut().enumerate() {
        *sample = (index % 32_000) as i16;
    }
    let total = (AUDIO_BURST_FRAMES + 5) * OPUS_FRAME_SAMPLES + 17;
    let (skip, kept, remainder) = audio_batch(total);
    assert_eq!(kept, AUDIO_BURST_FRAMES);
    let first = skip;
    let last = skip + kept * OPUS_FRAME_SAMPLES;
    assert_eq!(
        first,
        5 * OPUS_FRAME_SAMPLES,
        "the oldest whole frame is dropped"
    );
    assert_eq!(last, total - remainder);
    keep_tail(&mut samples, total, remainder);
    let carried: Vec<i16> = samples[..remainder].to_vec();
    let expected: Vec<i16> = (last..total).map(|i| i as i16).collect();
    assert_eq!(carried, expected);

    let head = remainder;
    let got = 2 * OPUS_FRAME_SAMPLES;
    for (offset, sample) in samples[head..head + got].iter_mut().enumerate() {
        *sample = (total + offset) as i16;
    }
    let total = head + got;
    let (skip, kept, remainder) = audio_batch(total);
    assert_eq!((skip, kept, remainder), (0, 2, 17));
    let frames: Vec<i16> = (last..last + got).map(|value| value as i16).collect();
    assert_eq!(&samples[..frames.len()], &frames[..]);
}

#[test]
fn codecs_are_not_allocated_before_use() {
    let encoder = Encoder::new();
    assert!(encoder.encoder.is_none());
    let decoder = Decoder::new();
    assert!(decoder.decoder.is_none());
}

fn batch_of(opus: &[u8], count: usize) -> Vec<u8> {
    let mut batch = vec![count as u8];
    for _ in 0..count {
        batch.extend_from_slice(&(opus.len() as u16).to_be_bytes());
        batch.extend_from_slice(opus);
    }
    batch
}

fn encoded_frame() -> Vec<u8> {
    let pcm = signal();
    let mut encoded = [0u8; OPUS_MAX_PACKET_BYTES];
    let len = Encoder::new()
        .encode(&pcm, &mut encoded)
        .expect("encoded frame");
    encoded[..len].to_vec()
}

#[test]
fn a_file_batch_yields_each_packet_and_rejects_malformed_bytes() {
    let batch = [2, 0, 3, 1, 2, 3, 0, 2, 4, 5];
    let mut packets = [&[][..]; FILE_BATCH_PACKETS];
    let count = file_batch(&batch, &mut packets).expect("two packets");
    assert_eq!(count, 2);
    assert_eq!(&packets[..count], &[&[1, 2, 3][..], &[4, 5][..]]);
    assert_eq!(file_batch(&[], &mut packets), None, "empty");
    assert_eq!(file_batch(&[0], &mut packets), None, "zero packets");
    assert_eq!(
        file_batch(&[FILE_BATCH_PACKETS as u8 + 1], &mut packets),
        None,
        "too many packets"
    );
    assert_eq!(
        file_batch(&[1, 0, 3, 1, 2], &mut packets),
        None,
        "truncated"
    );
    assert_eq!(file_batch(&[1, 0, 0], &mut packets), None, "empty packet");
    assert_eq!(
        file_batch(&[1, 0, 3, 1, 2, 3, 9], &mut packets),
        None,
        "trailing"
    );
    let mut oversize = vec![1u8, 0x04, 0xfd];
    oversize.extend_from_slice(&[0u8; 1_277]);
    assert_eq!(
        file_batch(&oversize, &mut packets),
        None,
        "oversized packet"
    );
    let full = batch_of(&[7], FILE_BATCH_PACKETS);
    assert_eq!(
        file_batch(&full, &mut packets),
        Some(FILE_BATCH_PACKETS),
        "two hundred small packets are one batch"
    );
    let mut exact = vec![FILE_BATCH_PACKETS as u8];
    for index in 0..FILE_BATCH_PACKETS {
        let len = if index < 34 { 161u16 } else { 162u16 };
        exact.extend_from_slice(&len.to_be_bytes());
        exact.extend(core::iter::repeat_n(7u8, usize::from(len)));
    }
    assert_eq!(exact.len(), FILE_BATCH_BYTES - 1);
    assert_eq!(
        file_batch(&exact, &mut packets),
        Some(FILE_BATCH_PACKETS),
        "a batch at the byte cap is accepted"
    );
    let mut over = exact;
    over.push(0);
    assert_eq!(over.len(), FILE_BATCH_BYTES);
    let mut packets = [&[][..]; FILE_BATCH_PACKETS];
    assert_eq!(
        file_batch(&over, &mut packets),
        None,
        "a batch whose frame would exceed 32 KiB"
    );
}

#[test]
fn a_voice_frame_round_trips_and_allocates_each_codec_lazily() {
    let pcm = signal();
    let mut encoder = Encoder::new();
    let mut packet = [0u8; OPUS_MAX_PACKET_BYTES];
    let len = encoder
        .encode(&pcm, &mut packet)
        .expect("the encoder produces a packet");
    assert!(len > 0 && len <= OPUS_MAX_PACKET_BYTES);
    assert!(encoder.encoder.is_some());

    let mut decoder = Decoder::new();
    let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
    let count = decoder
        .decode(&packet[..len], &mut decoded)
        .expect("the decoder reads the packet");
    assert_eq!(count, OPUS_FRAME_SAMPLES);
    assert!(decoder.decoder.is_some());
    let energy: i64 = decoded
        .iter()
        .map(|&sample| i64::from(sample) * i64::from(sample))
        .sum();
    assert!(
        energy > 1_000_000_000,
        "decoded voice is not silent: {energy}"
    );
}

#[test]
fn longer_frames_decode_at_their_full_length() {
    for samples_count in [640, 960] {
        let samples: Vec<f32> = (0..samples_count)
            .map(|index| ((index % 40) as f32 - 20.0) / 64.0)
            .collect();
        let mut encoder = OpusEncoder::new(
            SampleRate::Hz16000,
            Channels::Mono,
            Application::RestrictedCelt,
        )
        .expect("encoder");
        let mut packet = [0u8; OPUS_MAX_PACKET_BYTES];
        let len = encoder
            .encode(&samples, samples_count, &mut packet)
            .expect("long frame");
        let mut decoder = Decoder::new();
        let mut decoded = [0i16; MAX_OPUS_FRAME_SAMPLES];
        assert_eq!(
            decoder.decode(&packet[..len], &mut decoded),
            Some(samples_count)
        );
    }
}

#[test]
fn sessions_allocate_lanes_per_packet_kind_and_flush_only_the_file_lane() {
    use iot_core::drivers::mixer::Mixer;

    let mixer = Mixer::new();
    let live = mixer.open().expect("live channel");
    let file = mixer.open().expect("file channel");
    let hub = VoiceHub::new();
    let id = hub.open(live, file);
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        let session = slots.iter().flatten().next().expect("session");
        assert!(session.live_packets.is_none() && session.file_packets.is_none());
    });

    let pcm = signal();
    let mut encoded = [0u8; OPUS_MAX_PACKET_BYTES];
    let len = Encoder::new()
        .encode(&pcm, &mut encoded)
        .expect("encoded frame");
    let packet = Packet::new(LANE_IN, &encoded[..len]).expect("packet");
    hub.push_live(id, &packet);
    hub.push_file_batch(id, &[1, 0, 0]);
    assert_eq!(hub.dropped(), 1, "a malformed batch was not counted");
    assert_eq!(hub.rejected_batches(), 1);
    hub.push_file_batch(id, &batch_of(&encoded[..len], 1));
    hub.flush_file(id);
    assert_eq!(hub.flushes(), 1);
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        let session = slots.iter().flatten().next().expect("session");
        assert!(session.live_packets.is_some() && session.file_packets.is_some());
        let file_lane = session.file_packets.as_deref().expect("file lane");
        assert_eq!(
            session.file_last,
            file_lane.head(),
            "flush kept queued file packets"
        );
        assert_eq!(file_lane.pending(), 0, "flush did not publish the cut");
        let live_lane = session.live_packets.as_deref().expect("live lane");
        assert_eq!(session.live_last, 0);
        assert!(live_lane.behind(0) > 0, "flush dropped the live packet too");
    });
    assert!(hub.pending());

    let mut inbox = [Packet::ZERO; 1];
    let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
    assert_eq!(hub.decode(&mut inbox, &mut decoded), OPUS_FRAME_SAMPLES);
    assert!(!hub.pending());
    let (live, file) = hub.close(id).expect("closed session");
    mixer.close(live);
    mixer.close(file);
    assert!(
        hub.sessions
            .lock(|slots| slots.borrow().iter().all(Option::is_none))
    );
}

#[test]
fn full_packet_lanes_reject_a_whole_batch_and_count_it() {
    use iot_core::drivers::mixer::Mixer;

    let mixer = Mixer::new();
    let live = mixer.open().expect("live channel");
    let file = mixer.open().expect("file channel");
    let hub = VoiceHub::new();
    let id = hub.open(live, file);
    let packet = Packet::new(LANE_IN, &[1]).expect("packet");
    let batch = batch_of(&[1], FILE_BATCH_PACKETS);
    hub.push_file_batch(id, &batch);
    assert_eq!(hub.dropped(), 0);
    assert_eq!(hub.rejected_batches(), 0);
    hub.push_file_batch(id, &batch);
    assert_eq!(hub.dropped(), 1);
    assert_eq!(hub.rejected_batches(), 1);
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        let session = slots.iter().flatten().next().expect("session");
        let lane = session.file_packets.as_deref().expect("file lane");
        assert_eq!(
            lane.pending(),
            FILE_BATCH_PACKETS,
            "a batch without full room partly entered the lane"
        );
    });

    for _ in 0..LIVE_SLOTS {
        hub.push_live(id, &packet);
    }
    hub.push_live(id, &packet);
    assert_eq!(hub.dropped(), 2);
    assert_eq!(hub.rejected_batches(), 1);
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        let session = slots.iter().flatten().next().expect("session");
        assert_eq!(
            session
                .live_packets
                .as_deref()
                .expect("live lane")
                .pending(),
            LIVE_SLOTS
        );
    });
}

#[test]
fn decode_leaves_a_packet_queued_when_the_mixer_ring_is_full() {
    use iot_core::drivers::mixer::{Mixer, STREAM_RING_SAMPLES};

    let mixer = Mixer::new();
    let live = mixer.open().expect("live channel");
    let file = mixer.open().expect("file channel");
    let hub = VoiceHub::new();
    let id = hub.open(live, file);
    let pcm = signal();
    let mut encoded = [0u8; OPUS_MAX_PACKET_BYTES];
    let len = Encoder::new()
        .encode(&pcm, &mut encoded)
        .expect("encoded frame");
    let packet = Packet::new(LANE_IN, &encoded[..len]).expect("packet");
    hub.push_live(id, &packet);
    assert!(live.push(&vec![0i16; STREAM_RING_SAMPLES]));
    assert_eq!(live.room(), 0);

    let mut inbox = [Packet::ZERO; 1];
    let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
    assert_eq!(hub.decode(&mut inbox, &mut decoded), 0);
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        let session = slots.iter().flatten().next().expect("session");
        assert_eq!(session.live_last, 0);
        assert_eq!(
            session
                .live_packets
                .as_deref()
                .expect("live lane")
                .pending(),
            1,
            "a full ring consumed the packet anyway"
        );
    });
    live.flush();
    // The feed observes the cut and releases the flushed samples before decoding resumes.
    let mut out = [0i16; 6];
    mixer.fill(&mut out);
    assert_eq!(hub.decode(&mut inbox, &mut decoded), OPUS_FRAME_SAMPLES);
}

#[test]
fn decode_rotates_sessions_and_alternates_live_and_file() {
    use iot_core::drivers::mixer::Mixer;

    let mixer = Mixer::new();
    let hub = VoiceHub::new();
    let open = || {
        let live = mixer.open().expect("live channel");
        let file = mixer.open().expect("file channel");
        hub.open(live, file)
    };
    let first = open();
    let second = open();
    let pcm = signal();
    let mut encoded = [0u8; OPUS_MAX_PACKET_BYTES];
    let len = Encoder::new()
        .encode(&pcm, &mut encoded)
        .expect("encoded frame");
    let packet = Packet::new(LANE_IN, &encoded[..len]).expect("packet");
    let batch = batch_of(&encoded[..len], 3);
    for id in [first, second] {
        for _ in 0..3 {
            hub.push_live(id, &packet);
        }
        hub.push_file_batch(id, &batch);
    }
    let mut inbox = [Packet::ZERO; 1];
    let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
    assert_eq!(
        hub.decode(&mut inbox, &mut decoded),
        10 * OPUS_FRAME_SAMPLES
    );
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        for id in [first.0, second.0] {
            let session = slots
                .iter()
                .flatten()
                .find(|session| session.id == id)
                .expect("session");
            let live = session.live_packets.as_deref().expect("live lane");
            let file = session.file_packets.as_deref().expect("file lane");
            assert_eq!(live.pending(), 0, "live lane was not alternated");
            assert_eq!(file.pending(), 1, "file lane was starved or over-read");
            assert_eq!(session.live_last, 3);
            assert_eq!(session.file_last, 2);
        }
    });
}

#[test]
fn flush_then_a_new_batch_keeps_only_the_new_batch_in_order() {
    use iot_core::drivers::mixer::Mixer;

    let mixer = Mixer::new();
    let live = mixer.open().expect("live channel");
    let file = mixer.open().expect("file channel");
    let hub = VoiceHub::new();
    let id = hub.open(live, file);
    let old = batch_of(&encoded_frame(), 3);
    let fresh = batch_of(&encoded_frame(), 2);
    hub.push_file_batch(id, &old);
    let mut inbox = [Packet::ZERO; 1];
    let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
    assert_eq!(hub.decode(&mut inbox, &mut decoded), 3 * OPUS_FRAME_SAMPLES);
    hub.flush_file(id);
    hub.push_file_batch(id, &fresh);
    assert_eq!(hub.dropped(), 0);
    assert_eq!(hub.rejected_batches(), 0);
    assert_eq!(mixer.flushes(), 1);
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        let session = slots.iter().flatten().next().expect("session");
        let lane = session.file_packets.as_deref().expect("file lane");
        assert_eq!(lane.pending(), 2);
        assert_eq!(session.file_last, lane.head().wrapping_sub(2));
    });
    assert_eq!(
        hub.decode(&mut inbox, &mut decoded),
        2 * OPUS_FRAME_SAMPLES,
        "the old batch was decoded again or the new batch was cut"
    );
    assert!(
        !hub.pending(),
        "the old or duplicated batch packets remained"
    );
}

#[test]
fn rapid_repeated_seeks_replace_each_batch_with_the_latest() {
    use iot_core::drivers::mixer::Mixer;

    let mixer = Mixer::new();
    let live = mixer.open().expect("live channel");
    let file = mixer.open().expect("file channel");
    let hub = VoiceHub::new();
    let id = hub.open(live, file);
    let opus = encoded_frame();
    for count in [5, 3, 1] {
        hub.push_file_batch(id, &batch_of(&opus, count));
        hub.flush_file(id);
    }
    hub.push_file_batch(id, &batch_of(&opus, 2));
    assert_eq!(hub.flushes(), 3);
    assert_eq!(hub.dropped(), 0);
    assert_eq!(hub.rejected_batches(), 0);
    assert_eq!(mixer.flushes(), 3);
    let mut inbox = [Packet::ZERO; 1];
    let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
    assert_eq!(
        hub.decode(&mut inbox, &mut decoded),
        2 * OPUS_FRAME_SAMPLES,
        "an older seek batch survived or the latest one was lost"
    );
    assert!(!hub.pending());
}

#[test]
fn a_two_hundred_packet_batch_is_accepted_and_drains_in_bounded_ticks() {
    use iot_core::drivers::mixer::Mixer;

    let mixer = Mixer::new();
    let live = mixer.open().expect("live channel");
    let file = mixer.open().expect("file channel");
    let hub = VoiceHub::new();
    let id = hub.open(live, file);
    hub.push_file_batch(id, &batch_of(&encoded_frame(), FILE_BATCH_PACKETS));
    assert_eq!(hub.dropped(), 0);
    assert_eq!(hub.rejected_batches(), 0);
    hub.sessions.lock(|slots| {
        let slots = slots.borrow();
        let session = slots.iter().flatten().next().expect("session");
        assert_eq!(
            session
                .file_packets
                .as_deref()
                .expect("file lane")
                .pending(),
            FILE_BATCH_PACKETS
        );
    });

    let mut inbox = [Packet::ZERO; 1];
    let mut decoded = [0i16; OPUS_FRAME_SAMPLES];
    let mut out = vec![0i16; 20_000];
    let mut total = 0;
    for _ in 0..FILE_BATCH_PACKETS / AUDIO_BURST_FRAMES {
        let got = hub.decode(&mut inbox, &mut decoded);
        assert_eq!(got, AUDIO_BURST_FRAMES * OPUS_FRAME_SAMPLES);
        total += got;
        mixer.fill(&mut out);
    }
    assert_eq!(total, FILE_BATCH_PACKETS * OPUS_FRAME_SAMPLES);
    assert!(
        !hub.pending(),
        "packets remained after twenty budgeted ticks"
    );
}

#[test]
fn a_maximum_frame_waits_for_its_whole_ring_capacity() {
    use iot_core::drivers::mixer::{Mixer, STREAM_RING_SAMPLES};

    let samples: Vec<f32> = (0..MAX_OPUS_FRAME_SAMPLES)
        .map(|index| ((index % 40) as f32 - 20.0) / 64.0)
        .collect();
    let mut encoder = OpusEncoder::new(
        SampleRate::Hz16000,
        Channels::Mono,
        Application::RestrictedCelt,
    )
    .expect("encoder");
    let mut packet = [0u8; OPUS_MAX_PACKET_BYTES];
    let len = encoder
        .encode(&samples, MAX_OPUS_FRAME_SAMPLES, &mut packet)
        .expect("maximum frame");

    let mixer = Mixer::new();
    let live = mixer.open().expect("live channel");
    let file = mixer.open().expect("file channel");
    let hub = VoiceHub::new();
    let id = hub.open(live, file);
    assert!(file.push(&vec![1_000i16; STREAM_RING_SAMPLES - 1_000]));
    assert_eq!(file.room(), 1_000);
    hub.push_file_batch(id, &batch_of(&packet[..len], 1));

    let mut inbox = [Packet::ZERO; 1];
    let mut decoded = [0i16; MAX_OPUS_FRAME_SAMPLES];
    assert_eq!(
        hub.decode(&mut inbox, &mut decoded),
        0,
        "a maximum frame fit a ring smaller than the frame"
    );
    assert!(hub.pending(), "the refused maximum frame was consumed");

    let mut out = vec![0i16; 120_000];
    mixer.fill(&mut out);
    assert!(file.room() >= MAX_OPUS_FRAME_SAMPLES);
    assert_eq!(hub.decode(&mut inbox, &mut decoded), MAX_OPUS_FRAME_SAMPLES);
    assert_eq!(file.room(), STREAM_RING_SAMPLES - MAX_OPUS_FRAME_SAMPLES);
    assert!(!hub.pending());
}
