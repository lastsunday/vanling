//! The media lanes as a browser sees them: connect, ask, and judge what comes back. A frame is held to
//! what pixels alone can decide — geometry, that the picture is there, and that its colour moves where
//! its brightness does. Every check exits non-zero rather than asking someone to look at a screen.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use core::num::NonZeroU32;
use opus1::{Application, Bitrate, Channels, InbandFec, OpusDecoder, OpusEncoder, SampleRate};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

const LANE_AUDIO_OUT: u8 = 0x11;
const LANE_AUDIO_IN: u8 = 0x12;
const LANE_VIDEO_OUT: u8 = 0x13;
const LANE_VIDEO_IN: u8 = 0x14;
const LANE_AUDIO_FILE: u8 = 0x15;
const MIC_HZ: f64 = 16_000.0;
/// One Opus frame either way: 20 ms at 16 kHz mono; live packets are one message each and
/// file packets ride `0x15` batches.
const FRAME_SAMPLES: usize = 320;
const FRAME_MS: u64 = 20;
const MAX_PACKET_BYTES: usize = 1_276;
const BITRATE_BPS: u32 = 24_000;
const FILE_BITRATE_BPS: u32 = 48_000;
const FILE_BATCH_PACKETS: usize = 50;
/// Keep in step with `apps/iot-ui/src/media.ts`: two seconds of prefill fills the device ring.
const FILE_PREFILL_PACKETS: usize = 100;
/// Keep in step with `apps/iot-ui/src/media.ts` and the firmware's 8 KiB control RX.
const FILE_BATCH_BYTES: usize = 7 * 1_024;
const COMPLEXITY: u8 = 0;
/// Keep in step with the firmware's `MIC_SAMPLES`/`AUDIO_SAMPLES`.
const AUDIO_LANE_MS: u64 = 512;
const CAMERA_WIDTH: usize = 320;
const CAMERA_HEIGHT: usize = 240;
/// What the browser camera packs; keep in step with `iot-ui/src/media.ts`.
const UPLINK_WIDTH: usize = 160;
const UPLINK_HEIGHT: usize = 120;
/// Keep in step with `iot-ui/src/media.ts`'s `UPLINK_FPS_MAX`.
const UPLINK_FPS_MAX: u32 = 2;
/// One stdin piece; `s_client` closes the lane when a single read returns its whole 16 KiB.
const STDIN_PIECE: usize = 4 * 1024;
/// Room for the pipe to drain between pieces, well under a frame period at 2 fps.
const STDIN_GAP: Duration = Duration::from_millis(15);

pub struct Options {
    pub host: String,
    pub port: u16,
    pub key: String,
    pub ca: Option<PathBuf>,
    pub secs: f64,
    pub out: Option<PathBuf>,
    /// Page to put the device on before asking, so a run can hold the Camera page or any other.
    pub page: Option<String>,
    /// Pace asked of the device (video) or used for the browser's direction (`remote`). Left
    /// out, the device keeps the pace its own page last asked for.
    pub fps: Option<u32>,
}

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
    /// Bulk file playback: 48 kbit/s Opus in 50-packet `0x15` batches, judged by the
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
                Some(fps) => format!(r#"{{"t":"media","video":true,"fps":{}}}"#, fps.clamp(1, 10)),
                None => r#"{"t":"media","video":true}"#.to_string(),
            };
            video.send_text(request.as_bytes())?;
            check_video(
                &mut video,
                &options,
                matches!(ask, Ask::Page),
                control.last_page.clone(),
            )
        }
        // The browser's direction: the same lane, one whole RGB565 picture per interval.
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

/// One open socket and the reader thread that keeps `stdin` free for pings and requests.
struct Session {
    child: Child,
    stdin: ChildStdin,
    frames: Receiver<(u8, Vec<u8>)>,
    /// The page the device last reported in a state frame, so `page` can prove it was elsewhere.
    last_page: Option<String>,
    /// Set once the check has its verdict: the reader then sees `s_client`'s exit as teardown.
    finished: Arc<AtomicBool>,
}

impl Session {
    fn open(options: &Options, path: &str) -> Result<Self, String> {
        // `s_client` has no connect timeout; a board that is resetting answers the SYN with
        // nothing and the read would wait forever. Prove the port is open first, briefly.
        let target = (options.host.as_str(), options.port)
            .to_socket_addrs()
            .map_err(|error| format!("could not resolve {}: {error}", options.host))?
            .next()
            .ok_or_else(|| format!("{} resolved to no address", options.host))?;
        TcpStream::connect_timeout(&target, Duration::from_secs(4)).map_err(|error| {
            format!(
                "{}:{} did not accept a connection: {error}",
                options.host, options.port
            )
        })?;
        let mut command = Command::new("openssl");
        command
            .arg("s_client")
            .arg("-quiet")
            .arg("-connect")
            .arg(format!("{}:{}", options.host, options.port))
            .arg("-servername")
            .arg(&options.host)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if let Some(ca) = &options.ca {
            command.arg("-CAfile").arg(ca);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("could not start openssl s_client: {error}"))?;
        let mut stdin = child.stdin.take().ok_or("the TLS client has no stdin")?;
        let mut stdout = child.stdout.take().ok_or("the TLS client has no stdout")?;
        handshake(&mut stdin, &mut stdout, options, path)?;
        let (sender, frames) = mpsc::channel();
        let finished = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&finished);
        thread::spawn(move || {
            loop {
                match read_frame(&mut stdout) {
                    Ok((opcode, payload)) => {
                        if sender.send((opcode, payload)).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        // A silent exit here used to read as "the device closed": the reader
                        // dropping `stdout` is what actually ends `s_client`.
                        if !seen.load(Ordering::SeqCst) {
                            eprintln!("media: the lane reader stopped: {error}");
                        }
                        return;
                    }
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            frames,
            last_page: None,
            finished,
        })
    }

    /// Records the page name out of `"page":{"code":N,"name":"menu"}` in a state frame.
    fn note_page(&mut self, payload: &[u8]) {
        let text = String::from_utf8_lossy(payload);
        if let Some(at) = text.find("\"name\":\"") {
            let rest = &text[at + 8..];
            if let Some(end) = rest.find('"') {
                self.last_page = Some(rest[..end].to_string());
            }
        }
    }

    /// Waits for the device to report `page`, answering pings as the state streams in.
    fn await_page(&mut self, page: &str, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            match self
                .frames
                .recv_timeout(left.min(Duration::from_millis(250)))
            {
                Ok((0x01, payload)) => {
                    self.note_page(&payload);
                    if self.last_page.as_deref() == Some(page) {
                        return Ok(());
                    }
                }
                Ok((0x09, ping)) => self.pong(&ping)?,
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        Err(format!(
            "the device never reported the {page} page (last {:?})",
            self.last_page
        ))
    }

    fn send_text(&mut self, text: &[u8]) -> Result<(), String> {
        send_frame(&mut self.stdin, 0x01, text).map_err(|error| error.to_string())
    }

    /// A picture goes out in pieces: `s_client` hands each stdin read to one `SSL_write` and
    /// drops the connection when such a read returns its whole 16 KiB buffer `[实测]`.
    fn send_binary(&mut self, payload: &[u8]) -> Result<(), String> {
        let frame = frame_bytes(0x02, payload);
        for (at, piece) in frame.chunks(STDIN_PIECE).enumerate() {
            if at > 0 {
                thread::sleep(STDIN_GAP);
            }
            self.stdin
                .write_all(piece)
                .and_then(|()| self.stdin.flush())
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Asks for the speaker's sample and refusal counters.
    fn speaker_counts(&mut self) -> Result<SpeakerCounts, String> {
        self.send_text(br#"{"t":"speaker","id":9001,"query":true}"#)?;
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("the device never answered the speaker query".into());
            }
            match self.frames.recv_timeout(left) {
                Ok((0x01, payload)) => {
                    let text = String::from_utf8_lossy(&payload);
                    if !text.contains("\"samples\":") {
                        self.note_page(&payload);
                        continue;
                    }
                    return parse_speaker_ack(&text);
                }
                Ok((0x09, ping)) => self.pong(&ping)?,
                Ok(_) => {}
                Err(_) => return Err("the speaker query lost the socket".into()),
            }
        }
    }

    /// Asks how many PCM samples the speaker's reader has consumed so far. The firmware's
    /// count is monotone, so two reads give the playback rate: the wire is 16 kHz, so 16,000
    /// samples per second is real time.
    fn speaker_taken(&mut self) -> Result<u32, String> {
        self.speaker_counts().map(|counts| counts.samples)
    }

    /// The first text frame authenticated the session; the firmware answers `{"t":"ready"}`.
    fn await_ready(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.frames.recv_timeout(left) {
                Ok((0x01, payload)) => {
                    let text = String::from_utf8_lossy(&payload);
                    if text.contains("\"ready\"") {
                        return Ok(());
                    }
                    if text.contains("\"err\"") {
                        return Err(format!("the device refused the key: {text}"));
                    }
                    self.note_page(&payload);
                }
                Ok((0x09, ping)) => self.pong(&ping)?,
                Ok(_) => {}
                Err(_) => return Err("no ready frame; the key or the host is wrong".into()),
            }
        }
    }

    fn pong(&mut self, ping: &[u8]) -> Result<(), String> {
        send_frame(&mut self.stdin, 0x0a, ping).map_err(|error| error.to_string())
    }

    /// Receives one frame within `timeout`, answering a ping and skipping text.
    fn next_binary(&mut self, timeout: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.frames.recv_timeout(left) {
                Ok((0x02, payload)) => return Some(payload),
                Ok((0x09, ping)) => {
                    let _ = self.pong(&ping);
                }
                Ok((0x01, payload)) => self.note_page(&payload),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// One frame, whatever it is: a close code has to reach the caller unchanged.
    fn poll(&mut self, timeout: Duration) -> Option<(u8, Vec<u8>)> {
        self.frames.recv_timeout(timeout).ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.finished.store(true, Ordering::SeqCst);
        let _ = send_frame(&mut self.stdin, 0x08, &1000u16.to_be_bytes());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The speaker query's monotone counters. `dropped` is voice-lane/mixer refusals; `flushes`
/// is file-channel resets requested by this or another control session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SpeakerCounts {
    samples: u32,
    dropped: u32,
    flushes: u32,
    ms: u32,
}

fn parse_speaker_ack(text: &str) -> Result<SpeakerCounts, String> {
    let field = |name: &str| -> Result<u32, String> {
        let key = format!("\"{name}\":");
        let at = text
            .find(&key)
            .ok_or_else(|| format!("the speaker answer has no {name} field: {text}"))?
            + key.len();
        let digits: String = text[at..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits
            .parse()
            .map_err(|error| format!("the speaker {name} did not parse: {error}"))
    };
    Ok(SpeakerCounts {
        samples: field("samples")?,
        dropped: field("dropped")?,
        flushes: field("flushes")?,
        ms: field("ms")?,
    })
}

fn handshake(
    stdin: &mut ChildStdin,
    stdout: &mut ChildStdout,
    options: &Options,
    path: &str,
) -> Result<(), String> {
    // Any 16-byte key works; the firmware only echoes its digest back.
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        options.host
    );
    stdin
        .write_all(request.as_bytes())
        .and_then(|_| stdin.flush())
        .map_err(|error| format!("the upgrade request did not send: {error}"))?;
    let mut head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stdout
            .read_exact(&mut byte)
            .map_err(|error| format!("the TLS handshake produced no reply: {error}"))?;
        head.push(byte[0]);
        if head.len() > 8 * 1_024 {
            return Err("the upgrade reply did not end".into());
        }
    }
    let text = String::from_utf8_lossy(&head);
    let status = text.lines().next().unwrap_or_default();
    if !status.contains(" 101 ") {
        return Err(format!("the device did not upgrade: {status}"));
    }
    Ok(())
}

fn read_frame(stdout: &mut ChildStdout) -> std::io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 2];
    stdout.read_exact(&mut head)?;
    let opcode = head[0] & 0x0f;
    let masked = head[1] & 0x80 != 0;
    let mut length = u64::from(head[1] & 0x7f);
    if length == 126 {
        let mut wide = [0u8; 2];
        stdout.read_exact(&mut wide)?;
        length = u64::from(u16::from_be_bytes(wide));
    } else if length == 127 {
        let mut wide = [0u8; 8];
        stdout.read_exact(&mut wide)?;
        length = u64::from_be_bytes(wide);
    }
    let mask = if masked {
        let mut mask = [0u8; 4];
        stdout.read_exact(&mut mask)?;
        Some(mask)
    } else {
        None
    };
    let mut payload = vec![0u8; length as usize];
    stdout.read_exact(&mut payload)?;
    if let Some(mask) = mask {
        for (index, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[index & 3];
        }
    }
    Ok((opcode, payload))
}

fn send_frame(stdin: &mut ChildStdin, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    stdin.write_all(&frame_bytes(opcode, payload))?;
    stdin.flush()
}

/// One whole WebSocket frame, masked as a browser masks it.
fn frame_bytes(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | opcode);
    let length = payload.len();
    if length < 126 {
        frame.push(0x80 | length as u8);
    } else if length <= usize::from(u16::MAX) {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(length as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(length as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index & 3]),
    );
    frame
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

/// Sends 48 kbit/s Opus in the browser's 50-packet `0x15` batches and judges the speaker's
/// input-sample rate and refusal counters.
fn check_file(session: &mut Session, options: &Options) -> Result<(), String> {
    let seconds = options.secs.max(2.0);
    let mut encoder = new_encoder(FILE_BITRATE_BPS)?;
    // Two seconds of prefill plus the measured window, one 1 s batch per second.
    let packets = encode_pcm(&mut encoder, &tone_pcm(seconds + 2.0))?;
    let prefill = packets.len().min(FILE_PREFILL_PACKETS);
    let mut at = 0usize;
    let mut batches = 0usize;
    let mut bytes = 0usize;
    while at < prefill {
        let end = (at + FILE_BATCH_PACKETS).min(prefill);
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
        let end = (at + FILE_BATCH_PACKETS).min(packets.len());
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
    let rate = f64::from(samples) / elapsed;
    let speed = rate / MIC_HZ;
    println!(
        "file: {samples} samples taken in {elapsed:.2} s = {rate:.0} Hz, {batches} batches \
         ({bytes} B, {:.0} B/frame), dropped {dropped}, flushes {flushes}",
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
    if !(0.97..=1.03).contains(&speed) {
        return Err(format!(
            "the file path runs at {rate:.0} Hz instead of {MIC_HZ:.0}: playback is {speed:.2}x \
             real time ({samples} samples in {elapsed:.2} s)"
        ));
    }
    Ok(())
}

/// One browser file frame: `[lane][count][u16 BE len + opus]...`, capped at 7 KiB.
fn pack_file_batch(packets: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    if packets.is_empty() || packets.len() > FILE_BATCH_PACKETS {
        return Err(format!(
            "a file batch needs 1..={FILE_BATCH_PACKETS} packets, got {}",
            packets.len()
        ));
    }
    let length = 2 + packets.iter().map(|packet| 2 + packet.len()).sum::<usize>();
    if length > FILE_BATCH_BYTES {
        return Err(format!(
            "a file batch of {} B exceeds the {FILE_BATCH_BYTES} B cap",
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
fn tone_pcm(seconds: f64) -> Vec<i16> {
    let count = (seconds * MIC_HZ) as usize;
    (0..count)
        .map(|index| {
            let phase = 2.0 * std::f64::consts::PI * 1_000.0 * index as f64 / MIC_HZ;
            (phase.sin() * 12_000.0) as i16
        })
        .collect()
}

fn new_decoder() -> Result<Box<OpusDecoder>, String> {
    let decoder = OpusDecoder::new(SampleRate::Hz16000, Channels::Mono)
        .map_err(|error| format!("the Opus decoder did not start: {error}"))?;
    Ok(Box::new(decoder))
}

fn new_encoder(bitrate: u32) -> Result<Box<OpusEncoder>, String> {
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
fn encode_pcm(encoder: &mut OpusEncoder, samples: &[i16]) -> Result<Vec<Vec<u8>>, String> {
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
fn push_packets(session: &mut Session, packets: &[Vec<u8>]) -> Result<(), String> {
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

fn check_video(
    session: &mut Session,
    options: &Options,
    page: bool,
    page_name: Option<String>,
) -> Result<(), String> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs_f64(options.secs.max(2.0));
    let mut frames = 0usize;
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
            save(out, frames, jpeg)?;
        }
        frames += 1;
        report = Some(stats);
        if page && frames >= 2 {
            break;
        }
        if frames >= 4 {
            break;
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let Some(stats) = report else {
        return Err("no camera frame reached the lane".into());
    };
    println!(
        "video: {frames} frames in {elapsed:.2} s = {:.2} fps, {}x{} jpeg, \
         luma {:.0}, colour {:.1}, block seam {:.2}, colour-over-brightness {:.0}%{}",
        frames as f64 / elapsed,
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
    if frames < if page { 2 } else { 1 } {
        return Err(format!(
            "only {frames} frame(s): the lane needs the Camera page to be open"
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

struct Stats {
    width: usize,
    height: usize,
    colour: f64,
    seam: f64,
    /// Mean brightness of the frame, `0..=255`.
    luma: f64,
    /// Share of neighbouring pixels whose colour steps where their brightness does not.
    chroma_over: f64,
}

/// A chroma step the encoder did not produce, over a brightness step it did not either.
const FLOOR: f64 = 8.0;

fn decode(width: usize, height: usize, jpeg: &[u8]) -> Result<Stats, String> {
    let mut decoder = JpegDecoder::new(ZCursor::new(jpeg));
    let pixels = decoder
        .decode()
        .map_err(|error| format!("a camera frame did not decode: {error:?}"))?;
    let info = decoder.info().ok_or("the frame carried no header")?;
    if usize::from(info.width) != width || usize::from(info.height) != height {
        return Err(format!(
            "the header says {width}x{height} but the picture is {}x{}",
            info.width, info.height
        ));
    }
    let luma = |x: usize, y: usize| -> i32 {
        let at = (y * width + x) * 3;
        (i32::from(pixels[at]) * 77
            + i32::from(pixels[at + 1]) * 150
            + i32::from(pixels[at + 2]) * 29)
            >> 8
    };
    let mut colour = 0f64;
    let mut brightness = 0f64;
    for pixel in pixels.as_chunks::<3>().0 {
        let high = pixel[0].max(pixel[1]).max(pixel[2]);
        let low = pixel[0].min(pixel[1]).min(pixel[2]);
        colour += f64::from(high - low);
        brightness += f64::from(
            (u32::from(pixel[0]) * 77 + u32::from(pixel[1]) * 150 + u32::from(pixel[2]) * 29) >> 8,
        );
    }
    colour /= (width * height) as f64;
    brightness /= (width * height) as f64;
    // A block seam is a step at the 8-pixel grid the DCT works on that is larger than the steps
    // inside a block. A whole picture of such steps is what "colour blocks" looks like.
    let mut boundary = 0f64;
    let mut boundary_count = 0f64;
    let mut inside = 0f64;
    let mut inside_count = 0f64;
    for y in 0..height {
        for x in 1..width {
            let delta = f64::from((luma(x, y) - luma(x - 1, y)).abs());
            if x % 8 == 0 {
                boundary += delta;
                boundary_count += 1.0;
            } else {
                inside += delta;
                inside_count += 1.0;
            }
        }
    }
    let seam = (boundary / boundary_count.max(1.0)) / (inside / inside_count.max(1.0)).max(0.5);
    Ok(Stats {
        width,
        height,
        colour,
        seam,
        luma: brightness,
        chroma_over: chroma_over_brightness(&pixels, width, height),
    })
}

/// Share of neighbouring pixels whose colour steps where their brightness does not. A byte swap mixes
/// the halves of two samples, so the hue moves between pixels the picture holds flat; a real image moves
/// its chroma where its brightness does. `[实测]` swapped: 9.5–13.7% of pairs, correct: 0.0%.
fn chroma_over_brightness(pixels: &[u8], width: usize, height: usize) -> f64 {
    let (mut over, mut pairs) = (0usize, 0usize);
    let luma = |p: usize| {
        0.299 * f64::from(pixels[p])
            + 0.587 * f64::from(pixels[p + 1])
            + 0.114 * f64::from(pixels[p + 2])
    };
    for y in 0..height {
        for x in 1..width {
            let at = (y * width + x) * 3;
            let back = at - 3;
            let colour_step =
                ((f64::from(pixels[at]) - luma(at)) - (f64::from(pixels[back]) - luma(back))).abs()
                    + ((f64::from(pixels[at + 2]) - luma(at))
                        - (f64::from(pixels[back + 2]) - luma(back)))
                    .abs();
            if colour_step > FLOOR && (luma(at) - luma(back)).abs() < FLOOR {
                over += 1;
            }
            pairs += 1;
        }
    }
    over as f64 / pairs.max(1) as f64
}

/// The page's camera sends at most two pictures a second, so a check above that pace would
/// measure the tool's own pipe rather than the lane.
fn uplink_fps(options: &Options) -> u32 {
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
            save_raw(out, sent, &frame[5..])?;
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

/// A moving bar over a colour ramp: a still scene cannot prove that a stale frame is not what
/// the device is showing.
fn remote_frame(index: usize) -> Vec<u8> {
    let mut packet = vec![0u8; 5 + UPLINK_WIDTH * UPLINK_HEIGHT * 2];
    packet[0] = LANE_VIDEO_IN;
    packet[1..3].copy_from_slice(&(UPLINK_WIDTH as u16).to_be_bytes());
    packet[3..5].copy_from_slice(&(UPLINK_HEIGHT as u16).to_be_bytes());
    let bar = index % UPLINK_WIDTH;
    for y in 0..UPLINK_HEIGHT {
        for x in 0..UPLINK_WIDTH {
            let near = x.abs_diff(bar) < 8;
            let red = if near {
                0x1f
            } else {
                ((x * 31) / UPLINK_WIDTH) as u16
            };
            let green = ((y * 63) / UPLINK_HEIGHT) as u16;
            let blue = if near { 0x1f } else { 0x08 };
            let pixel = (red << 11) | (green << 5) | blue;
            let at = 5 + (y * UPLINK_WIDTH + x) * 2;
            packet[at..at + 2].copy_from_slice(&pixel.to_be_bytes());
        }
    }
    packet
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

fn save_raw(directory: &PathBuf, index: usize, pixels: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let path = directory.join(format!("remote-{index}.rgb"));
    std::fs::write(&path, pixels).map_err(|error| format!("{}: {error}", path.display()))
}

fn save(directory: &PathBuf, index: usize, jpeg: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let path = directory.join(format!("frame-{index}.jpg"));
    std::fs::write(&path, jpeg).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{
        BITRATE_BPS, COMPLEXITY, FILE_BATCH_BYTES, FILE_BATCH_PACKETS, FRAME_MS, FRAME_SAMPLES,
        LANE_AUDIO_FILE, LANE_VIDEO_IN, MAX_PACKET_BYTES, MIC_HZ, Options, UPLINK_FPS_MAX,
        UPLINK_HEIGHT, UPLINK_WIDTH, chroma_over_brightness, frame_bytes, new_decoder, new_encoder,
        pack_file_batch, parse_speaker_ack, remote_frame, tone_pcm, uplink_fps,
    };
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

    fn asking(fps: Option<u32>) -> Options {
        Options {
            host: "192.0.2.10".into(),
            port: 443,
            key: "TEST".into(),
            ca: None,
            secs: 2.0,
            out: None,
            page: None,
            fps,
        }
    }

    /// The page's camera never sends faster than `UPLINK_FPS_MAX`, so a higher request would
    /// only measure the tool's own pipe.
    #[test]
    fn the_uplink_pace_is_capped_where_the_page_caps_it() {
        assert_eq!(uplink_fps(&asking(None)), 2);
        assert_eq!(uplink_fps(&asking(Some(1))), 1);
        assert_eq!(uplink_fps(&asking(Some(9))), UPLINK_FPS_MAX);
    }

    /// A picture is one masked frame in the 16-bit length form, which is what makes the device
    /// parse a whole RGB565 payload instead of a control-sized message.
    #[test]
    fn a_picture_frame_carries_its_length_and_mask() {
        let payload: Vec<u8> = (0..5 + UPLINK_WIDTH * UPLINK_HEIGHT * 2)
            .map(|index| (index % 251) as u8)
            .collect();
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
        assert_eq!(first.len(), 5 + UPLINK_WIDTH * UPLINK_HEIGHT * 2);
        assert_eq!(first[0], LANE_VIDEO_IN);
        let mut header = Vec::new();
        header.extend_from_slice(&(UPLINK_WIDTH as u16).to_be_bytes());
        header.extend_from_slice(&(UPLINK_HEIGHT as u16).to_be_bytes());
        assert_eq!(&first[1..5], &header[..]);
        assert_ne!(
            first,
            remote_frame(16),
            "the bar has to move between frames"
        );
    }

    #[test]
    fn a_file_batch_carries_fifty_packets_inside_the_seven_kib_cap() {
        let packets = vec![vec![7u8; 120]; FILE_BATCH_PACKETS];
        let frame = pack_file_batch(&packets).expect("fits");
        assert_eq!(frame[0], LANE_AUDIO_FILE);
        assert_eq!(usize::from(frame[1]), FILE_BATCH_PACKETS);
        assert!(frame.len() <= FILE_BATCH_BYTES);
        assert!(pack_file_batch(&packets[..1]).is_ok());
        assert!(pack_file_batch(&[]).is_err());
        assert!(pack_file_batch(&vec![vec![0u8; 1_000]; FILE_BATCH_PACKETS]).is_err());
    }

    #[test]
    fn the_speaker_answer_parses_all_three_counters() {
        let counts = parse_speaker_ack(
            r#"{"t":"ack","id":9001,"samples":32000,"dropped":2,"flushes":3,"ms":4500}"#,
        )
        .expect("parses");
        assert_eq!(counts.samples, 32_000);
        assert_eq!(counts.dropped, 2);
        assert_eq!(counts.flushes, 3);
        assert!(parse_speaker_ack(r#"{"t":"ack","samples":1}"#).is_err());
        assert!(parse_speaker_ack(r#"{"t":"ack","samples":1,"dropped":0,"flushes":0}"#).is_err());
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
}
