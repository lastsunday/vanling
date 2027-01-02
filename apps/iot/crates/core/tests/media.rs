//! Decoder tests against real small fixtures plus synthesized headers for edge cases.

use iot_core::media::resample::Resampler;
use iot_core::media::{Format, MusicPlayer, OUTPUT_RATE, probe};
use iot_ui_core::shared::model::LocalMediaError;

const WAV: &[u8] = include_bytes!("data/t.wav");
const OPUS: &[u8] = include_bytes!("data/t16.opus");
const MP3: &[u8] = include_bytes!("data/m44.mp3");
const FLAC_TINY: &[u8] = include_bytes!("data/tiny.flac");
const FLAC_16: &[u8] = include_bytes!("data/t16.flac");

fn run(data: &[u8], in_chunk: usize, out_chunk: usize) -> Result<Vec<i16>, LocalMediaError> {
    let head_len = data.len().min(16);
    let mut player = MusicPlayer::open(&data[..head_len])?;
    let mut position = head_len;
    let mut idempotent = 0usize;
    let mut output = Vec::new();
    let mut buffer = vec![0i16; out_chunk.max(1)];
    loop {
        while position < data.len() && player.input_room() > 0 {
            let take = in_chunk.min(data.len() - position).min(player.input_room());
            let room = player.input_buf();
            room[..take].copy_from_slice(&data[position..position + take]);
            player.commit_input(take);
            position += take;
        }
        if position == data.len() {
            player.finish_input();
        }
        let count = player.decode(&mut buffer)?;
        output.extend_from_slice(&buffer[..count]);
        if player.is_finished() {
            break;
        }
        if count == 0 {
            idempotent += 1;
            assert!(idempotent < 1000, "player made no progress");
        } else {
            idempotent = 0;
        }
    }
    Ok(output)
}

fn run_all(data: &[u8]) -> Result<Vec<i16>, LocalMediaError> {
    run(data, 4096, 1024)
}

/// Refills the input only after the player asks for more, matching the device's streaming
/// read loop instead of filling the whole window up front.
fn run_streaming(data: &[u8], in_chunk: usize) -> Result<Vec<i16>, LocalMediaError> {
    let head_len = data.len().min(64);
    let mut player = MusicPlayer::open(&data[..head_len])?;
    let mut position = head_len;
    let mut output = Vec::new();
    let mut buffer = vec![0i16; 256];
    loop {
        let count = player.decode(&mut buffer)?;
        output.extend_from_slice(&buffer[..count]);
        if player.is_finished() {
            break;
        }
        if count > 0 {
            continue;
        }
        if position == data.len() {
            player.finish_input();
        } else {
            let room = player.input_buf();
            let take = in_chunk.min(data.len() - position).min(room.len());
            room[..take].copy_from_slice(&data[position..position + take]);
            player.commit_input(take);
            position += take;
        }
    }
    Ok(output)
}

fn wav_header(channels: u16, rate: u32, bits: u16, data_len: u32) -> Vec<u8> {
    let align = channels * bits / 8;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    bytes.extend_from_slice(&align.to_le_bytes());
    bytes.extend_from_slice(&bits.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes
}

fn ogg_crc(bytes: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &byte in bytes {
        crc ^= (byte as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04c1_1db7
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[test]
fn probe_recognizes_headers_and_rejects_empty_or_unknown() {
    assert_eq!(probe(&[]), Err(LocalMediaError::Unsupported));
    assert_eq!(probe(b"hello world"), Err(LocalMediaError::Unsupported));
    assert_eq!(probe(&[0xFF]), Err(LocalMediaError::Unsupported));
    assert_eq!(probe(WAV), Ok(Format::Wav));
    assert_eq!(probe(OPUS), Ok(Format::OggOpus));
    assert_eq!(probe(MP3), Ok(Format::Mp3));
    assert_eq!(probe(FLAC_TINY), Ok(Format::Flac));
    assert_eq!(
        MusicPlayer::open(b"not audio").err(),
        Some(LocalMediaError::Unsupported)
    );
    assert_eq!(OUTPUT_RATE, 16_000);
}

#[test]
fn wav_fixture_resamples_to_the_expected_first_samples() {
    let output = run_all(WAV).expect("wav decodes");
    assert_eq!(output.len(), 1280);
    assert_eq!(
        &output[..10],
        &[0, 497, 979, 1433, 1845, 2200, 2490, 2707, 2844, 2894]
    );
    assert!(output.iter().any(|&sample| sample != 0));
}

#[test]
fn streaming_chunk_sizes_do_not_change_decoded_samples() {
    let whole = run(WAV, 4096, 1024).unwrap();
    let tiny_in = run(WAV, 1, 1024).unwrap();
    let tiny_out = run(WAV, 4096, 1).unwrap();
    let mix = run(WAV, 37, 13).unwrap();
    assert_eq!(whole, tiny_in);
    assert_eq!(whole, tiny_out);
    assert_eq!(whole, mix);

    let opus = run(OPUS, 4096, 1024).unwrap();
    let opus_tiny = run(OPUS, 7, 3).unwrap();
    assert_eq!(opus, opus_tiny);

    let mp3 = run(MP3, 4096, 1024).unwrap();
    let mp3_tiny = run(MP3, 5, 17).unwrap();
    assert_eq!(mp3, mp3_tiny);

    let flac = run(FLAC_16, 4096, 1024).unwrap();
    let flac_tiny = run(FLAC_16, 3, 9).unwrap();
    assert_eq!(flac, flac_tiny);

    // Incremental reads expose partial frames at chunk boundaries; MP3 must buffer them
    // rather than reset its bit reservoir.
    for (data, chunk) in [(WAV, 1024usize), (OPUS, 17), (MP3, 5), (FLAC_16, 13)] {
        assert_eq!(run_streaming(data, chunk).unwrap(), run_all(data).unwrap());
    }
}

#[test]
fn wav_pcm_conversions_and_stereo_downmix() {
    // 16 kHz mono 16-bit passes through sample for sample.
    let samples: [i16; 4] = [100, -200, 300, -32768];
    let mut data = wav_header(1, 16_000, 16, 8);
    for sample in samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    assert_eq!(run_all(&data).unwrap(), samples);

    // Stereo averages channels in i32 before dividing toward zero.
    let mut data = wav_header(2, 16_000, 16, 8);
    for (left, right) in [(1000i16, 3000i16), (-1, 0)] {
        data.extend_from_slice(&left.to_le_bytes());
        data.extend_from_slice(&right.to_le_bytes());
    }
    assert_eq!(run_all(&data).unwrap(), vec![2000, 0]);

    // 8-bit unsigned mono at 8 kHz doubles through the resampler.
    let mut data = wav_header(1, 8_000, 8, 2);
    data.extend_from_slice(&[0x80, 0xFF]);
    let output = run_all(&data).unwrap();
    assert_eq!(output, vec![0, 16_256, 32_512, 32_512]);

    // 24-bit little-endian keeps the top 16 bits.
    let mut data = wav_header(1, 16_000, 24, 6);
    for bytes in [[0x00u8, 0x00, 0x80], [0xFF, 0xFF, 0x7F]] {
        data.extend_from_slice(&bytes);
    }
    assert_eq!(run_all(&data).unwrap(), vec![-32768, 32767]);
}

#[test]
fn wav_rejects_truncation_and_malformed_headers() {
    let truncated = &WAV[..WAV.len() - 100];
    assert_eq!(run_all(truncated).err(), Some(LocalMediaError::Decode));

    let mut bad_align = wav_header(1, 16_000, 16, 4);
    bad_align[32] = 4; // fmt block_align
    assert_eq!(run_all(&bad_align).err(), Some(LocalMediaError::Decode));

    let mut float_tag = wav_header(1, 16_000, 16, 4);
    float_tag[20] = 3; // IEEE float
    assert_eq!(
        run_all(&float_tag).err(),
        Some(LocalMediaError::Unsupported)
    );

    let empty_data = wav_header(1, 16_000, 16, 0);
    assert_eq!(run_all(&empty_data).err(), Some(LocalMediaError::Decode));

    let mut bad_rate = wav_header(1, 4000, 16, 4);
    bad_rate[24..28].copy_from_slice(&4000u32.to_le_bytes());
    bad_rate[28..32].copy_from_slice(&8000u32.to_le_bytes());
    assert_eq!(run_all(&bad_rate).err(), Some(LocalMediaError::Unsupported));
}

#[test]
fn opus_fixture_honors_pre_skip_and_granule_position() {
    let output = run_all(OPUS).expect("opus decodes");
    // granule 4152 minus pre_skip 312 is 3840 samples at 48 kHz, i.e. 1280 at 16 kHz.
    assert_eq!(output.len(), 1280);
    assert!(output.iter().any(|&sample| sample != 0));
}

#[test]
fn opus_rejects_bad_crc_truncation_and_foreign_codec() {
    let mut bad_crc = OPUS.to_vec();
    let last = bad_crc.len() - 5;
    bad_crc[last] ^= 0x40;
    assert_eq!(run_all(&bad_crc).err(), Some(LocalMediaError::Decode));

    let truncated = &OPUS[..OPUS.len() - 20];
    assert_eq!(run_all(truncated).err(), Some(LocalMediaError::Decode));

    // Rebuild the first page around a non-Opus packet with a valid CRC.
    let mut foreign = Vec::new();
    let packet = b"NotOpus!";
    let page = |payload: &[u8], flags: u8, granule: u64, seq: u32| {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"OggS");
        bytes.push(0);
        bytes.push(flags);
        bytes.extend_from_slice(&granule.to_le_bytes());
        bytes.extend_from_slice(&7u32.to_le_bytes());
        bytes.extend_from_slice(&seq.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.push(1);
        bytes.push(payload.len() as u8);
        bytes.extend_from_slice(payload);
        let crc = ogg_crc(&bytes);
        bytes[22..26].copy_from_slice(&crc.to_le_bytes());
        bytes
    };
    foreign.extend_from_slice(&page(packet, 0x02, 0, 0));
    foreign.extend_from_slice(&page(b"padding", 0x04, 0, 1));
    assert_eq!(run_all(&foreign).err(), Some(LocalMediaError::Unsupported));

    // An OpusHead with >2 channels is valid Opus syntax but not supported here.
    let mut head = [0u8; 19];
    head[..8].copy_from_slice(b"OpusHead");
    head[8] = 1;
    head[9] = 3;
    let mut three = page(&head, 0x02, 0, 0);
    three.extend_from_slice(&page(b"OpusTags", 0x00, 0, 1));
    three.extend_from_slice(&page(&[0xFC], 0x04, 0, 2));
    assert_eq!(run_all(&three).err(), Some(LocalMediaError::Unsupported));
}

#[test]
fn mp3_fixture_decodes_and_skips_id3_tags() {
    let plain = run_all(MP3).expect("mp3 decodes");
    assert_eq!(plain.len(), 2090);
    assert!(plain.iter().any(|&sample| sample != 0));

    let mut tagged = Vec::new();
    tagged.extend_from_slice(b"ID3");
    tagged.extend_from_slice(&[4, 0, 0]);
    tagged.extend_from_slice(&[0, 0, 0, 16]);
    tagged.extend_from_slice(&[0xAA; 16]);
    tagged.extend_from_slice(MP3);
    tagged.extend_from_slice(b"TAG");
    tagged.extend_from_slice(&[0x55; 125]);
    assert_eq!(run_all(&tagged).unwrap(), plain);
}

#[test]
fn mp3_rejects_id3_only_truncated_and_corrupt_streams() {
    let mut id3_only = Vec::new();
    id3_only.extend_from_slice(b"ID3");
    id3_only.extend_from_slice(&[3, 0, 0, 0, 0, 0, 10]);
    id3_only.extend_from_slice(b"0123456789");
    assert_eq!(run_all(&id3_only).err(), Some(LocalMediaError::Decode));

    let truncated = &MP3[..MP3.len() - 10];
    assert_eq!(run_all(truncated).err(), Some(LocalMediaError::Decode));

    let mut corrupt = MP3.to_vec();
    // Break the first frame header's bitrate/sample-rate byte; no complete frame remains.
    corrupt[2] = 0xFF;
    assert!(run_all(&corrupt).is_err());

    let mut garbage = b"ID3".to_vec();
    garbage.extend_from_slice(&[4, 0, 0, 0, 0, 0, 8]);
    garbage.extend_from_slice(&[0x11; 8]);
    garbage.extend_from_slice(&[0x22; 64]);
    assert_eq!(run_all(&garbage).err(), Some(LocalMediaError::Decode));
}

#[test]
fn flac_fixtures_decode_to_the_declared_sample_count() {
    let tiny = run_all(FLAC_TINY).expect("tiny flac decodes");
    // 320 samples at 8 kHz -> 640 at 16 kHz.
    assert_eq!(tiny.len(), 640);
    let full = run_all(FLAC_16).expect("flac decodes");
    // 1280 samples at 16 kHz.
    assert_eq!(full.len(), 1280);
    assert!(full.iter().any(|&sample| sample != 0));
}

#[test]
fn flac_rejects_truncation_corrupt_frame_and_header_only() {
    let truncated = &FLAC_16[..FLAC_16.len() - 20];
    assert_eq!(run_all(truncated).err(), Some(LocalMediaError::Decode));

    let mut corrupt = FLAC_16.to_vec();
    let last = corrupt.len() - 4;
    corrupt[last] ^= 0x10;
    assert_eq!(run_all(&corrupt).err(), Some(LocalMediaError::Decode));

    // Header only (metadata complete, no audio frames): STREAMINFO declares 1280 samples.
    let header_only = &FLAC_TINY[..42];
    assert_eq!(run_all(header_only).err(), Some(LocalMediaError::Decode));

    assert_eq!(run_all(b"fLaC").err(), Some(LocalMediaError::Decode));
}

#[test]
fn resampler_matches_decimation_and_interpolation_reference() {
    fn flush(mut resampler: Resampler, input: &[i16]) -> Vec<i16> {
        let mut out = Vec::new();
        for &sample in input {
            let mut tmp = [0i16; 4];
            let count = resampler.push(sample, &mut tmp);
            out.extend_from_slice(&tmp[..count]);
        }
        loop {
            let mut buf = [0i16; 4];
            let (count, done) = resampler.finish(&mut buf);
            out.extend_from_slice(&buf[..count]);
            if done {
                break;
            }
        }
        out
    }

    // 48 kHz decimation picks every third sample of a positive ramp.
    let ramp48: Vec<i16> = (0..48).map(|index| index * 100).collect();
    let down = flush(Resampler::new(48_000), &ramp48);
    assert_eq!(down.len(), 16);
    for (index, sample) in down.iter().enumerate() {
        assert_eq!(*sample, (index * 3 * 100) as i16);
    }

    // 8 kHz upsampling interpolates the midpoint between neighbours.
    let ramp8 = [0i16, 1000, 2000, 3000];
    let up = flush(Resampler::new(8_000), &ramp8);
    assert_eq!(up, vec![0, 500, 1000, 1500, 2000, 2500, 3000, 3000]);

    // 44.1 kHz reference computed independently with exact rational positions.
    let ramp44: Vec<i16> = (0..441).map(|index| index * 10).collect();
    let out44 = flush(Resampler::new(44_100), &ramp44);
    assert_eq!(out44.len(), 160);
    for (k, &sample) in out44.iter().enumerate().take(150) {
        let position = k * 44_100 / 16_000;
        let remainder = (k * 44_100) % 16_000;
        let left = i64::from(ramp44[position.min(440)]);
        let right = i64::from(ramp44[(position + 1).min(440)]);
        let expected = left + ((right - left) * remainder as i64) / 16_000;
        let delta = i64::from(sample) - expected;
        assert!(delta.abs() <= 1, "k={k} got={sample} expected={expected}");
    }
}
