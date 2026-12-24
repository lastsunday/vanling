use super::audio::{
    BITRATE_BPS, FILE_BITRATE_BPS, FILE_PREFILL_PACKETS, FRAME_MS, FRAME_SAMPLES, encode_pcm,
    new_decoder, new_encoder, pack_file_batch, push_packets, tone_pcm,
};
use super::session::Session;
use super::video::{decode, remote_frame};
use super::{LANE_AUDIO_OUT, LANE_VIDEO_OUT, MIC_HZ, Options};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

/// Keep in step with the firmware's `MIC_SAMPLES`/`AUDIO_SAMPLES`.
const AUDIO_LANE_MS: u64 = 512;
const CAMERA_WIDTH: usize = 320;
const CAMERA_HEIGHT: usize = 240;
/// Keep in step with `iot-ui/src/media.ts`'s `UPLINK_FPS_MAX`.
pub(super) const UPLINK_FPS_MAX: u32 = 2;

/// What one session asked the firmware for.
#[derive(Clone, Copy)]
enum Ask {
    Audio,
    Video,
    /// Video from any page: the tool switches away from Camera before asking.
    Page,
    /// A tone into the speaker, judged by how fast the device consumes the wire.
    Tone,
    /// The browser's picture into the device: judged by the lane staying open.
    Remote,
    /// Bulk file playback: 48 kbit/s Opus in one-second `0x15` batches, judged by the
    /// speaker's sample rate and the dropped/flush counters.
    File,
}

pub fn run(check: &str, options: Options) -> Result<(), String> {
    let ask = match check {
        "audio" => Ask::Audio,
        "video" => Ask::Video,
        "page" => Ask::Page,
        "tone" => Ask::Tone,
        "remote" => Ask::Remote,
        "file" => Ask::File,
        other => {
            return Err(format!(
                "unknown media check {other} (audio, video, page, tone, remote or file)"
            ));
        }
    };
    let mut control = Session::open(&options, "/ws")?;
    let auth = format!("{{\"key\":\"{}\"}}", escape(&options.key));
    control.send_text(auth.as_bytes())?;
    control.await_ready()?;
    // Leave whatever page the device was left on, so a frame that arrives proves the lane does
    // not need the Camera page rather than that the page happened to be it.
    let page = options.page.clone().or_else(|| match ask {
        Ask::Page => Some("menu".to_string()),
        _ => None,
    });
    if let Some(page) = &page {
        control.send_text(format!(r#"{{"t":"op","op":"page","path":"{page}"}}"#).as_bytes())?;
        control.await_page(page, Duration::from_secs(3))?;
    }
    match ask {
        Ask::Audio => {
            control.send_text(br#"{"t":"media","audio":true}"#)?;
            check_audio(&mut control, &options)
        }
        // The tone needs the device's mic, so the lane it drains is visible in the log; the
        // browser's audio is the only thing this check measures, so the mic stays off.
        Ask::Tone => {
            control.send_text(br#"{"t":"media","volume":60}"#)?;
            check_tone(&mut control, &options)
        }
        Ask::File => {
            control.send_text(br#"{"t":"media","volume":60}"#)?;
            check_file(&mut control, &options)
        }
        // The camera rides `/ws/video`: the picture is the only thing this lane carries.
        Ask::Video | Ask::Page => {
            let mut video = Session::open(&options, "/ws/video")?;
            video.send_text(auth.as_bytes())?;
            video.await_ready()?;
            let request = match options.fps {
                Some(fps) => format!(
                    r#"{{"t":"media","video":true,"fps":{},"cameraWidth":{CAMERA_WIDTH},"cameraHeight":{CAMERA_HEIGHT},"cameraQuality":80,"cameraFormat":"color"}}"#,
                    fps.clamp(1, 10)
                ),
                None => format!(
                    r#"{{"t":"media","video":true,"cameraWidth":{CAMERA_WIDTH},"cameraHeight":{CAMERA_HEIGHT},"cameraQuality":80,"cameraFormat":"color"}}"#
                ),
            };
            video.send_text(request.as_bytes())?;
            check_video(
                &mut video,
                &options,
                matches!(ask, Ask::Page),
                control.last_page.clone(),
            )
        }
        // The browser's direction: the same lane, one whole JPEG picture per interval.
        Ask::Remote => {
            let mut video = Session::open(&options, "/ws/video")?;
            video.send_text(auth.as_bytes())?;
            video.await_ready()?;
            let fps = uplink_fps(&options);
            video.send_text(
                format!(r#"{{"t":"media","video":false,"remote":true,"fps":{fps}}}"#).as_bytes(),
            )?;
            check_remote(&mut video, &options)
        }
    }
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' | '\\' => {
                out.push('\\');
                out.push(character);
            }
            other => out.push(other),
        }
    }
    out
}

fn check_audio(session: &mut Session, options: &Options) -> Result<(), String> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs_f64(options.secs.max(1.0));
    let mut decoder = new_decoder()?;
    let mut pcm = vec![0i16; FRAME_SAMPLES];
    let mut samples = 0usize;
    let mut frames = 0usize;
    let mut last: Option<Instant> = None;
    let mut first: Option<(Instant, usize)> = None;
    let mut gap = Duration::ZERO;
    let mut energy = 0f64;
    while Instant::now() < deadline {
        let Some(payload) = session.next_binary(Duration::from_millis(250)) else {
            continue;
        };
        if payload.first() != Some(&LANE_AUDIO_OUT) || payload.len() < 2 {
            continue;
        }
        let count = decoder
            .decode_i16(&payload[1..], FRAME_SAMPLES, &mut pcm)
            .map_err(|error| format!("a voice packet did not decode: {error}"))?
            .min(FRAME_SAMPLES);
        frames += 1;
        let now = Instant::now();
        // Startup latency is not a dropout: the first frame only starts the clock.
        if let Some(prev) = last {
            gap = gap.max(now - prev);
        }
        first.get_or_insert((now, count));
        last = Some(now);
        samples += count;
        for sample in &pcm[..count] {
            energy += f64::from(*sample).abs();
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    // The steady rate runs from the first frame to the last: a slow first tick is not a slow
    // stream, and counting it would fail a board that is merely still joining.
    let rate = match (first, last) {
        (Some((first_at, first_count)), Some(last_at)) if frames > 1 && last_at > first_at => {
            (samples - first_count) as f64 / (last_at - first_at).as_secs_f64()
        }
        _ => samples as f64 / elapsed,
    };
    let rms = if samples == 0 {
        0.0
    } else {
        energy / samples as f64
    };
    println!(
        "audio: {samples} samples over {elapsed:.2} s = {rate:.0} Hz, {frames} frames, \
         longest gap {} ms, mean level {rms:.0} LSB",
        gap.as_millis()
    );
    if frames == 0 {
        return Err("no audio frames: the device microphone never reached the lane".into());
    }
    if (rate - MIC_HZ).abs() > MIC_HZ * 0.05 {
        return Err(format!(
            "the wire runs at {rate:.0} Hz, not {MIC_HZ:.0}: a slow or fast play follows"
        ));
    }
    // The firmware's microphone lane holds 512 ms (`MIC_SAMPLES`/`AUDIO_SAMPLES`); a longer
    // arrival gap means the oldest samples were overwritten before they could be sent, which
    // is the dropout the browser can hear.
    if gap > Duration::from_millis(AUDIO_LANE_MS) {
        return Err(format!(
            "a {} ms gap outlasts the {AUDIO_LANE_MS} ms audio lane: samples were dropped",
            gap.as_millis()
        ));
    }
    Ok(())
}

/// Sends a 1 kHz Opus tone to the speaker and judges the rate the device plays it at: the
/// speaker's reader consumes 16 kHz PCM, so samples per second is the playback speed and pitch.
fn check_tone(session: &mut Session, options: &Options) -> Result<(), String> {
    let seconds = options.secs.max(1.0);
    let mut encoder = new_encoder(BITRATE_BPS)?;
    // A second of lead-in fills the speaker's 128 ms backlog, so the measured window is
    // steady state; counting from a cold ring would read the start-up as a rate.
    let silence = vec![0i16; MIC_HZ as usize];
    push_packets(session, &encode_pcm(&mut encoder, &silence)?)?;
    let before = session.speaker_taken()?;
    // Encoding on the host costs a millisecond a frame; only the wire and the speaker are
    // what this rate measures.
    let packets = encode_pcm(&mut encoder, &tone_pcm(seconds))?;
    let started = Instant::now();
    push_packets(session, &packets)?;
    let after = session.speaker_taken()?;
    let elapsed = started.elapsed().as_secs_f64();
    let samples = after.wrapping_sub(before);
    let rate = f64::from(samples) / elapsed;
    let speed = rate / MIC_HZ;
    println!(
        "tone: {samples} samples taken in {elapsed:.2} s = {rate:.0} Hz, {speed:.2}x real time"
    );
    if !(0.97..=1.03).contains(&speed) {
        return Err(format!(
            "the speaker runs the wire at {rate:.0} Hz instead of {MIC_HZ:.0}: playback is \
             {speed:.2}x real time, not 1.00x ({samples} samples in {elapsed:.2} s)"
        ));
    }
    Ok(())
}

/// Sends 48 kbit/s Opus in `0x15` batches and judges the speaker's input-sample rate and
/// refusal counters.
fn check_file(session: &mut Session, options: &Options) -> Result<(), String> {
    let seconds = options.secs.max(2.0);
    let mut encoder = new_encoder(FILE_BITRATE_BPS)?;
    // Two seconds of prefill plus the measured window, one 1 s batch per second.
    let packets = encode_pcm(&mut encoder, &tone_pcm(seconds + 2.0))?;
    let prefill = packets.len().min(FILE_PREFILL_PACKETS);
    // One second of 20 ms audio keeps the lane below capacity while exercising the protocol.
    let batch = 1_000 / FRAME_MS as usize;
    let mut at = 0usize;
    let mut batches = 0usize;
    let mut bytes = 0usize;
    while at < prefill {
        let end = (at + batch).min(prefill);
        let frame = pack_file_batch(&packets[at..end])?;
        session.send_binary(&frame)?;
        bytes += frame.len();
        batches += 1;
        at = end;
    }
    let before = session.speaker_counts()?;
    let started = Instant::now();
    let mut next = Duration::from_secs(1);
    while at < packets.len() {
        let wait = (started + next).saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            thread::sleep(wait);
        }
        let end = (at + batch).min(packets.len());
        let frame = pack_file_batch(&packets[at..end])?;
        bytes += frame.len();
        session.send_binary(&frame)?;
        batches += 1;
        at = end;
        next += Duration::from_secs(1);
    }
    let after = session.speaker_counts()?;
    let elapsed = f64::from(after.ms.wrapping_sub(before.ms)) / 1_000.0;
    let samples = after.samples.wrapping_sub(before.samples);
    let dropped = after.dropped.wrapping_sub(before.dropped);
    let flushes = after.flushes.wrapping_sub(before.flushes);
    let underruns = after.pcm_underruns.wrapping_sub(before.pcm_underruns);
    let underrun_ms = after.pcm_underrun_ms.wrapping_sub(before.pcm_underrun_ms);
    let rejected_batches = after.rejected_batches.wrapping_sub(before.rejected_batches);
    let rate = f64::from(samples) / elapsed;
    let speed = rate / MIC_HZ;
    println!(
        "file: {samples} samples taken in {elapsed:.2} s = {rate:.0} Hz, {batches} batches \
         ({bytes} B, {:.0} B/frame), dropped {dropped}, flushes {flushes}, \
         PCM underruns {underruns} ({underrun_ms} ms), rejected batches {rejected_batches}",
        bytes as f64 / batches.max(1) as f64
    );
    if dropped > 0 {
        return Err(format!(
            "{dropped} audio packets or PCM pushes were refused during file playback"
        ));
    }
    if flushes > 0 {
        return Err(format!(
            "{flushes} file-channel flushes happened without the tool asking for one"
        ));
    }
    if underruns > 0 {
        return Err(format!(
            "{underruns} mid-stream PCM gaps ({underrun_ms} ms) resumed during file playback"
        ));
    }
    if rejected_batches > 0 {
        return Err(format!(
            "{rejected_batches} file batches were refused during file playback"
        ));
    }
    if !(0.97..=1.03).contains(&speed) {
        return Err(format!(
            "the file path runs at {rate:.0} Hz instead of {MIC_HZ:.0}: playback is {speed:.2}x \
             real time ({samples} samples in {elapsed:.2} s)"
        ));
    }
    Ok(())
}

/// The delivered stream once it has started: the first frame marks the origin, so startup
/// latency does not read as a slow lane. Kept apart from the socket to be unit-testable.
#[derive(Default)]
pub(super) struct FrameWindow {
    frames: usize,
    bytes_total: usize,
    pub(super) bytes_min: usize,
    pub(super) bytes_max: usize,
    first_at: Option<Instant>,
    last_at: Option<Instant>,
    gap_total: Duration,
    gap_max: Duration,
}

impl FrameWindow {
    pub(super) fn record(&mut self, at: Instant, bytes: usize) {
        if let Some(last) = self.last_at {
            let gap = at.saturating_duration_since(last);
            self.gap_total += gap;
            if gap > self.gap_max {
                self.gap_max = gap;
            }
        } else {
            self.first_at = Some(at);
        }
        self.last_at = Some(at);
        self.frames += 1;
        self.bytes_total += bytes;
        if self.frames == 1 || bytes < self.bytes_min {
            self.bytes_min = bytes;
        }
        if bytes > self.bytes_max {
            self.bytes_max = bytes;
        }
    }

    pub(super) fn steady_fps(&self) -> f64 {
        match (self.first_at, self.last_at) {
            (Some(first), Some(last)) if self.frames > 1 && last > first => {
                (self.frames - 1) as f64 / (last - first).as_secs_f64()
            }
            _ => 0.0,
        }
    }

    pub(super) fn mean_bytes(&self) -> f64 {
        self.bytes_total as f64 / self.frames.max(1) as f64
    }

    pub(super) fn mean_gap_ms(&self) -> f64 {
        if self.frames > 1 {
            self.gap_total.as_secs_f64() * 1_000.0 / (self.frames - 1) as f64
        } else {
            0.0
        }
    }

    pub(super) fn max_gap_ms(&self) -> f64 {
        self.gap_max.as_secs_f64() * 1_000.0
    }
}

fn check_video(
    session: &mut Session,
    options: &Options,
    page: bool,
    page_name: Option<String>,
) -> Result<(), String> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs_f64(options.secs.max(2.0));
    let mut window = FrameWindow::default();
    let mut report = None;
    while Instant::now() < deadline {
        let Some(payload) = session.next_binary(Duration::from_millis(1_500)) else {
            continue;
        };
        if payload.first() != Some(&LANE_VIDEO_OUT) || payload.len() < 6 {
            continue;
        }
        let width = usize::from(u16::from_be_bytes([payload[1], payload[2]]));
        let height = usize::from(u16::from_be_bytes([payload[3], payload[4]]));
        let jpeg = &payload[5..];
        let stats = decode(width, height, jpeg)?;
        if let Some(out) = &options.out {
            save(out, window.frames, jpeg)?;
        }
        window.record(Instant::now(), jpeg.len());
        report = Some(stats);
    }
    let Some(stats) = report else {
        return Err("no camera frame reached the lane".into());
    };
    println!(
        "video: {} frames, {:.2} fps steady, jpeg {:.0} B ({}..{}), gap {:.0} ms avg / \
         {:.0} ms max, {}x{} jpeg, luma {:.0}, colour {:.1}, block seam {:.2}, \
         colour-over-brightness {:.0}%{}",
        window.frames,
        window.steady_fps(),
        window.mean_bytes(),
        window.bytes_min,
        window.bytes_max,
        window.mean_gap_ms(),
        window.max_gap_ms(),
        stats.width,
        stats.height,
        stats.luma,
        stats.colour,
        stats.seam,
        stats.chroma_over * 100.0,
        page_name
            .as_deref()
            .map(|page| format!(", page {page}"))
            .unwrap_or_default()
    );
    if page && page_name.as_deref() == Some("camera") {
        return Err(
            "the device was still on the Camera page, so this run does not prove the lane is \
             page-independent"
                .into(),
        );
    }
    if window.frames < if page { 2 } else { 1 } {
        return Err(format!(
            "only {} frame(s): the lane needs the Camera page to be open",
            window.frames
        ));
    }
    if (stats.width, stats.height) != (CAMERA_WIDTH, CAMERA_HEIGHT) {
        return Err(format!(
            "the device stream is {}x{}, not {CAMERA_WIDTH}x{CAMERA_HEIGHT}: the header and \
             the picture disagree",
            stats.width, stats.height
        ));
    }
    // A room with no light carries no colour to judge: JPEG flattens the chroma plane to a tint.
    // `[实测]` a dark frame reads luma 17 and colour 0.5 with the picture itself intact, so the
    // verdict says which one it is instead of blaming the byte order.
    if stats.luma < 24.0 {
        return Err(format!(
            "the frame is too dark to judge colour: mean luma {:.0} of 255, colour spread {:.1}. \
             Point the camera at a lit scene and run this again",
            stats.luma, stats.colour
        ));
    }
    if stats.chroma_over > 0.04 {
        return Err(format!(
            "colour steps at {:.0}% of neighbouring pixels where the brightness does not: the \
             colour is laid over an image that is there, so the pixel byte order or the sensor \
             format is wrong",
            stats.chroma_over * 100.0
        ));
    }
    Ok(())
}

/// The page's camera sends at most two pictures a second, so a check above that pace
/// would measure the tool's own pipe rather than the lane.
pub(super) fn uplink_fps(options: &Options) -> u32 {
    options.fps.unwrap_or(2).clamp(1, UPLINK_FPS_MAX)
}

/// Sends the browser's picture at the chosen pace; the verdict is that the device kept the
/// lane, and a close is reported with the code the page's own reconnect loop swallows.
fn check_remote(session: &mut Session, options: &Options) -> Result<(), String> {
    let fps = uplink_fps(options);
    let period = Duration::from_millis(1_000 / u64::from(fps));
    // The sensor starts when the lane asks, and it blocks the frame loop for ~400 ms; writing
    // during that stall fills the pipe and takes `s_client` down with it `[实测]`.
    thread::sleep(Duration::from_millis(600));
    let started = Instant::now();
    let deadline = started + Duration::from_secs_f64(options.secs.max(2.0));
    let mut sent = 0usize;
    let mut bytes = 0usize;
    let mut next = Instant::now();
    while Instant::now() < deadline {
        let frame = remote_frame(sent);
        bytes += frame.len();
        // A device-side close arrives as a close frame; a pipe that breaks without one is the
        // tool's own TLS client leaving, so the verdict must not blame the lane.
        session.send_binary(&frame).map_err(|error| {
            format!(
                "the tool's TLS pipe broke after {sent} frames and {bytes} B ({error}); \
                 no close frame came from the device, so this is `openssl s_client`, not the lane"
            )
        })?;
        if let Some(out) = &options.out {
            save_jpeg(out, sent, &frame[5..])?;
        }
        sent += 1;
        next += period;
        let until = next.min(deadline);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match session.poll(left) {
                Some((0x08, payload)) => {
                    return Err(format!(
                        "the device closed /ws/video after {sent} frames: {}",
                        close_reason(&payload)
                    ));
                }
                Some((0x09, ping)) => session.pong(&ping)?,
                Some(_) => {}
                None => break,
            }
        }
    }
    // A close that landed after the last send still disqualifies the run.
    while let Some((opcode, payload)) = session.poll(Duration::ZERO) {
        if opcode == 0x08 {
            return Err(format!(
                "the device closed /ws/video after {sent} frames: {}",
                close_reason(&payload)
            ));
        }
        if opcode == 0x09 {
            session.pong(&payload)?;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let kib = bytes as f64 / 1_024.0;
    println!(
        "remote: {sent} frames in {elapsed:.2} s = {:.2} fps, {kib:.0} KiB up, lane still open",
        sent as f64 / elapsed
    );
    Ok(())
}

fn close_reason(payload: &[u8]) -> String {
    let code = payload
        .get(..2)
        .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
        .unwrap_or(0);
    let reason = payload
        .get(2..)
        .map(String::from_utf8_lossy)
        .unwrap_or_default();
    format!("{code} {reason}")
}

fn save_jpeg(directory: &PathBuf, index: usize, jpeg: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let path = directory.join(format!("remote-{index}.jpg"));
    std::fs::write(&path, jpeg).map_err(|error| format!("{}: {error}", path.display()))
}

fn save(directory: &PathBuf, index: usize, jpeg: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let path = directory.join(format!("frame-{index}.jpg"));
    std::fs::write(&path, jpeg).map_err(|error| format!("{}: {error}", path.display()))
}
