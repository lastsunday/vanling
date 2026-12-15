//! One WebSocket session on the page's port: the state stream, the panel's verbs, and the
//! binary media lanes that ride the same socket.

use alloc::boxed::Box;
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Timer, with_timeout};
use iot_core::drivers::media;
use iot_core::web::json::Object;
use iot_core::web::wire::{Bounded, Sink, push_i64};
use iot_core::web::{Request, Response};
use sha1::{Digest, Sha1};

use super::LinkWatch;
use super::web::Stream;
use crate::runtime::feature::playback::{self, live};
use crate::shared::intent::{AudioIntent, BusinessIntent, Intent};
use crate::shared::snapshot::{FIELD_ALL, STATE_BYTES, WebState, field_mask};
use crate::web::route::{RequestFacts, dispatch};

const GUID: &[u8] = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// One client frame; the panel's own sends stay far under this.
const RX_BYTES: usize = 4 * 1_024;
const MSG_BYTES: usize = 4 * 1_024;
const AUTH_WINDOW: Duration = Duration::from_secs(5);
/// The state document plus its wrapper and closing brace.
const STATE_MSG_BYTES: usize = STATE_BYTES + 64;
/// An empty diff's body, `{}`.
const EMPTY: usize = 2;
/// The binary lane byte that says what follows it.
const LANE_AUDIO_OUT: u8 = 0x11;
const LANE_AUDIO_IN: u8 = 0x12;
const LANE_VIDEO_OUT: u8 = 0x13;
const LANE_VIDEO_IN: u8 = 0x14;
/// 16 kHz μ-law, one frame per loop tick. A tick that runs late takes everything the lane
/// buffered instead of dropping the excess, so the wire keeps real time even when the display
/// holds the executor for a whole repaint.
const AUDIO_PERIOD: Duration = Duration::from_millis(25);
/// 128 ms of 16 kHz capture: twice the longest stall a late tick has been seen to hand us.
const AUDIO_SAMPLES: usize = 16_000 / 1_000 * 128;
/// How often the loop looks at the media lanes and the state.
const TICK: Duration = Duration::from_millis(25);
/// A client that stops reading a ~20 KB camera frame must not hold the network task that
/// also serves HTTP: without this bound the whole page went unreachable after one session.
const WRITE_BUDGET: Duration = Duration::from_secs(2);
/// A TLS record header and its AEAD tag ride beside the payload in the socket.
const RECORD_OVERHEAD: usize = 64;
/// Half the send buffer. Audio alone keeps a few kB in flight at this link's RTT, so a lower
/// limit drops nearly every picture; above this the queue outlasts the microphone's write
/// budget (`@/records/iot/https-ws.md`).
const SEND_QUEUE_LIMIT: usize = 12 * 1024;

pub(super) async fn serve(
    stream: &mut Stream<'_, '_>,
    request: &Request<'_>,
    watch: &LinkWatch,
    context: &RequestFacts<'_>,
) -> bool {
    let Some(key) = request.header("sec-websocket-key") else {
        let _ = write_http(
            stream,
            Response::text(iot_core::web::Status::BadRequest, "no key"),
        )
        .await;
        return true;
    };
    if !handshake(stream, key).await {
        return true;
    }

    // Heap-backed: a page server reserves its buffers per open session, not in `.bss`.
    let mut rx = alloc::vec![0u8; RX_BYTES];
    let mut rx_len = 0;
    let mut msg = alloc::vec![0u8; MSG_BYTES];
    let mut scratch = alloc::vec![0u8; STATE_MSG_BYTES];
    // Audio-sized at boot; the camera buffer is grown when a page first asks for video, so a
    // board without a camera (the C6) never reserves a JPEG-width frame per session.
    let mut media_frame = alloc::vec![0u8; 1 + AUDIO_SAMPLES];
    let mut mic_samples = alloc::vec![0i16; AUDIO_SAMPLES];
    let mut authed = false;
    let mut mask = FIELD_ALL;
    let mut last: Option<WebState> = None;
    let mut audio_at = embassy_time::Instant::now();
    let mut video_at = embassy_time::Instant::now();
    let mut mic_last = 0u32;
    let mut video_gen = 0;
    let deadline = embassy_time::Instant::now() + AUTH_WINDOW;

    loop {
        // Complete frames first: a read is only ever cancelled before it takes bytes.
        loop {
            match next_frame(&rx[..rx_len], &mut msg) {
                None => break,
                Some(Err(code)) => {
                    let _ = close(stream, code).await;
                    return true;
                }
                Some(Ok((used, event))) => {
                    rx.copy_within(used..rx_len, 0);
                    rx_len -= used;
                    match event {
                        Event::Close => {
                            let _ = close(stream, 1000).await;
                            return true;
                        }
                        Event::Ping(len) => {
                            if send_frame(stream, 0x0a, &msg[..len]).await.is_err() {
                                return true;
                            }
                        }
                        Event::Pong | Event::Ignore => {}
                        Event::Text(len) => {
                            if !authed {
                                authed = authenticate(&msg[..len], watch.key());
                                if !authed {
                                    let _ = close(stream, 1008).await;
                                    return true;
                                }
                                if !send_text(stream, b"{\"t\":\"ready\"}").await {
                                    return true;
                                }
                                last = None;
                                continue;
                            }
                            if !handle_text(
                                stream,
                                &msg[..len],
                                watch,
                                context,
                                &mut last,
                                &mut mask,
                            )
                            .await
                            {
                                return true;
                            }
                        }
                        Event::Binary(len) => {
                            if !authed {
                                let _ = close(stream, 1008).await;
                                return true;
                            }
                            match &msg[..len] {
                                [LANE_AUDIO_IN, audio @ ..] => {
                                    media::speaker().push(audio);
                                    // Three seconds of silence ends the source; the next frame
                                    // that finds the ring idle starts a fresh one.
                                    if let Some(shared) = watch.speaker()
                                        && !playback::sounding(shared)
                                    {
                                        match playback::start_source(
                                            shared,
                                            Box::new(live::Live::new()),
                                        ) {
                                            Ok(()) => log::info!(
                                                "[WS] the browser's voice took the speaker"
                                            ),
                                            Err(error) => log::warn!(
                                                "[WS] the speaker refused the browser: {error}"
                                            ),
                                        }
                                    }
                                }
                                [LANE_VIDEO_IN, _, _, video @ ..] => {
                                    media::remote().publish(video);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }

        if authed {
            if let Some(now) = watch.state() {
                let sent = match last {
                    None => full_message(&now, mask, &mut scratch),
                    Some(prev) if prev != now => diff_message(&now, &prev, mask, &mut scratch),
                    _ => None,
                };
                if let Some(len) = sent
                    && !send_text(stream, &scratch[..len]).await
                {
                    return true;
                }
                // Recorded even when nothing was sent, so the same change is not re-sent.
                last = Some(now);
            }
            if !stream_media(
                stream,
                &mut audio_at,
                &mut video_at,
                &mut mic_last,
                &mut video_gen,
                &mut media_frame,
                &mut mic_samples,
            )
            .await
            {
                media::want(0);
                return true;
            }
        }

        if rx_len == rx.len() {
            log::warn!("[WS] a frame did not fit {RX_BYTES} B");
            let _ = close(stream, 1009).await;
            return true;
        }
        let wait = if authed {
            TICK
        } else {
            deadline.saturating_duration_since(embassy_time::Instant::now())
        };
        if wait.as_ticks() == 0 {
            let _ = close(stream, 1008).await;
            return true;
        }
        match select(stream.read(&mut rx[rx_len..]), Timer::after(wait)).await {
            Either::First(Ok(0)) | Either::First(Err(())) => return true,
            Either::First(Ok(n)) => rx_len += n,
            Either::Second(()) => {
                if !authed {
                    let _ = close(stream, 1008).await;
                    return true;
                }
            }
        }
    }
}

/// Reads one JSON message and answers it. `false` means the connection is gone.
async fn handle_text(
    stream: &mut Stream<'_, '_>,
    bytes: &[u8],
    watch: &LinkWatch,
    context: &RequestFacts<'_>,
    last: &mut Option<WebState>,
    mask: &mut u16,
) -> bool {
    let Some(object) = Object::parse(bytes) else {
        return send_text(stream, b"{\"t\":\"err\",\"msg\":\"bad json\"}").await;
    };
    let id = object.int("id");
    let Some(kind) = object.str("t") else {
        return send_text(stream, b"{\"t\":\"err\",\"msg\":\"no t\"}").await;
    };
    match kind {
        "hello" => {
            *last = None;
            send_text(stream, b"{\"t\":\"ready\"}").await
        }
        // The loop sends a whole state next time round.
        "state" => {
            *last = None;
            true
        }
        "sub" => {
            let next = match object.str("fields") {
                None => FIELD_ALL,
                Some(text) => text
                    .split([',', ' '])
                    .filter(|name| !name.is_empty())
                    .fold(0, |mask, name| mask | field_mask(name).unwrap_or(0)),
            };
            if next == 0 {
                return write_err(stream, id, "no such field").await;
            }
            *mask = next;
            *last = None;
            write_ack(stream, id).await
        }
        "op" => {
            let Some(op) = object.str("op") else {
                return send_text(stream, b"{\"t\":\"err\",\"msg\":\"no op\"}").await;
            };
            let fresh = watch.state();
            let facts = RequestFacts {
                state: fresh.as_ref(),
                ..*context
            };
            match dispatch(op, &object, &facts) {
                Ok(verb) => {
                    if let Some(key) = verb.network.as_ref().and_then(|command| match command {
                        crate::state::NetworkCommand::SetKey(key) => Some(*key),
                        _ => None,
                    }) {
                        watch.note_key(key);
                    }
                    if let Some(intent) = verb.intent {
                        watch
                            .bus()
                            .send(crate::shared::intent::Intent::Business(intent))
                            .await;
                    }
                    if let Some(command) = verb.network {
                        let join = matches!(command, crate::state::NetworkCommand::Join(_));
                        watch.network().commands.send(command).await;
                        if join {
                            return true;
                        }
                    }
                    write_ack(stream, id).await
                }
                Err(reason) => write_err(stream, id, reason).await,
            }
        }
        "media" => {
            let mut bits = 0;
            if object.bool("audio") == Some(true) {
                bits |= media::WANT_MIC;
            }
            if object.bool("video") == Some(true) {
                bits |= media::WANT_VIDEO;
            }
            if object.bool("remote") == Some(true) {
                bits |= media::WANT_REMOTE;
            }
            if let Some(fps) = object.int("fps") {
                media::set_frame_ms(1_000 / (fps.clamp(1, 10) as u32));
            }
            if let Some(volume) = object.int("volume") {
                let percent = volume.clamp(0, 100) as u8;
                if let Some(shared) = watch.speaker() {
                    match playback::set_volume(shared, percent) {
                        Ok(()) => log::debug!("[WS] speaker volume {percent}%"),
                        Err(error) => log::warn!("[WS] volume refused: {error}"),
                    }
                }
            }
            media::want(bits);
            watch.wake_render();
            let action = if bits & media::WANT_MIC != 0 {
                AudioIntent::Start
            } else {
                // The device's own Audio page would otherwise say "recording" for the rest of
                // the session: the lane stops either way, and the page has to show that.
                AudioIntent::Stop
            };
            watch
                .bus()
                .send(Intent::Business(BusinessIntent::Audio(action)))
                .await;
            write_ack(stream, id).await
        }
        // The browser drops what it already handed over: a pause, a seek, a stop.
        "speaker" => {
            if object.bool("query") == Some(true) {
                // How fast the speaker is eating the wire, as a running byte count: sampled
                // twice, it answers "why is the file slow" without anyone listening.
                return write_bytes(stream, id, media::speaker_taken()).await;
            }
            media::flush_speaker();
            watch.wake_render();
            write_ack(stream, id).await
        }
        _ => send_text(stream, b"{\"t\":\"err\",\"msg\":\"unknown t\"}").await,
    }
}

/// Sends whatever the media lanes have for this tick: the microphone every 25 ms (whatever
/// the lane gathered, so a late tick loses nothing), one camera frame per selected pace.
async fn stream_media(
    stream: &mut Stream<'_, '_>,
    audio_at: &mut embassy_time::Instant,
    video_at: &mut embassy_time::Instant,
    mic_last: &mut u32,
    video_gen: &mut u32,
    frame: &mut alloc::vec::Vec<u8>,
    samples: &mut [i16],
) -> bool {
    let now = embassy_time::Instant::now();
    let wanted = media::wanted();
    // Sampled before this tick's first write: the microphone frame below would otherwise make
    // the queue look busy and drop the camera for the whole session.
    let backlog_ok = stream.send_queue() <= SEND_QUEUE_LIMIT;

    if wanted & media::WANT_MIC != 0 && now >= *audio_at {
        *audio_at = now + AUDIO_PERIOD;
        let got = media::mic().take(samples, mic_last);
        // Every sample the lane buffered since the last tick travels, so a late tick does
        // not shorten the audio.
        let mut len = 1;
        frame[0] = LANE_AUDIO_OUT;
        for sample in &samples[..got] {
            frame[len] = live::encode(*sample);
            len += 1;
        }
        // A board with no microphone wired has nothing to say; the lane byte alone would be
        // a frame per period that reads as silence at the other end.
        if len > 1 && send_frame(stream, 0x02, &frame[..len]).await.is_err() {
            log::warn!("[WS] the microphone frame could not be sent");
            return false;
        }
    }

    if wanted & media::WANT_VIDEO != 0 && now >= *video_at {
        let generation = media::camera().generation();
        if generation != *video_gen {
            *video_gen = generation;
            *video_at = now + Duration::from_millis(u64::from(media::camera_ms()));
            if frame.len() < 5 + media::CAMERA_MAX_BYTES {
                frame.resize(5 + media::CAMERA_MAX_BYTES, 0);
            }
            // A picture a racing publish tore is nobody's to retry, so the lane is released in
            // both arms: leaving it waiting would stop the producer encoding from now on.
            let copied = media::camera().copy(&mut frame[5..]);
            if let Some(len) = copied {
                frame[0] = LANE_VIDEO_OUT;
                frame[1] = (media::CAMERA_WIDTH >> 8) as u8;
                frame[2] = media::CAMERA_WIDTH as u8;
                frame[3] = (media::CAMERA_HEIGHT >> 8) as u8;
                frame[4] = media::CAMERA_HEIGHT as u8;
                let total = 5 + len;
                // The backlog is bounded at half the socket's buffer: past that a picture
                // outlasts the microphone's write budget and takes the page with it
                // (`@/records/iot/https-ws.md`).
                if backlog_ok && stream.send_capacity() >= total + RECORD_OVERHEAD {
                    if send_frame(stream, 0x02, &frame[..total]).await.is_err() {
                        log::warn!("[WS] the camera frame could not be sent");
                        return false;
                    }
                } else {
                    log::debug!(
                        "[WS] a camera frame was dropped: queue {} B, room {} B, need {} B",
                        stream.send_queue(),
                        stream.send_capacity(),
                        total + RECORD_OVERHEAD
                    );
                }
            }
            media::camera().delivered();
        }
    }
    true
}

fn full_message(state: &WebState, mask: u16, out: &mut [u8]) -> Option<usize> {
    wrap(b"{\"t\":\"state\",\"state\":", out, |body| {
        state.json_fields(body, mask)
    })
}

fn diff_message(state: &WebState, prev: &WebState, mask: u16, out: &mut [u8]) -> Option<usize> {
    let len = wrap(b"{\"t\":\"diff\",\"d\":", out, |body| {
        state.diff_fields(prev, body, mask)
    })?;
    // A diff whose subscribed groups all stayed put is not worth a frame.
    let head = b"{\"t\":\"diff\",\"d\":".len();
    (len != head + EMPTY + 1).then_some(len)
}

fn wrap(
    head: &[u8],
    out: &mut [u8],
    body: impl FnOnce(&mut [u8]) -> Option<usize>,
) -> Option<usize> {
    let start = head.len();
    let end = out.len() - 1;
    let len = body(&mut out[start..end])?;
    out[..start].copy_from_slice(head);
    out[start + len] = b'}';
    Some(start + len + 1)
}

async fn write_ack(stream: &mut Stream<'_, '_>, id: Option<i64>) -> bool {
    let mut out = [0u8; 48];
    let mut sink = Bounded::new(&mut out);
    let ok = sink.write(b"{\"t\":\"ack\"") && push_id(&mut sink, id) && sink.write(b"}");
    let len = sink.written();
    ok && send_text(stream, &out[..len]).await
}

/// An ack that also carries one running count, for a caller measuring a rate across two reads.
async fn write_bytes(stream: &mut Stream<'_, '_>, id: Option<i64>, bytes: u32) -> bool {
    let mut out = [0u8; 64];
    let mut sink = Bounded::new(&mut out);
    let ok = sink.write(b"{\"t\":\"ack\"")
        && push_id(&mut sink, id)
        && sink.write(b",\"bytes\":")
        && push_i64(&mut sink, i64::from(bytes))
        && sink.write(b"}");
    let len = sink.written();
    ok && send_text(stream, &out[..len]).await
}

async fn write_err(stream: &mut Stream<'_, '_>, id: Option<i64>, reason: &str) -> bool {
    let mut out = [0u8; 96];
    let mut sink = Bounded::new(&mut out);
    let ok = sink.write(b"{\"t\":\"err\"")
        && push_id(&mut sink, id)
        && sink.write(b",\"msg\":")
        && write_json_string(&mut sink, reason.as_bytes())
        && sink.write(b"}");
    let len = sink.written();
    ok && send_text(stream, &out[..len]).await
}

fn push_id(out: &mut impl Sink, id: Option<i64>) -> bool {
    match id {
        Some(id) => out.write(b",\"id\":") && push_i64(out, id),
        None => true,
    }
}

fn write_json_string(out: &mut impl Sink, bytes: &[u8]) -> bool {
    out.write(b"\"") && bytes.iter().all(|byte| out.write(&[*byte])) && out.write(b"\"")
}

fn authenticate(bytes: &[u8], key: iot_core::web::DeviceKey) -> bool {
    Object::parse(bytes)
        .and_then(|object| object.str("key").map(|text| key.matches(text)))
        .unwrap_or(false)
}

async fn handshake(stream: &mut Stream<'_, '_>, key: &str) -> bool {
    let mut hasher = Sha1::new();
    hasher.update(key.as_bytes());
    hasher.update(GUID);
    let digest = hasher.finalize();
    let mut accept = [0u8; 28];
    base64(&digest, &mut accept);

    let mut head = [0u8; 192];
    let prefix = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ";
    let suffix = b"\r\n\r\n";
    let total = prefix.len() + 28 + suffix.len();
    head[..prefix.len()].copy_from_slice(prefix);
    head[prefix.len()..prefix.len() + 28].copy_from_slice(&accept);
    head[prefix.len() + 28..total].copy_from_slice(suffix);
    write_all(stream, &head[..total]).await.is_ok()
}

fn base64(input: &[u8], out: &mut [u8]) -> usize {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut at = 0;
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let value = (b0 << 16) | (b1 << 8) | b2;
        out[at] = TABLE[(value >> 18) as usize & 0x3f];
        out[at + 1] = TABLE[(value >> 12) as usize & 0x3f];
        out[at + 2] = if chunk.len() > 1 {
            TABLE[(value >> 6) as usize & 0x3f]
        } else {
            b'='
        };
        out[at + 3] = if chunk.len() > 2 {
            TABLE[value as usize & 0x3f]
        } else {
            b'='
        };
        at += 4;
    }
    at
}

enum Event {
    Text(usize),
    Binary(usize),
    Ping(usize),
    Pong,
    Close,
    Ignore,
}

/// Parses one whole client frame; `None` means the buffer holds only part of it.
fn next_frame(rx: &[u8], msg: &mut [u8]) -> Option<Result<(usize, Event), u16>> {
    if rx.len() < 2 {
        return None;
    }
    let fin = rx[0] & 0x80 != 0;
    let opcode = rx[0] & 0x0f;
    let masked = rx[1] & 0x80 != 0;
    let mut len = usize::from(rx[1] & 0x7f);
    let mut at = 2;
    match len {
        126 => {
            if rx.len() < 4 {
                return None;
            }
            len = usize::from(u16::from_be_bytes([rx[2], rx[3]]));
            at = 4;
        }
        127 => return Some(Err(1009)),
        _ => {}
    }
    if !masked || !fin {
        return Some(Err(1002));
    }
    if len > msg.len() {
        return Some(Err(1009));
    }
    if rx.len() < at + 4 + len {
        return None;
    }
    let mask = [rx[at], rx[at + 1], rx[at + 2], rx[at + 3]];
    at += 4;
    for (index, byte) in rx[at..at + len].iter().enumerate() {
        msg[index] = byte ^ mask[index & 3];
    }
    let event = match opcode {
        0x1 => Event::Text(len),
        0x2 => Event::Binary(len),
        0x8 => Event::Close,
        0x9 => Event::Ping(len),
        0xa => Event::Pong,
        _ => Event::Ignore,
    };
    Some(Ok((at + len, event)))
}

async fn send_text(stream: &mut Stream<'_, '_>, text: &[u8]) -> bool {
    send_frame(stream, 0x01, text).await.is_ok()
}

async fn send_frame(stream: &mut Stream<'_, '_>, opcode: u8, payload: &[u8]) -> Result<(), ()> {
    let mut head = [0u8; 4];
    head[0] = 0x80 | opcode;
    let len = payload.len();
    let used = if len < 126 {
        head[1] = len as u8;
        2
    } else if len <= usize::from(u16::MAX) {
        head[1] = 126;
        head[2..4].copy_from_slice(&(len as u16).to_be_bytes());
        4
    } else {
        return Err(());
    };
    let wrote = with_timeout(WRITE_BUDGET, async {
        write_all(stream, &head[..used]).await?;
        write_all(stream, payload).await
    })
    .await;
    match wrote {
        Ok(result) => result,
        Err(_) => {
            log::warn!("[WS] a frame did not drain within {WRITE_BUDGET:?}");
            Err(())
        }
    }
}

/// A socket write may take fewer bytes than it was handed; the frame parser on the other end
/// has no way to know, so a short write would desynchronise the stream.
async fn write_all(stream: &mut Stream<'_, '_>, mut bytes: &[u8]) -> Result<(), ()> {
    while !bytes.is_empty() {
        match stream.write(bytes).await {
            Ok(0) | Err(()) => return Err(()),
            Ok(n) => bytes = &bytes[n..],
        }
    }
    Ok(())
}

async fn close(stream: &mut Stream<'_, '_>, code: u16) -> Result<(), ()> {
    send_frame(stream, 0x08, &code.to_be_bytes()).await
}

async fn write_http(stream: &mut Stream<'_, '_>, response: Response<'_>) -> Result<(), ()> {
    let mut head = [0u8; 256];
    let len = response.write_head(&mut head, true).ok_or(())?;
    write_all(stream, &head[..len]).await?;
    write_all(stream, response.body()).await
}
