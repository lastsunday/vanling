//! The media lanes as a browser sees them: connect, ask, and judge what comes back. A frame is
//! held to what can be decided from pixels alone: the geometry, that the picture is there, and
//! that its colour moves where its brightness moves.
//! Frames drive through `openssl s_client`, so the crate needs no TLS stack, and every
//! check exits non-zero rather than asking someone to look at a screen.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

const LANE_AUDIO_OUT: u8 = 0x11;
const LANE_AUDIO_IN: u8 = 0x12;
const LANE_VIDEO_OUT: u8 = 0x13;
const MIC_HZ: f64 = 16_000.0;
/// 50 ms of μ-law at the wire rate: the browser's own chunk size.
const AUDIO_CHUNK: usize = 800;
const CAMERA_WIDTH: usize = 160;
const CAMERA_HEIGHT: usize = 120;

pub struct Options {
    pub host: String,
    pub port: u16,
    pub key: String,
    pub ca: Option<PathBuf>,
    pub secs: f64,
    pub out: Option<PathBuf>,
    /// Page to put the device on before asking, so a run can hold the Camera page or any other.
    pub page: Option<String>,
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
}

pub fn run(check: &str, options: Options) -> Result<(), String> {
    let ask = match check {
        "audio" => Ask::Audio,
        "video" => Ask::Video,
        "page" => Ask::Page,
        "tone" => Ask::Tone,
        other => {
            return Err(format!(
                "unknown media check {other} (audio, video, page or tone)"
            ));
        }
    };
    let mut session = Session::open(&options)?;
    let auth = format!("{{\"key\":\"{}\"}}", escape(&options.key));
    session.send_text(auth.as_bytes())?;
    session.await_ready()?;
    // Leave whatever page the device was left on, so a frame that arrives proves the lane does
    // not need the Camera page rather than that the page happened to be it.
    let page = options.page.clone().or_else(|| match ask {
        Ask::Page => Some("menu".to_string()),
        _ => None,
    });
    if let Some(page) = &page {
        session.send_text(format!(r#"{{"t":"op","op":"page","path":"{page}"}}"#).as_bytes())?;
        session.await_page(page, Duration::from_secs(3))?;
    }
    let request = match ask {
        Ask::Audio => "{\"t\":\"media\",\"audio\":true}".to_string(),
        Ask::Video | Ask::Page => "{\"t\":\"media\",\"video\":true}".to_string(),
        // The tone needs the device's mic, so the lane it drains is visible in the log; the
        // browser's audio is the only thing this check measures, so the mic stays off.
        Ask::Tone => "{\"t\":\"media\",\"volume\":60}".to_string(),
    };
    session.send_text(request.as_bytes())?;
    match ask {
        Ask::Audio => check_audio(&mut session, &options),
        Ask::Video | Ask::Page => check_video(&mut session, &options, matches!(ask, Ask::Page)),
        Ask::Tone => check_tone(&mut session, &options),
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
}

impl Session {
    fn open(options: &Options) -> Result<Self, String> {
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
        handshake(&mut stdin, &mut stdout, options)?;
        let (sender, frames) = mpsc::channel();
        thread::spawn(move || {
            while let Ok((opcode, payload)) = read_frame(&mut stdout) {
                if sender.send((opcode, payload)).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            frames,
            last_page: None,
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

    fn send_binary(&mut self, payload: &[u8]) -> Result<(), String> {
        send_frame(&mut self.stdin, 0x02, payload).map_err(|error| error.to_string())
    }

    /// Asks how many μ-law bytes the speaker has taken so far.
    ///
    /// The firmware's count is monotone, so two reads give the playback rate: the wire is
    /// 16 kHz and a byte is 62.5 µs of it, so an *N* byte-per-second figure is the speed the
    /// file is actually played at. Nothing here depends on hearing the tone.
    fn speaker_taken(&mut self) -> Result<u32, String> {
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
                    if !text.contains("\"bytes\":") {
                        self.note_page(&payload);
                        continue;
                    }
                    let rest = &text[text.find("\"bytes\":").expect("just found") + 8..];
                    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                    return digits
                        .parse()
                        .map_err(|error| format!("the speaker count did not parse: {error}"));
                }
                Ok((0x09, ping)) => self.pong(&ping)?,
                Ok(_) => {}
                Err(_) => return Err("the speaker query lost the socket".into()),
            }
        }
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
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = send_frame(&mut self.stdin, 0x08, &1000u16.to_be_bytes());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn handshake(
    stdin: &mut ChildStdin,
    stdout: &mut ChildStdout,
    options: &Options,
) -> Result<(), String> {
    // Any 16-byte key works; the firmware only echoes its digest back.
    let request = format!(
        "GET /ws HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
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
        return Err(std::io::Error::other("frame too large"));
    }
    frame.extend_from_slice(&mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index & 3]),
    );
    stdin.write_all(&frame)?;
    stdin.flush()
}

fn check_audio(session: &mut Session, options: &Options) -> Result<(), String> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs_f64(options.secs.max(1.0));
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
        if payload.first() != Some(&LANE_AUDIO_OUT) {
            continue;
        }
        frames += 1;
        let now = Instant::now();
        // Startup latency is not a dropout: the first frame only starts the clock.
        if let Some(prev) = last {
            gap = gap.max(now - prev);
        }
        first.get_or_insert((now, payload.len() - 1));
        last = Some(now);
        samples += payload.len() - 1;
        for byte in &payload[1..] {
            energy += f64::from(ulaw(*byte)).abs();
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    // The steady rate runs from the first frame to the last: a slow first tick is not a slow
    // stream, and counting it would fail a board that is merely still joining.
    let rate = match (first, last) {
        (Some((first_at, first_samples)), Some(last_at)) if frames > 1 && last_at > first_at => {
            (samples - first_samples) as f64 / (last_at - first_at).as_secs_f64()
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
    // The lane holds 3072 samples = 192 ms; a longer arrival gap means the oldest samples
    // were overwritten before they could be sent, which is the dropout the browser can hear.
    if gap > Duration::from_millis(190) {
        return Err(format!(
            "a {} ms gap outlasts the 192 ms audio lane: samples were dropped",
            gap.as_millis()
        ));
    }
    Ok(())
}

/// Sends a 1 kHz μ-law tone to the speaker and judges the rate the device plays it at.
///
/// The browser's voice path is three output samples per wire byte at the ring's rate, so the
/// number of bytes the speaker consumes per second *is* both the playback duration and the
/// pitch: half the bytes means every voice is twice as long and an octave down. The check
/// needs no ear and no microphone — the device reports its own count.
fn check_tone(session: &mut Session, options: &Options) -> Result<(), String> {
    let seconds = options.secs.max(1.0);
    // A second of lead-in fills the speaker's 128 ms backlog, so the measured window is
    // steady state; counting from a cold ring would read the start-up as a rate.
    push_wire(session, &[0xff; 16_000])?;
    let before = session.speaker_taken()?;
    let started = Instant::now();
    push_wire(session, &tone_wire(seconds))?;
    let after = session.speaker_taken()?;
    let elapsed = started.elapsed().as_secs_f64();
    let bytes = after.wrapping_sub(before);
    let rate = f64::from(bytes) / elapsed;
    let speed = rate / MIC_HZ;
    println!("tone: {bytes} bytes taken in {elapsed:.2} s = {rate:.0} B/s, {speed:.2}x real time");
    if !(0.97..=1.03).contains(&speed) {
        let ratio = if speed > 0.0 { 1.0 / speed } else { 0.0 };
        return Err(format!(
            "the speaker runs the wire at {rate:.0} B/s instead of {MIC_HZ:.0}: playback is \
             {ratio:.2}x slower than real time, so pitches drop by the same factor and the \
             lane overflows ({bytes} bytes in {elapsed:.2} s)"
        ));
    }
    Ok(())
}

/// `seconds` of a 1 kHz sine at the wire rate, μ-law encoded as the browser's worklet does.
fn tone_wire(seconds: f64) -> Vec<u8> {
    let count = (seconds * MIC_HZ) as usize;
    (0..count)
        .map(|index| {
            let phase = 2.0 * std::f64::consts::PI * 1_000.0 * index as f64 / MIC_HZ;
            encode_ulaw((phase.sin() * 12_000.0) as i16)
        })
        .collect()
}

/// Hands `bytes` over in the browser's cadence: one 50 ms chunk every 50 ms.
fn push_wire(session: &mut Session, bytes: &[u8]) -> Result<(), String> {
    let mut at = 0usize;
    let mut next = Instant::now();
    while at < bytes.len() {
        let end = (at + AUDIO_CHUNK).min(bytes.len());
        let mut packet = Vec::with_capacity(end - at + 1);
        packet.push(LANE_AUDIO_IN);
        packet.extend_from_slice(&bytes[at..end]);
        session.send_binary(&packet)?;
        at = end;
        next += Duration::from_millis(50);
        let wait = next.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            thread::sleep(wait);
        }
    }
    Ok(())
}

/// G.711 μ-law, the encoder the browser's worklet uses.
fn encode_ulaw(sample: i16) -> u8 {
    const CLIP: i32 = 32_635;
    const BIAS: i32 = 0x84;
    let mut value = i32::from(sample);
    let sign = if value < 0 {
        value = -value;
        0x80
    } else {
        0
    };
    let value = value.min(CLIP) + BIAS;
    let exponent = ((31 - value.leading_zeros()) as u8)
        .saturating_sub(7)
        .min(7);
    let mantissa = ((value >> (u32::from(exponent) + 3)) & 0x0f) as u8;
    !(sign | (exponent << 4) | mantissa)
}

fn ulaw(byte: u8) -> i16 {
    let value = !byte;
    let magnitude = ((((value & 0x0f) as u32) << 3) + 0x84) << ((value & 0x70) >> 4);
    let magnitude = magnitude as i32;
    if value & 0x80 != 0 {
        (0x84 - magnitude) as i16
    } else {
        (magnitude - 0x84) as i16
    }
}

fn check_video(session: &mut Session, options: &Options, page: bool) -> Result<(), String> {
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
        session
            .last_page
            .as_deref()
            .map(|page| format!(", page {page}"))
            .unwrap_or_default()
    );
    if page && session.last_page.as_deref() == Some("camera") {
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

/// Share of neighbouring pixels whose colour steps where their brightness does not. A byte swap
/// mixes the halves of two samples, so the hue moves between pixels the picture holds flat; a
/// real image moves its chroma where it moves its brightness, and 4:2:0 makes it smoother still.
/// `[实测]` a swapped capture read 9.5–13.7% of pairs and every correct one 0.0%
/// (`@/records/iot/camera.md`).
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

fn save(directory: &PathBuf, index: usize, jpeg: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let path = directory.join(format!("frame-{index}.jpg"));
    std::fs::write(&path, jpeg).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::chroma_over_brightness;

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
