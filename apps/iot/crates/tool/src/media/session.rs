use super::Options;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// One stdin piece; `s_client` closes the lane when a single read returns its whole 16 KiB.
const STDIN_PIECE: usize = 4 * 1024;
/// Room for the pipe to drain between pieces, well under the upload probe's 100 ms interval.
const STDIN_GAP: Duration = Duration::from_millis(15);

/// One open socket and the reader thread that keeps `stdin` free for pings and requests.
pub(super) struct Session {
    child: Child,
    stdin: ChildStdin,
    frames: Receiver<(u8, Vec<u8>)>,
    /// The page the device last reported in a state frame, so `page` can prove it was elsewhere.
    pub(super) last_page: Option<String>,
    /// Set once the check has its verdict: the reader then sees `s_client`'s exit as teardown.
    finished: Arc<AtomicBool>,
}

impl Session {
    pub(super) fn open(options: &Options, path: &str) -> Result<Self, String> {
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
    pub(super) fn await_page(&mut self, page: &str, timeout: Duration) -> Result<(), String> {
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

    pub(super) fn send_text(&mut self, text: &[u8]) -> Result<(), String> {
        send_frame(&mut self.stdin, 0x01, text).map_err(|error| error.to_string())
    }

    /// A picture goes out in pieces: `s_client` hands each stdin read to one `SSL_write` and
    /// drops the connection when such a read returns its whole 16 KiB buffer `[实测]`.
    pub(super) fn send_binary(&mut self, payload: &[u8]) -> Result<(), String> {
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
    pub(super) fn speaker_counts(&mut self) -> Result<SpeakerCounts, String> {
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
    pub(super) fn speaker_taken(&mut self) -> Result<u32, String> {
        self.speaker_counts().map(|counts| counts.samples)
    }

    /// The first text frame authenticated the session; the firmware answers `{"t":"ready"}`.
    pub(super) fn await_ready(&mut self) -> Result<(), String> {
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

    pub(super) fn pong(&mut self, ping: &[u8]) -> Result<(), String> {
        send_frame(&mut self.stdin, 0x0a, ping).map_err(|error| error.to_string())
    }

    /// Receives one frame within `timeout`, answering a ping and skipping text.
    pub(super) fn next_binary(&mut self, timeout: Duration) -> Option<Vec<u8>> {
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
    pub(super) fn poll(&mut self, timeout: Duration) -> Option<(u8, Vec<u8>)> {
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

/// The speaker query's monotone counters. `dropped` is voice-lane/mixer refusals;
/// `pcm_underruns`/`pcm_underrun_ms` count mid-stream PCM gaps that resumed; `rejected_batches`
/// is whole file batches refused; `flushes` is file-channel resets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SpeakerCounts {
    pub(super) samples: u32,
    pub(super) dropped: u32,
    pub(super) flushes: u32,
    pub(super) pcm_underruns: u32,
    pub(super) pcm_underrun_ms: u32,
    pub(super) rejected_batches: u32,
    pub(super) ms: u32,
}

pub(super) fn parse_speaker_ack(text: &str) -> Result<SpeakerCounts, String> {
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
        pcm_underruns: field("pcm_underruns")?,
        pcm_underrun_ms: field("pcm_underrun_ms")?,
        rejected_batches: field("rejected_batches")?,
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
pub(super) fn frame_bytes(opcode: u8, payload: &[u8]) -> Vec<u8> {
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
