use super::audio::{
    BITRATE_BPS, COMPLEXITY, FILE_BATCH_BYTES, FILE_BATCH_PACKETS, FRAME_MS, FRAME_SAMPLES,
    MAX_PACKET_BYTES, new_decoder, new_encoder, pack_file_batch, tone_pcm,
};
use super::checks::{FrameWindow, REMOTE_PROBE_MS, remote_request, video_request};
use super::session::{frame_bytes, parse_speaker_ack};
use super::video::{UPLINK_HEIGHT, UPLINK_WIDTH, chroma_over_brightness, remote_frame};
use super::{LANE_AUDIO_FILE, LANE_VIDEO_IN, MIC_HZ, Options};
use iot_core::drivers::media::ResourceTier;
use opus_pure::{
    Application as PureApplication, OpusDecoder as PureDecoder, OpusEncoder as PureEncoder,
    RateControl,
};

#[test]
fn opus1_and_opus_pure_interoperate_both_ways() {
    let pcm = tone_pcm(FRAME_MS as f64 / 1_000.0);
    let mut packet = vec![0u8; MAX_PACKET_BYTES];
    let mut decoded = [0i16; FRAME_SAMPLES];

    let mut encoder = new_encoder(BITRATE_BPS).expect("opus1 encoder");
    let len = encoder
        .encode_i16(&pcm, FRAME_SAMPLES, &mut packet)
        .expect("opus1 encode");
    let mut pure_decoder = PureDecoder::new(MIC_HZ as i32, 1).expect("opus-pure decoder");
    let count = pure_decoder
        .decode_s16(&packet[..len], FRAME_SAMPLES, &mut decoded)
        .expect("opus-pure decode");
    assert_eq!(count, FRAME_SAMPLES);
    assert!(decoded.iter().any(|&sample| sample != 0));

    let mut pure_encoder =
        PureEncoder::new(MIC_HZ as i32, 1, PureApplication::Voip).expect("opus-pure encoder");
    pure_encoder.bitrate_bps = BITRATE_BPS as i32;
    pure_encoder.complexity = i32::from(COMPLEXITY);
    pure_encoder.rate_control = RateControl::ConstrainedVbr;
    pure_encoder.use_inband_fec = false;
    pure_encoder.use_dtx = false;
    let len = pure_encoder
        .encode_s16(&pcm, FRAME_SAMPLES, &mut packet)
        .expect("opus-pure encode");
    let mut decoder = new_decoder().expect("opus1 decoder");
    let count = decoder
        .decode_i16(&packet[..len], FRAME_SAMPLES, &mut decoded)
        .expect("opus1 decode");
    assert_eq!(count, FRAME_SAMPLES);
    assert!(decoded.iter().any(|&sample| sample != 0));
}

fn asking(tier: Option<ResourceTier>) -> Options {
    Options {
        host: "192.0.2.10".into(),
        port: 443,
        key: "TEST".into(),
        ca: None,
        secs: 2.0,
        out: None,
        page: None,
        tier,
    }
}

#[test]
fn the_camera_requests_carry_only_the_selected_tier_id() {
    assert_eq!(
        video_request(&asking(Some(ResourceTier::High))),
        r#"{"t":"media","video":true,"videoTier":"high","cameraWidth":320,"cameraHeight":240,"cameraQuality":80,"cameraFormat":"color"}"#
    );
    assert_eq!(
        remote_request(&asking(Some(ResourceTier::Unlimited))),
        r#"{"t":"media","video":false,"remote":true,"remoteTier":"unlimited"}"#
    );
    assert!(!video_request(&asking(None)).contains("Tier"));
    assert!(!remote_request(&asking(None)).contains("Tier"));
}

#[test]
fn the_remote_probe_uses_a_fixed_neutral_cadence() {
    assert_eq!(REMOTE_PROBE_MS, 100);
}

/// A picture is one masked frame in the 16-bit length form, which is what makes the device
/// parse a whole JPEG payload instead of a control-sized message.
#[test]
fn a_picture_frame_carries_its_length_and_mask() {
    let payload = remote_frame(0);
    let frame = frame_bytes(0x02, &payload);
    assert_eq!(frame[0], 0x82);
    assert_eq!(frame[1], 0x80 | 126);
    assert_eq!(
        usize::from(u16::from_be_bytes(frame[2..4].try_into().unwrap())),
        payload.len()
    );
    let mask = &frame[4..8];
    for (index, byte) in frame[8..].iter().enumerate() {
        assert_eq!(*byte ^ mask[index & 3], payload[index]);
    }
    assert_eq!(frame.len(), payload.len() + 8);
}

/// The firmware drops a picture whose header and payload disagree, so the tool's own frame
/// has to carry the geometry the device expects.
#[test]
fn the_remote_frame_declares_the_geometry_and_moves() {
    let first = remote_frame(0);
    assert_eq!(first[0], LANE_VIDEO_IN);
    let mut header = Vec::new();
    header.extend_from_slice(&(UPLINK_WIDTH as u16).to_be_bytes());
    header.extend_from_slice(&(UPLINK_HEIGHT as u16).to_be_bytes());
    assert_eq!(&first[1..5], &header[..]);
    let mut decoder =
        zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(&first[5..]));
    let pixels = decoder.decode().expect("a decodable browser frame");
    let info = decoder.info().expect("headers");
    assert_eq!(
        (usize::from(info.width), usize::from(info.height)),
        (UPLINK_WIDTH, UPLINK_HEIGHT)
    );
    assert_eq!(pixels.len(), UPLINK_WIDTH * UPLINK_HEIGHT * 3);
    assert!(
        first.len() <= 5 + 256 * 1_024,
        "the frame fits the device lane cap"
    );
    assert_ne!(
        first,
        remote_frame(16),
        "the bar has to move between frames"
    );
}

#[test]
fn a_file_batch_carries_two_hundred_packets_inside_the_thirty_two_kib_cap() {
    let packets = vec![vec![7u8; 120]; FILE_BATCH_PACKETS];
    let frame = pack_file_batch(&packets).expect("fits");
    assert_eq!(frame[0], LANE_AUDIO_FILE);
    assert_eq!(usize::from(frame[1]), FILE_BATCH_PACKETS);
    assert!(frame.len() <= FILE_BATCH_BYTES);
    assert!(pack_file_batch(&packets[..1]).is_ok());
    assert!(pack_file_batch(&[]).is_err());
    assert!(pack_file_batch(&vec![vec![7u8; 1_000]; 32]).is_ok());
    assert!(pack_file_batch(&vec![vec![7u8; 1_000]; 33]).is_err());
    let mut under = vec![vec![7u8; 1_276]; 25];
    under.push(vec![7u8; 813]);
    let frame = pack_file_batch(&under).expect("one byte under the cap");
    assert_eq!(frame.len(), FILE_BATCH_BYTES - 1);
    let mut at_cap = under;
    at_cap.truncate(25);
    at_cap.push(vec![7u8; 814]);
    assert!(pack_file_batch(&at_cap).is_err());
    assert!(pack_file_batch(&vec![vec![0u8; 1_000]; FILE_BATCH_PACKETS]).is_err());
}

#[test]
fn the_speaker_answer_parses_every_counter() {
    let counts = parse_speaker_ack(
        r#"{"t":"ack","id":9001,"samples":32000,"dropped":2,"flushes":3,"pcm_underruns":4,"pcm_underrun_ms":500,"rejected_batches":6,"ms":4500}"#,
    )
    .expect("parses");
    assert_eq!(counts.samples, 32_000);
    assert_eq!(counts.dropped, 2);
    assert_eq!(counts.flushes, 3);
    assert_eq!(counts.pcm_underruns, 4);
    assert_eq!(counts.pcm_underrun_ms, 500);
    assert_eq!(counts.rejected_batches, 6);
    assert!(parse_speaker_ack(r#"{"t":"ack","samples":1}"#).is_err());
    assert!(
        parse_speaker_ack(
            r#"{"t":"ack","samples":1,"dropped":0,"flushes":0,"pcm_underruns":0,"pcm_underrun_ms":0,"rejected_batches":0}"#
        )
        .is_err()
    );
}

/// A grey ramp with one blue band: the hue changes at the band's edge and nowhere else.
#[test]
fn a_picture_moves_its_colour_where_it_moves_its_brightness() {
    let (width, height) = (16, 16);
    let mut pixels = vec![0u8; width * height * 3];
    for y in 0..height {
        for x in 0..width {
            let at = (y * width + x) * 3;
            let value = if y < 8 { (x * 16) as u8 } else { (x * 8) as u8 };
            let band = (8..12).contains(&x);
            pixels[at] = value;
            pixels[at + 1] = value;
            pixels[at + 2] = if band { 200 } else { value };
        }
    }
    assert!(chroma_over_brightness(&pixels, width, height) < 0.04);
}

/// Two hues of the same brightness, alternating pixel by pixel: what a swapped 16-bit sample
/// looks like once the picture around it is flat.
#[test]
fn colour_that_steps_at_every_pixel_reads_as_a_swapped_sample() {
    let (width, height) = (16, 16);
    let mut pixels = vec![0u8; width * height * 3];
    for y in 0..height {
        for x in 0..width {
            let at = (y * width + x) * 3;
            let (r, g, b) = if (x + y) % 2 == 0 {
                (80, 100, 80)
            } else {
                (100, 80, 100)
            };
            pixels[at] = r;
            pixels[at + 1] = g;
            pixels[at + 2] = b;
        }
    }
    assert!(chroma_over_brightness(&pixels, width, height) > 0.6);
}

/// The stream is judged from the first frame onward: startup latency is not a slow lane,
/// and per-frame bytes and the longest gap are what tune quality and the sensor pace.
#[test]
fn the_video_window_reports_steady_pace_bytes_and_the_longest_gap() {
    let start = std::time::Instant::now();
    let mut window = FrameWindow::default();
    assert_eq!(window.steady_fps(), 0.0);
    window.record(start, 4_000);
    assert_eq!(window.steady_fps(), 0.0, "one frame has no interval");
    window.record(start + std::time::Duration::from_millis(300), 4_500);
    window.record(start + std::time::Duration::from_millis(700), 5_000);
    window.record(start + std::time::Duration::from_millis(1_000), 4_500);
    assert!((window.steady_fps() - 3.0).abs() < 1e-9);
    assert!((window.mean_bytes() - 4_500.0).abs() < 1e-9);
    assert_eq!((window.bytes_min, window.bytes_max), (4_000, 5_000));
    assert!((window.mean_gap_ms() - 333.333).abs() < 1.0);
    assert!((window.max_gap_ms() - 400.0).abs() < 1e-9);
}
