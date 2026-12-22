use super::session::Session;
use super::{LANE_AUDIO_FILE, LANE_AUDIO_IN, MIC_HZ};
use core::num::NonZeroU32;
use opus1::{Application, Bitrate, Channels, InbandFec, OpusDecoder, OpusEncoder, SampleRate};
use std::thread;
use std::time::{Duration, Instant};

/// One Opus frame either way: 20 ms at 16 kHz mono; live packets are one message each and
/// file packets ride `0x15` batches.
pub(super) const FRAME_SAMPLES: usize = 320;
pub(super) const FRAME_MS: u64 = 20;
pub(super) const MAX_PACKET_BYTES: usize = 1_276;
pub(super) const BITRATE_BPS: u32 = 24_000;
pub(super) const FILE_BITRATE_BPS: u32 = 48_000;
pub(super) const FILE_BATCH_PACKETS: usize = 200;
/// Keep in step with `apps/iot-ui/src/media.ts`: two seconds of prefill fills the device ring.
pub(super) const FILE_PREFILL_PACKETS: usize = 100;
/// Keep in step with `apps/iot-ui/src/media.ts` and the firmware's 33 KiB S3 control RX.
pub(super) const FILE_BATCH_BYTES: usize = 32 * 1_024;
pub(super) const COMPLEXITY: u8 = 0;

/// One browser file frame: `[lane][count][u16 BE len + opus]...`, kept under 32 KiB.
pub(super) fn pack_file_batch(packets: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    if packets.is_empty() || packets.len() > FILE_BATCH_PACKETS {
        return Err(format!(
            "a file batch needs 1..={FILE_BATCH_PACKETS} packets, got {}",
            packets.len()
        ));
    }
    let length = 2 + packets.iter().map(|packet| 2 + packet.len()).sum::<usize>();
    if length >= FILE_BATCH_BYTES {
        return Err(format!(
            "a file batch of {} B is not under the {FILE_BATCH_BYTES} B cap",
            length
        ));
    }
    let mut frame = Vec::with_capacity(length);
    frame.push(LANE_AUDIO_FILE);
    frame.push(packets.len() as u8);
    for packet in packets {
        frame.extend_from_slice(&(packet.len() as u16).to_be_bytes());
        frame.extend_from_slice(packet);
    }
    Ok(frame)
}

/// `seconds` of a 1 kHz sine at the wire rate as 16 kHz mono PCM.
pub(super) fn tone_pcm(seconds: f64) -> Vec<i16> {
    let count = (seconds * MIC_HZ) as usize;
    (0..count)
        .map(|index| {
            let phase = 2.0 * std::f64::consts::PI * 1_000.0 * index as f64 / MIC_HZ;
            (phase.sin() * 12_000.0) as i16
        })
        .collect()
}

pub(super) fn new_decoder() -> Result<Box<OpusDecoder>, String> {
    let decoder = OpusDecoder::new(SampleRate::Hz16000, Channels::Mono)
        .map_err(|error| format!("the Opus decoder did not start: {error}"))?;
    Ok(Box::new(decoder))
}

pub(super) fn new_encoder(bitrate: u32) -> Result<Box<OpusEncoder>, String> {
    let mut encoder = OpusEncoder::new(SampleRate::Hz16000, Channels::Mono, Application::Voip)
        .map_err(|error| format!("the Opus encoder did not start: {error}"))?;
    let bitrate =
        NonZeroU32::new(bitrate).ok_or_else(|| "the Opus bitrate cannot be zero".to_string())?;
    encoder.set_bitrate(Bitrate::BitsPerSecond(bitrate));
    encoder
        .set_complexity(COMPLEXITY)
        .map_err(|error| format!("the Opus complexity was refused: {error}"))?;
    encoder
        .set_lsb_depth(16)
        .map_err(|error| format!("the Opus LSB depth was refused: {error}"))?;
    encoder.set_inband_fec(InbandFec::Off);
    encoder.set_vbr(true);
    encoder.set_vbr_constraint(true);
    encoder.set_dtx(false);
    Ok(Box::new(encoder))
}

/// Encodes 16 kHz mono PCM into one packet per 20 ms frame, padding the tail with silence.
pub(super) fn encode_pcm(
    encoder: &mut OpusEncoder,
    samples: &[i16],
) -> Result<Vec<Vec<u8>>, String> {
    let mut packets = Vec::with_capacity(samples.len().div_ceil(FRAME_SAMPLES));
    let mut packet = vec![0u8; MAX_PACKET_BYTES];
    let mut pcm = [0i16; FRAME_SAMPLES];
    for chunk in samples.chunks(FRAME_SAMPLES) {
        pcm.fill(0);
        pcm[..chunk.len()].copy_from_slice(chunk);
        let len = encoder
            .encode_i16(&pcm, FRAME_SAMPLES, &mut packet)
            .map_err(|error| format!("the tone did not encode: {error}"))?;
        packets.push(packet[..len].to_vec());
    }
    Ok(packets)
}

/// Hands packets over in the browser's cadence: one 20 ms packet every 20 ms.
pub(super) fn push_packets(session: &mut Session, packets: &[Vec<u8>]) -> Result<(), String> {
    let mut next = Instant::now();
    let mut frame = Vec::with_capacity(MAX_PACKET_BYTES + 1);
    for payload in packets {
        frame.clear();
        frame.push(LANE_AUDIO_IN);
        frame.extend_from_slice(payload);
        session.send_binary(&frame)?;
        next += Duration::from_millis(FRAME_MS);
        let wait = next.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            thread::sleep(wait);
        }
    }
    Ok(())
}
