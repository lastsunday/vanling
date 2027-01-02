//! The page's two WebSocket lanes: `/ws` carries the state stream and the voice, `/ws/video`
//! carries the camera both ways, so a picture never queues in front of a sample.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use iot_core::drivers::media;
use iot_core::web::json::{Object, push_field, push_string};
use iot_core::web::wire::{Bounded, Sink, push_i64, push_u64};
use iot_core::web::{DeviceKey, Response, Status};
use sha1::{Digest, Sha1};

use super::LinkWatch;
use super::limits::{CONTROL_RX_BYTES, VIDEO_FRAME_BYTES, VIDEO_RX_BYTES};
use super::tls::Stream;
use super::{is_reboot, request_reboot};
use crate::runtime::feature::files::{
    FILE_CHUNK_BYTES, FILE_FLAG_FIN, FILE_HEADER, FILE_LIST_LIMIT, FILE_WINDOW_BYTES, FileInfo,
    FileListing, FilesHub, LANE_FILES_IN, LANE_FILES_OUT, UploadStep, file_header,
    parse_file_frame,
};
use crate::runtime::feature::playback;
use crate::runtime::feature::recording::{
    RECORDING_CHUNK_BYTES, RECORDING_HEADER, RecordingHub, recording_header,
};
use crate::runtime::feature::voice;
use crate::shared::intent::{
    AudioIntent, BusinessIntent, Intent, MediaIntent, PlaybackAction, RecordingIntent,
};
use crate::shared::model::{FilePath, LocalMediaKind, media_kind_for_path};
use crate::shared::snapshot::{
    FIELD_ALL, STATE_BYTES, WebState, diff_message, fields_mask, full_message,
};
use crate::web::route::{RequestFacts, dispatch, write_device_json, write_manifest};
#[cfg(feature = "esp32s3")]
use crate::web::ws::FRAME_HEADROOM;
use crate::web::ws::{Event, FRAME_HEAD, frame_in_place, next_frame};
const GUID: &[u8] = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
#[cfg(feature = "esp32s3")]
const _: () = assert!(CONTROL_RX_BYTES >= FRAME_HEADROOM + voice::FILE_BATCH_BYTES);
const AUTH_WINDOW: Duration = Duration::from_secs(5);
/// The state document plus its wrapper and closing brace.
const STATE_MSG_BYTES: usize = STATE_BYTES + 64;
/// The describe answer: device identity plus the compile-time module manifest.
const MANIFEST_MSG_BYTES: usize = 1_536;
/// One control scratch buffer, large enough for both the state stream and describe.
const SCRATCH_BYTES: usize = FRAME_HEAD
    + if STATE_MSG_BYTES > MANIFEST_MSG_BYTES {
        STATE_MSG_BYTES
    } else {
        MANIFEST_MSG_BYTES
    };
/// Picture lane bytes; the voice lanes live in `voice`.
const LANE_VIDEO_OUT: u8 = 0x13;
/// Browser → device: `[0x17, w_hi, w_lo, h_hi, h_lo, jpeg]`.
const LANE_VIDEO_IN: u8 = 0x17;
const _: () = assert!(SCRATCH_BYTES >= FRAME_HEAD + RECORDING_HEADER + RECORDING_CHUNK_BYTES);
/// How often the loop looks at the media lanes and the state.
const TICK: Duration = Duration::from_millis(25);
/// Longest a diff may wait after the last state message.
const DIFF_INTERVAL: Duration = Duration::from_millis(100);
/// The largest control payload copied beside its header; state and audio reuse the heap buffer.
const SMALL_FRAME: usize = 256;
/// A client that stops reading a picture must not hold its own lane open forever.
const WRITE_BUDGET: Duration = Duration::from_secs(2);
/// An audio frame older than this is already stale on a live call.
const AUDIO_WRITE_BUDGET: Duration = Duration::from_millis(250);
/// Total time one tick may spend writing a microphone burst before a diff or read gets a turn.
const AUDIO_BURST_BUDGET: Duration = Duration::from_millis(20);
const _: () = assert!(STATE_MSG_BYTES >= voice::PACKET_BYTES);
const _: () = assert!(AUDIO_WRITE_BUDGET.as_ticks() <= WRITE_BUDGET.as_ticks());
const _: () = assert!(AUDIO_BURST_BUDGET.as_ticks() < TICK.as_ticks());

/// Which half of the media a session owns; each lane asks for its own bits and releases them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Lane {
    Control,
    Video,
}

/// Serves one lane and lets go of what it asked the board for, however the session ends.
pub(super) async fn serve(
    stream: &mut Stream<'_, '_>,
    key: Option<&str>,
    watch: &LinkWatch,
    context: &RequestFacts<'_>,
    lane: Lane,
) -> bool {
    let owned = match lane {
        Lane::Control => media::WANT_MIC,
        Lane::Video => media::WANT_VIDEO | media::WANT_REMOTE,
    };
    let started = Instant::now();
    let mut voice_session = None;
    let mut file_session = FileSession::default();
    let ended = session(
        stream,
        key,
        watch,
        context,
        lane,
        &mut voice_session,
        &mut file_session,
    )
    .await;
    file_session.cleanup(watch);
    if let Some(id) = voice_session
        && let Some((live, file)) = watch.voice().close(id)
        && let Some(shared) = watch.speaker()
    {
        playback::close_channel(shared, live);
        playback::close_channel(shared, file);
    }
    if lane == Lane::Control {
        // The page cannot release these over a lane that is already gone; both intents are
        // idempotent when nothing is running or playing and neither counts as a user action.
        for intent in [
            RecordingIntent::SessionStop,
            RecordingIntent::SessionStopPlay,
        ] {
            watch
                .bus()
                .send(Intent::Business(BusinessIntent::Recording(intent)))
                .await;
        }
    }
    media::release(owned);
    // A released lane leaves the picture it drew in the buffer; the parked renderer owes the
    // user's page a paint.
    watch.wake_render();
    if lane == Lane::Video {
        // DevTools shows the page's reconnects as sockets piling up; this says how long the
        // device kept each one, and the warnings above say why it ended.
        log::info!(
            "[WS] video session ended after {} ms",
            started.elapsed().as_millis()
        );
    }
    ended
}

async fn session(
    stream: &mut Stream<'_, '_>,
    key: Option<&str>,
    watch: &LinkWatch,
    context: &RequestFacts<'_>,
    lane: Lane,
    voice_session: &mut Option<voice::SessionId>,
    file_session: &mut FileSession,
) -> bool {
    let Some(key) = key else {
        let _ = write_http(stream, Response::text(Status::BadRequest, "no key")).await;
        return true;
    };
    if !handshake(stream, key).await {
        return true;
    }

    // Heap-backed: a page server reserves its buffers per open session, not in `.bss`. The
    // video lane's picture is the only large one, and only while the camera page is open.
    let (rx_bytes, frame_bytes) = match lane {
        Lane::Control => (CONTROL_RX_BYTES, 0),
        Lane::Video => (VIDEO_RX_BYTES, FRAME_HEAD + VIDEO_FRAME_BYTES),
    };
    let mut rx = alloc::vec![0u8; rx_bytes];
    let mut rx_len = 0;
    let mut frame = alloc::vec![0u8; frame_bytes];
    let mut remote_rgb = alloc::vec![
        0u8;
        if lane == Lane::Video {
            media::REMOTE_RGB_BYTES
        } else {
            0
        }
    ];
    let mut scratch = alloc::vec![0u8; if lane == Lane::Control { SCRATCH_BYTES } else { 0 }];
    let mut authed = false;
    let mut _open = None;
    let mut pager = Pager {
        last: None,
        mask: FIELD_ALL,
        voice: None,
    };
    let mut state_at = Instant::now();
    // Allocated only while a microphone stream is running: a scene-only control session has no
    // speaker or mic, and keeping a 1.3 KB packet inline would sit in the C6 session's future.
    let mut packet: Option<Box<voice::Packet>> = None;
    let mut audio_last = 0u32;
    let mut video_gen = 0;
    let mut upload = media::StreamLedger::new();
    let deadline = Instant::now() + AUTH_WINDOW;

    loop {
        if !watch.serving() {
            if authed {
                if lane == Lane::Control {
                    let _ = send_pending_state(
                        stream,
                        watch,
                        &mut pager,
                        &mut scratch,
                        &mut state_at,
                        true,
                    )
                    .await;
                }
                let _ = close(stream, 1001, Some(watch)).await;
            }
            return true;
        }
        // Complete frames first: a read is only ever cancelled before it takes bytes.
        while let Some(parsed) = next_frame(&mut rx[..rx_len]) {
            let (used, payload, event) = match parsed {
                Ok(parsed) => parsed,
                Err(code) => {
                    log::warn!("[WS] the client frame was refused ({code})");
                    let _ = close(stream, code, authed.then_some(watch)).await;
                    return true;
                }
            };
            match event {
                Event::Close => {
                    if authed {
                        watch.note_ws_rx(used, false);
                    }
                    let _ = close(stream, 1000, authed.then_some(watch)).await;
                    return true;
                }
                Event::Ping => {
                    if authed {
                        watch.note_ws_rx(used, false);
                    }
                    if send_frame(stream, 0x0a, &rx[payload], authed.then_some(watch), false).await
                        != Written::Sent
                    {
                        log::debug!("[WS] a pong could not be sent");
                        return true;
                    }
                }
                Event::Pong | Event::Ignore => {
                    if authed {
                        watch.note_ws_rx(used, false);
                    }
                }
                Event::Text => {
                    if !authed {
                        authed = authenticate(&rx[payload], watch.key());
                        if !authed {
                            let _ = close(stream, 1008, None).await;
                            return true;
                        }
                        watch.note_ws_rx(used, true);
                        _open = Some(watch.ws_session());
                        if lane == Lane::Control
                            && voice_session.is_none()
                            && let Some(shared) = watch.speaker()
                            && let Some((live, file)) = playback::open_channels(shared)
                        {
                            let id = watch.voice().open(live, file);
                            *voice_session = Some(id);
                            pager.voice = Some(id);
                        }
                        if !send_text(stream, b"{\"t\":\"ready\"}", watch).await {
                            log::debug!("[WS] the ready frame could not be sent");
                            return true;
                        }
                        pager.last = None;
                    } else {
                        watch.note_ws_rx(used, true);
                        if !handle_text(
                            stream,
                            &rx[payload],
                            watch,
                            context,
                            lane,
                            &mut pager,
                            &mut scratch,
                            file_session,
                        )
                        .await
                        {
                            log::debug!("[WS] the answer to a command did not finish");
                            return true;
                        }
                    }
                }
                Event::Binary => {
                    if !authed {
                        let _ = close(stream, 1008, None).await;
                        return true;
                    }
                    watch.note_ws_rx(used, true);
                    handle_binary(
                        watch,
                        lane,
                        &rx[payload],
                        *voice_session,
                        &mut remote_rgb,
                        &mut upload,
                        file_session,
                    );
                }
            }
            rx.copy_within(used..rx_len, 0);
            rx_len -= used;
        }

        // No whole frame could be parsed and there is no room to finish one: this client sent
        // something the lane cannot hold, so close instead of reading nothing forever.
        if rx_len == rx.len() {
            log::warn!("[WS] the lane's buffer is full at {} B", rx_len);
            let _ = close(stream, 1009, authed.then_some(watch)).await;
            return true;
        }

        if authed {
            // Audio goes before the state diff: a slow diff write must not hold a fresh packet.
            let alive = match lane {
                Lane::Control => {
                    if media::wanted() & media::WANT_MIC == 0 {
                        true
                    } else {
                        let packet = packet.get_or_insert_with(|| Box::new(voice::Packet::ZERO));
                        relay_voice(
                            watch,
                            watch.voice(),
                            stream,
                            packet,
                            &mut audio_last,
                            &mut scratch,
                        )
                        .await
                    }
                }
                Lane::Video => stream_video(watch, stream, &mut video_gen, &mut frame).await,
            };
            if !alive {
                log::debug!("[WS] the {lane:?} lane could not write");
                return true;
            }
            if lane == Lane::Control && !pump_files(stream, watch, file_session).await {
                return true;
            }
            if lane == Lane::Control
                && !send_pending_state(
                    stream,
                    watch,
                    &mut pager,
                    &mut scratch,
                    &mut state_at,
                    false,
                )
                .await
            {
                return true;
            }
        }

        if rx_len == rx.len() {
            log::warn!("[WS] a {lane:?} frame did not fit {rx_bytes} B");
            let _ = close(stream, 1009, authed.then_some(watch)).await;
            return true;
        }
        let wait = if authed {
            TICK
        } else {
            deadline.saturating_duration_since(Instant::now())
        };
        if wait.as_ticks() == 0 {
            let _ = close(stream, 1008, None).await;
            return true;
        }
        match select(stream.read(&mut rx[rx_len..]), Timer::after(wait)).await {
            Either::First(Ok(0)) => {
                log::debug!("[WS] the client closed the {lane:?} lane");
                return true;
            }
            Either::First(Err(())) => {
                log::warn!("[WS] the lane read failed");
                return true;
            }
            Either::First(Ok(n)) => rx_len += n,
            Either::Second(()) => {
                if !authed {
                    let _ = close(stream, 1008, None).await;
                    return true;
                }
            }
        }
    }
}

/// One binary message on the lane it arrived on; nothing a lane does not own is accepted.
#[allow(clippy::too_many_arguments)]
fn handle_binary(
    watch: &LinkWatch,
    lane: Lane,
    bytes: &[u8],
    session: Option<voice::SessionId>,
    remote_rgb: &mut [u8],
    upload: &mut media::StreamLedger,
    file_session: &mut FileSession,
) {
    match (lane, bytes) {
        (Lane::Control, [LANE_FILES_IN, ..]) => {
            let Some(hub) = watch.files() else {
                return;
            };
            let Some(frame) = parse_file_frame(bytes) else {
                file_session.fail_upload(hub, "invalid frame");
                return;
            };
            let Some(active) = file_session.upload.as_ref() else {
                return;
            };
            if active.transfer != frame.transfer || frame.total != active.total {
                file_session.fail_upload(hub, "invalid transfer");
                return;
            }
            if frame.flags & !FILE_FLAG_FIN != 0 || frame.payload.len() > FILE_CHUNK_BYTES {
                file_session.fail_upload(hub, "invalid frame");
                return;
            }
            let fin = frame.flags & FILE_FLAG_FIN != 0;
            match hub.upload_write(frame.transfer, frame.offset, frame.payload, fin) {
                Ok(UploadStep::Progress {
                    transfer,
                    received,
                    total,
                }) => file_session.outbox.push(FileEvent::Progress {
                    transfer,
                    offset: received,
                    total,
                }),
                Ok(UploadStep::Done {
                    transfer,
                    path,
                    size,
                }) => {
                    file_session.upload = None;
                    file_session.outbox.push(FileEvent::Complete {
                        transfer,
                        path,
                        size,
                    });
                }
                Err(msg) => {
                    hub.cancel_transfer(frame.transfer);
                    file_session.upload = None;
                    file_session.outbox.push(FileEvent::Error {
                        transfer: frame.transfer,
                        msg,
                    });
                }
            }
        }
        (Lane::Control, [voice::LANE_IN, opus @ ..]) => {
            if watch.speaker().is_none() {
                return;
            }
            let Some(session) = session else {
                return;
            };
            let Some(packet) = voice::Packet::new(voice::LANE_IN, opus) else {
                return;
            };
            watch.voice().push_live(session, &packet);
            // The codec lives in the frame loop; wake it so the packet does not wait for an
            // unrelated event before it reaches the speaker.
            watch.wake_render();
        }
        (Lane::Control, [voice::LANE_FILE_IN, batch @ ..]) => {
            if watch.speaker().is_none() {
                return;
            }
            let Some(session) = session else {
                return;
            };
            watch.voice().push_file_batch(session, batch);
            watch.wake_render();
        }
        (Lane::Video, [LANE_VIDEO_IN, w_hi, w_lo, h_hi, h_lo, jpeg @ ..])
            if !jpeg.is_empty() && jpeg.len() <= media::REMOTE_JPEG_MAX =>
        {
            let budget = media::upload_budget(media::remote_tier());
            if !upload.admit(budget, Instant::now().as_millis()) {
                return;
            }
            let width = usize::from(u16::from_be_bytes([*w_hi, *w_lo]));
            let height = usize::from(u16::from_be_bytes([*h_hi, *h_lo]));
            let started = Instant::now();
            let published = media::publish_remote_jpeg(jpeg, width, height, remote_rgb);
            let work_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
            let bytes = u32::try_from(jpeg.len()).unwrap_or(u32::MAX);
            upload.charge(budget, bytes, work_ms, Instant::now().as_millis());
            if published {
                watch.wake_render();
            }
        }
        _ => {}
    }
}

/// The two independent knobs in a control `media` message: mic demand and speaker volume.
fn control_media(object: &Object) -> (Option<bool>, Option<u8>) {
    (
        object.bool("audio"),
        object.int("volume").map(|value| value.clamp(0, 100) as u8),
    )
}

/// The device stream and browser uplink tiers from one `media` message; unknown ids are ignored.
fn video_tiers(object: &Object) -> (Option<media::ResourceTier>, Option<media::ResourceTier>) {
    (
        object
            .str("videoTier")
            .and_then(media::ResourceTier::from_id),
        object
            .str("remoteTier")
            .and_then(media::ResourceTier::from_id),
    )
}

struct Pager {
    last: Option<WebState>,
    mask: u32,
    voice: Option<voice::SessionId>,
}

fn encode_state(
    state: &WebState,
    previous: Option<WebState>,
    mask: u32,
    body: &mut [u8],
) -> Option<usize> {
    match previous {
        None => full_message(state, body),
        Some(prev) => diff_message(state, &prev, mask, body),
    }
}

/// Sends the latest state when it changed and the throttle allows; `false` means the lane is gone.
async fn send_pending_state(
    stream: &mut Stream<'_, '_>,
    watch: &LinkWatch,
    pager: &mut Pager,
    scratch: &mut [u8],
    state_at: &mut Instant,
    force: bool,
) -> bool {
    let Some(state) = watch.state() else {
        return true;
    };
    if pager.last == Some(state) {
        return true;
    }
    let now = Instant::now();
    if !force && pager.last.is_some() && now < *state_at {
        return true;
    }
    let len = encode_state(&state, pager.last, pager.mask, &mut scratch[FRAME_HEAD..]);
    match len {
        None => {
            pager.last = Some(state);
            true
        }
        Some(len) => match send_state(stream, scratch, len, watch).await {
            Written::Sent => {
                pager.last = Some(state);
                *state_at = now + DIFF_INTERVAL;
                true
            }
            // Without advancing `last` the next tick recomputes the whole change.
            Written::TimedOut => {
                *state_at = now + DIFF_INTERVAL;
                true
            }
            Written::Lost => false,
        },
    }
}

/// Reads one JSON message and answers it. `false` means the connection is gone.
#[allow(clippy::too_many_arguments)]
async fn handle_text(
    stream: &mut Stream<'_, '_>,
    bytes: &[u8],
    watch: &LinkWatch,
    context: &RequestFacts<'_>,
    lane: Lane,
    pager: &mut Pager,
    scratch: &mut [u8],
    file_session: &mut FileSession,
) -> bool {
    let Some(object) = Object::parse(bytes) else {
        return send_text(stream, b"{\"t\":\"err\",\"msg\":\"bad json\"}", watch).await;
    };
    let id = object.int("id");
    let Some(kind) = object.str("t") else {
        return send_text(stream, b"{\"t\":\"err\",\"msg\":\"no t\"}", watch).await;
    };
    // The video lane is only for the camera; the state and the verbs belong to `/ws`.
    if lane == Lane::Video && !matches!(kind, "hello" | "media") {
        return write_err(stream, id, "not this lane", watch).await;
    }
    match kind {
        "hello" => {
            pager.last = None;
            send_text(stream, b"{\"t\":\"ready\"}", watch).await
        }
        // The loop sends a whole state next time round.
        "state" => {
            pager.last = None;
            true
        }
        "describe" | "manifest" => {
            let fresh = watch.state();
            let facts = RequestFacts {
                state: fresh.as_ref(),
                cert: fresh.as_ref().and_then(|state| state.cert),
                ..*context
            };
            let describe = kind == "describe";
            match describe_message(scratch, id, &facts, describe) {
                Some(len) => send_text(stream, &scratch[..len], watch).await,
                None => write_err(stream, id, "the manifest did not fit", watch).await,
            }
        }
        "sub" => {
            let next = fields_mask(object.str("fields"));
            if next == 0 {
                return write_err(stream, id, "no such field", watch).await;
            }
            pager.mask = next;
            pager.last = None;
            write_ack(stream, id, watch).await
        }
        "op" => {
            let Some(op) = object.str("op") else {
                return send_text(stream, b"{\"t\":\"err\",\"msg\":\"no op\"}", watch).await;
            };
            if op == "files" {
                return handle_files_text(stream, &object, id, watch, file_session).await;
            }
            let fresh = watch.state();
            let facts = RequestFacts {
                state: fresh.as_ref(),
                cert: fresh.as_ref().and_then(|state| state.cert),
                ..*context
            };
            match dispatch(op, &object, &facts) {
                Ok(verb) => {
                    let download = verb.download;
                    let reboot = verb.intent.as_ref().is_some_and(is_reboot);
                    if let Some(intent) = verb.intent
                        && !reboot
                    {
                        watch.bus().send(Intent::Remote(intent)).await;
                    }
                    if let Some(recording) = download {
                        let Some(hub) = watch.recording() else {
                            return write_err(stream, id, "no recording store", watch).await;
                        };
                        let Some(meta) = hub.recording(recording) else {
                            return write_err(stream, id, "no such recording", watch).await;
                        };
                        if !write_ack(stream, id, watch).await {
                            return false;
                        }
                        return stream_recording(stream, hub, meta.id, meta.bytes, scratch, watch)
                            .await;
                    }
                    let acked = write_ack(stream, id, watch).await;
                    if acked && reboot {
                        request_reboot(watch.bus()).await;
                    }
                    acked
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "media" => {
            match lane {
                Lane::Control => {
                    let (audio, volume) = control_media(&object);
                    if let Some(audio) = audio {
                        if audio {
                            media::demand(media::WANT_MIC);
                        } else {
                            media::release(media::WANT_MIC);
                        }
                        // The device's own Audio page would otherwise say "recording" for the
                        // rest of the session: the lane stops either way, and the page has to
                        // show that.
                        let action = if audio {
                            AudioIntent::Start
                        } else {
                            AudioIntent::Stop
                        };
                        watch
                            .bus()
                            .send(Intent::Remote(BusinessIntent::Audio(action)))
                            .await;
                    }
                    if let Some(percent) = volume {
                        watch
                            .bus()
                            .send(Intent::Remote(BusinessIntent::Playback(
                                PlaybackAction::SetVolume(percent),
                            )))
                            .await;
                    }
                }
                Lane::Video => {
                    for (name, bit) in
                        [("video", media::WANT_VIDEO), ("remote", media::WANT_REMOTE)]
                    {
                        if object.bool(name) == Some(true) {
                            media::demand(bit);
                        } else {
                            media::release(bit);
                        }
                    }
                    let (video_tier, remote_tier) = video_tiers(&object);
                    if let Some(tier) = video_tier {
                        media::set_video_tier(tier);
                    }
                    if let Some(tier) = remote_tier {
                        media::set_remote_tier(tier);
                    }
                    if let (Some(width), Some(height)) =
                        (object.int("cameraWidth"), object.int("cameraHeight"))
                        && let (Ok(width), Ok(height)) =
                            (usize::try_from(width), usize::try_from(height))
                    {
                        media::set_camera_geometry(width, height);
                    }
                    if let Some(quality) = object.int("cameraQuality") {
                        media::set_camera_quality(quality.clamp(0, 100) as u8);
                    }
                    if let Some(format) = object.str("cameraFormat") {
                        media::set_camera_gray(format == "gray");
                    }
                    watch.wake_render();
                }
            }
            write_ack(stream, id, watch).await
        }
        // The browser dropped its queued file audio: a pause, a seek or a stop.
        "speaker" => {
            if object.bool("query") == Some(true) {
                // Input samples consumed by the mixer plus rejected audio: sampled twice, it
                // answers "why is the file slow" without anyone listening.
                let samples = watch.speaker().map_or(0, playback::samples_taken);
                let dropped = watch
                    .speaker()
                    .map_or(0, playback::mixer_rejected)
                    .saturating_add(watch.voice().dropped());
                let flushes = watch.voice().flushes();
                let pcm_underruns = watch.speaker().map_or(0, playback::pcm_underruns);
                let pcm_underrun_ms = watch.speaker().map_or(0, playback::pcm_underrun_ms);
                let rejected_batches = watch.voice().rejected_batches();
                let ms = Instant::now().as_millis() as u32;
                return write_speaker(
                    stream,
                    id,
                    samples,
                    dropped,
                    flushes,
                    pcm_underruns,
                    pcm_underrun_ms,
                    rejected_batches,
                    ms,
                    watch,
                )
                .await;
            }
            if let Some(session) = pager.voice {
                watch.voice().flush_file(session);
            }
            watch.wake_render();
            write_ack(stream, id, watch).await
        }
        _ => send_text(stream, b"{\"t\":\"err\",\"msg\":\"unknown t\"}", watch).await,
    }
}

struct VecSink(Vec<u8>);

impl Sink for VecSink {
    fn write(&mut self, bytes: &[u8]) -> bool {
        self.0.extend_from_slice(bytes);
        true
    }
}

struct UploadSession {
    transfer: u32,
    total: u32,
}

struct Download {
    transfer: u32,
    path: String,
    size: u32,
    sent: u32,
    acked: u32,
    buffer: Vec<u8>,
}

enum FileEvent {
    Progress {
        transfer: u32,
        offset: u32,
        total: u32,
    },
    Complete {
        transfer: u32,
        path: String,
        size: u32,
    },
    Error {
        transfer: u32,
        msg: &'static str,
    },
}

#[derive(Default)]
struct FileSession {
    download: Option<Download>,
    upload: Option<UploadSession>,
    outbox: Vec<FileEvent>,
}

impl FileSession {
    fn cleanup(&mut self, watch: &LinkWatch) {
        if let Some(hub) = watch.files() {
            if let Some(upload) = self.upload.take() {
                hub.cancel_transfer(upload.transfer);
            }
            if let Some(download) = self.download.take() {
                hub.cancel_transfer(download.transfer);
            }
        }
        self.upload = None;
        self.download = None;
        self.outbox.clear();
    }

    fn fail_upload(&mut self, hub: &FilesHub, msg: &'static str) {
        if let Some(upload) = self.upload.take() {
            hub.cancel_transfer(upload.transfer);
            self.outbox.push(FileEvent::Error {
                transfer: upload.transfer,
                msg,
            });
        }
    }
}

fn open_text_request(object: &Object<'_>) -> Result<(FilePath, BusinessIntent), &'static str> {
    let path = object.str("path").ok_or("no path")?;
    let path = FilePath::parse(path).ok_or("invalid path")?;
    Ok((path, BusinessIntent::Media(MediaIntent::OpenText(path))))
}

fn play_media_request(object: &Object<'_>) -> Result<(FilePath, BusinessIntent), &'static str> {
    let path = object.str("path").ok_or("no path")?;
    let path = FilePath::parse(path).ok_or("invalid path")?;
    let intent = match media_kind_for_path(path.as_str()) {
        LocalMediaKind::Music => MediaIntent::PlayMusic(path),
        LocalMediaKind::Video => MediaIntent::PlayVideo(path),
        _ => return Err("not playable"),
    };
    Ok((path, BusinessIntent::Media(intent)))
}

fn files_action_body(action: &str) -> VecSink {
    let mut out = VecSink(Vec::new());
    let _ = out.write(b"{\"action\":") && push_string(&mut out, action.as_bytes());
    out
}

fn push_file_info(out: &mut impl Sink, info: &FileInfo) -> bool {
    let mut ok = out.write(b"{\"name\":")
        && push_string(out, info.name.as_bytes())
        && out.write(b",\"path\":")
        && push_string(out, info.path.as_bytes())
        && out.write(b",\"dir\":")
        && out.write(if info.is_dir { b"true" } else { b"false" })
        && out.write(b",\"size\":")
        && push_u64(out, info.size);
    if ok && let Some(modified) = info.modified {
        let text = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            modified.year,
            modified.month,
            modified.day,
            modified.hour,
            modified.minute,
            modified.second
        );
        ok = out.write(b",\"modified\":") && push_string(out, text.as_bytes());
    }
    ok && out.write(b"}")
}

fn list_body(path: &str, listing: &FileListing) -> VecSink {
    let mut out = files_action_body("list");
    let mut ok = out.write(b",\"path\":")
        && push_string(&mut out, path.as_bytes())
        && out.write(b",\"entries\":[");
    if ok {
        for (index, entry) in listing.entries.iter().enumerate() {
            if index > 0 && !out.write(b",") {
                ok = false;
                break;
            }
            if !push_file_info(&mut out, entry) {
                ok = false;
                break;
            }
        }
    }
    ok = ok && out.write(b"],\"total\":") && push_u64(&mut out, listing.total as u64);
    if ok && let Some(next) = listing.next {
        ok = out.write(b",\"next\":") && push_u64(&mut out, next as u64);
    }
    if ok && let Some(space) = listing.space {
        ok = out.write(b",\"space\":{\"total\":")
            && push_u64(&mut out, space.total_bytes)
            && out.write(b",\"free\":");
        if ok {
            match space.free_bytes {
                Some(free) => ok = push_u64(&mut out, free),
                None => ok = out.write(b"null"),
            }
        }
        ok = ok && out.write(b"}");
    }
    if ok {
        let _ = out.write(b"}");
    }
    out
}

fn stat_body(info: &FileInfo) -> VecSink {
    let mut out = files_action_body("stat");
    let _ = out.write(b",\"entry\":") && push_file_info(&mut out, info) && out.write(b"}");
    out
}

async fn send_files_body(
    stream: &mut Stream<'_, '_>,
    id: Option<i64>,
    watch: &LinkWatch,
    body: &[u8],
) -> bool {
    if body.last() != Some(&b'}') {
        return false;
    }
    let mut out = VecSink(Vec::new());
    let ok = out.write(b"{\"t\":\"ack\"")
        && push_id(&mut out, id)
        && out.write(b",\"files\":")
        && out.write(body)
        && out.write(b"}");
    ok && send_text(stream, &out.0, watch).await
}

fn arg_usize(object: &Object<'_>, key: &str, default: usize) -> Result<usize, &'static str> {
    match object.int(key) {
        None => Ok(default),
        Some(value) if value >= 0 => usize::try_from(value).map_err(|_| "invalid argument"),
        Some(_) => Err("invalid argument"),
    }
}

fn arg_u32(object: &Object<'_>, key: &str) -> Result<u32, &'static str> {
    match object.int(key) {
        Some(value) if value >= 0 => u32::try_from(value).map_err(|_| "invalid argument"),
        _ => Err("invalid argument"),
    }
}

async fn handle_files_text(
    stream: &mut Stream<'_, '_>,
    object: &Object<'_>,
    id: Option<i64>,
    watch: &LinkWatch,
    state: &mut FileSession,
) -> bool {
    let Some(hub) = watch.files() else {
        return write_err(stream, id, "files unavailable", watch).await;
    };
    let Some(action) = object.str("action") else {
        return write_err(stream, id, "no files action", watch).await;
    };
    match action {
        "list" => {
            let path = object.str("path").unwrap_or("");
            let cursor = match arg_usize(object, "cursor", 0) {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            let limit = match arg_usize(object, "limit", FILE_LIST_LIMIT) {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            match hub.list(path, cursor, limit) {
                Ok(listing) => {
                    let body = list_body(path, &listing);
                    send_files_body(stream, id, watch, &body.0).await
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "stat" => {
            let Some(path) = object.str("path") else {
                return write_err(stream, id, "no path", watch).await;
            };
            match hub.stat(path) {
                Ok(info) => {
                    let body = stat_body(&info);
                    send_files_body(stream, id, watch, &body.0).await
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "openText" => {
            let (path, intent) = match open_text_request(object) {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            match hub.stat(path.as_str()) {
                Ok(info) if !info.is_dir => {}
                Ok(_) => return write_err(stream, id, "is a directory", watch).await,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            }
            watch.bus().send(Intent::Remote(intent)).await;
            let mut body = files_action_body("openText");
            let _ = body.write(b",\"path\":")
                && push_string(&mut body, path.as_bytes())
                && body.write(b"}");
            send_files_body(stream, id, watch, &body.0).await
        }
        "playMedia" => {
            let (path, intent) = match play_media_request(object) {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            match hub.stat(path.as_str()) {
                Ok(info) if !info.is_dir => {}
                Ok(_) => return write_err(stream, id, "is a directory", watch).await,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            }
            watch.bus().send(Intent::Remote(intent)).await;
            let mut body = files_action_body("playMedia");
            let _ = body.write(b",\"path\":")
                && push_string(&mut body, path.as_bytes())
                && body.write(b"}");
            send_files_body(stream, id, watch, &body.0).await
        }
        "stopMedia" => {
            watch
                .bus()
                .send(Intent::Remote(BusinessIntent::Media(MediaIntent::Stop)))
                .await;
            let mut body = files_action_body("stopMedia");
            let _ = body.write(b"}");
            send_files_body(stream, id, watch, &body.0).await
        }
        "pauseMedia" | "resumeMedia" => {
            let intent = if action == "pauseMedia" {
                MediaIntent::Pause
            } else {
                MediaIntent::Resume
            };
            watch
                .bus()
                .send(Intent::Remote(BusinessIntent::Media(intent)))
                .await;
            let mut body = files_action_body(action);
            let _ = body.write(b"}");
            send_files_body(stream, id, watch, &body.0).await
        }
        "mkdir" => {
            let Some(path) = object.str("path") else {
                return write_err(stream, id, "no path", watch).await;
            };
            match hub.mkdir(path) {
                Ok(()) => {
                    let mut body = files_action_body("mkdir");
                    let _ = body.write(b",\"path\":")
                        && push_string(&mut body, path.as_bytes())
                        && body.write(b"}");
                    send_files_body(stream, id, watch, &body.0).await
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "rename" => {
            let (Some(from), Some(to)) = (object.str("from"), object.str("to")) else {
                return write_err(stream, id, "no rename paths", watch).await;
            };
            match hub.rename(from, to) {
                Ok(()) => {
                    let mut body = files_action_body("rename");
                    let _ = body.write(b",\"from\":")
                        && push_string(&mut body, from.as_bytes())
                        && body.write(b",\"to\":")
                        && push_string(&mut body, to.as_bytes())
                        && body.write(b"}");
                    send_files_body(stream, id, watch, &body.0).await
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "delete" => {
            let Some(path) = object.str("path") else {
                return write_err(stream, id, "no path", watch).await;
            };
            match hub.delete(path) {
                Ok(()) => {
                    let mut body = files_action_body("delete");
                    let _ = body.write(b",\"path\":")
                        && push_string(&mut body, path.as_bytes())
                        && body.write(b"}");
                    send_files_body(stream, id, watch, &body.0).await
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "download" => {
            if state.download.is_some() {
                return write_err(stream, id, "busy", watch).await;
            }
            let Some(path) = object.str("path") else {
                return write_err(stream, id, "no path", watch).await;
            };
            match hub.begin_download(path) {
                Ok(start) => {
                    let mut body = files_action_body("download");
                    let mut comma = true;
                    let ok = push_field(&mut body, &mut comma, "transfer")
                        && push_u64(&mut body, u64::from(start.transfer))
                        && push_field(&mut body, &mut comma, "path")
                        && push_string(&mut body, start.path.as_bytes())
                        && push_field(&mut body, &mut comma, "size")
                        && push_u64(&mut body, u64::from(start.size))
                        && push_field(&mut body, &mut comma, "chunk")
                        && push_u64(&mut body, FILE_CHUNK_BYTES as u64)
                        && push_field(&mut body, &mut comma, "window")
                        && push_u64(&mut body, FILE_WINDOW_BYTES as u64)
                        && body.write(b"}");
                    if !ok {
                        return false;
                    }
                    let sent = send_files_body(stream, id, watch, &body.0).await;
                    if sent {
                        state.download = Some(Download {
                            transfer: start.transfer,
                            path: start.path,
                            size: start.size,
                            sent: 0,
                            acked: 0,
                            buffer: Vec::new(),
                        });
                    }
                    sent
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "upload" => {
            if state.upload.is_some() {
                return write_err(stream, id, "busy", watch).await;
            }
            let Some(name) = object.str("name") else {
                return write_err(stream, id, "no name", watch).await;
            };
            let dir = object.str("dir").unwrap_or("");
            let size = match arg_u32(object, "size") {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            let overwrite = object.bool("overwrite").unwrap_or(false);
            match hub.begin_upload(dir, name, size, overwrite) {
                Ok(start) => {
                    let mut body = files_action_body("upload");
                    let mut comma = true;
                    let ok = push_field(&mut body, &mut comma, "transfer")
                        && push_u64(&mut body, u64::from(start.transfer))
                        && push_field(&mut body, &mut comma, "path")
                        && push_string(&mut body, start.target.as_bytes())
                        && push_field(&mut body, &mut comma, "name")
                        && push_string(&mut body, start.name.as_bytes())
                        && push_field(&mut body, &mut comma, "size")
                        && push_u64(&mut body, u64::from(start.total))
                        && push_field(&mut body, &mut comma, "chunk")
                        && push_u64(&mut body, FILE_CHUNK_BYTES as u64)
                        && body.write(b"}");
                    if !ok {
                        hub.cancel_transfer(start.transfer);
                        return false;
                    }
                    let sent = send_files_body(stream, id, watch, &body.0).await;
                    if sent {
                        state.upload = Some(UploadSession {
                            transfer: start.transfer,
                            total: start.total,
                        });
                    } else {
                        hub.cancel_transfer(start.transfer);
                    }
                    sent
                }
                Err(reason) => write_err(stream, id, reason, watch).await,
            }
        }
        "cancel" => {
            let transfer = match arg_u32(object, "transfer") {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            let mut cancelled = false;
            if state
                .upload
                .as_ref()
                .is_some_and(|upload| upload.transfer == transfer)
            {
                hub.cancel_transfer(transfer);
                state.upload = None;
                cancelled = true;
            }
            if state
                .download
                .as_ref()
                .is_some_and(|download| download.transfer == transfer)
            {
                state.download = None;
                cancelled = true;
            }
            if hub.cancel_transfer(transfer) {
                cancelled = true;
            }
            if !cancelled {
                return write_err(stream, id, "no such transfer", watch).await;
            }
            let mut body = files_action_body("cancel");
            let _ = body.write(b",\"transfer\":")
                && push_u64(&mut body, u64::from(transfer))
                && body.write(b"}");
            send_files_body(stream, id, watch, &body.0).await
        }
        "ack" => {
            let transfer = match arg_u32(object, "transfer") {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            let offset = match arg_u32(object, "offset") {
                Ok(value) => value,
                Err(reason) => return write_err(stream, id, reason, watch).await,
            };
            let Some(download) = state
                .download
                .as_mut()
                .filter(|download| download.transfer == transfer)
            else {
                return write_err(stream, id, "no such transfer", watch).await;
            };
            let offset = offset.min(download.size);
            if offset > download.acked {
                download.acked = offset;
            }
            let acknowledged = download.acked;
            let mut body = files_action_body("ack");
            let _ = body.write(b",\"transfer\":")
                && push_u64(&mut body, u64::from(transfer))
                && body.write(b",\"offset\":")
                && push_u64(&mut body, u64::from(acknowledged))
                && body.write(b"}");
            send_files_body(stream, id, watch, &body.0).await
        }
        _ => write_err(stream, id, "no files action", watch).await,
    }
}

fn file_event_body(event: &FileEvent) -> VecSink {
    let mut out = VecSink(Vec::new());
    let mut comma = false;
    let transfer = match event {
        FileEvent::Progress { transfer, .. }
        | FileEvent::Complete { transfer, .. }
        | FileEvent::Error { transfer, .. } => *transfer,
    };
    let mut ok = out.write(b"{\"t\":\"files\",")
        && push_field(&mut out, &mut comma, "transfer")
        && push_u64(&mut out, u64::from(transfer));
    match event {
        FileEvent::Progress { offset, total, .. } => {
            ok = ok
                && push_field(&mut out, &mut comma, "event")
                && push_string(&mut out, b"progress")
                && push_field(&mut out, &mut comma, "offset")
                && push_u64(&mut out, u64::from(*offset))
                && push_field(&mut out, &mut comma, "total")
                && push_u64(&mut out, u64::from(*total));
        }
        FileEvent::Complete { path, size, .. } => {
            ok = ok
                && push_field(&mut out, &mut comma, "event")
                && push_string(&mut out, b"complete")
                && push_field(&mut out, &mut comma, "path")
                && push_string(&mut out, path.as_bytes())
                && push_field(&mut out, &mut comma, "size")
                && push_u64(&mut out, u64::from(*size));
        }
        FileEvent::Error { msg, .. } => {
            ok = ok
                && push_field(&mut out, &mut comma, "event")
                && push_string(&mut out, b"error")
                && push_field(&mut out, &mut comma, "msg")
                && push_string(&mut out, msg.as_bytes());
        }
    }
    let _ = ok && out.write(b"}");
    out
}

async fn send_file_event(
    stream: &mut Stream<'_, '_>,
    watch: &LinkWatch,
    event: &FileEvent,
) -> bool {
    let out = file_event_body(event);
    out.0.last() == Some(&b'}') && send_text(stream, &out.0, watch).await
}

async fn pump_files(
    stream: &mut Stream<'_, '_>,
    watch: &LinkWatch,
    state: &mut FileSession,
) -> bool {
    let events = core::mem::take(&mut state.outbox);
    for event in &events {
        if !send_file_event(stream, watch, event).await {
            return false;
        }
    }
    pump_download(stream, watch, state).await
}

async fn pump_download(
    stream: &mut Stream<'_, '_>,
    watch: &LinkWatch,
    state: &mut FileSession,
) -> bool {
    let Some(hub) = watch.files() else {
        state.download = None;
        return true;
    };
    let mut chunks = 0usize;
    loop {
        if chunks >= 1 {
            return true;
        }
        let Some(download) = state.download.as_mut() else {
            return true;
        };
        if download.sent >= download.size {
            let transfer = download.transfer;
            let size = download.size;
            let path = download.path.clone();
            let mut buffer = alloc::vec![0u8; FRAME_HEAD + FILE_HEADER];
            file_header(
                &mut buffer[FRAME_HEAD..FRAME_HEAD + FILE_HEADER],
                LANE_FILES_OUT,
                FILE_FLAG_FIN,
                transfer,
                size,
                size,
            );
            let Some(wire) = frame_in_place(&mut buffer, 0x02, FILE_HEADER) else {
                hub.cancel_transfer(transfer);
                state.download = None;
                return false;
            };
            match send_framed(stream, wire, Some(watch), true).await {
                Written::Sent => {
                    hub.cancel_transfer(transfer);
                    state.download = None;
                    state.outbox.push(FileEvent::Complete {
                        transfer,
                        path,
                        size,
                    });
                    return true;
                }
                Written::TimedOut => return true,
                Written::Lost => return false,
            }
        }
        if download.sent >= download.acked.saturating_add(FILE_WINDOW_BYTES as u32) {
            return true;
        }
        let transfer = download.transfer;
        let size = download.size;
        let offset = download.sent;
        let want = (size - offset).min(FILE_CHUNK_BYTES as u32) as usize;
        if download.buffer.is_empty() {
            download.buffer = alloc::vec![0u8; FRAME_HEAD + FILE_HEADER + FILE_CHUNK_BYTES];
        }
        let payload_at = FRAME_HEAD + FILE_HEADER;
        let got = match hub.read_at(
            &download.path,
            offset,
            &mut download.buffer[payload_at..payload_at + want],
        ) {
            Ok(0) => {
                hub.cancel_transfer(transfer);
                state.download = None;
                state.outbox.push(FileEvent::Error {
                    transfer,
                    msg: "read failed",
                });
                return true;
            }
            Ok(got) => got,
            Err(reason) => {
                hub.cancel_transfer(transfer);
                state.download = None;
                state.outbox.push(FileEvent::Error {
                    transfer,
                    msg: reason,
                });
                return true;
            }
        };
        file_header(
            &mut download.buffer[FRAME_HEAD..payload_at],
            LANE_FILES_OUT,
            0,
            transfer,
            size,
            offset,
        );
        let Some(wire) = frame_in_place(&mut download.buffer, 0x02, FILE_HEADER + got) else {
            hub.cancel_transfer(transfer);
            state.download = None;
            return false;
        };
        match send_framed(stream, wire, Some(watch), true).await {
            Written::Sent => {
                if let Some(download) = state.download.as_mut() {
                    download.sent = download.sent.saturating_add(got as u32);
                }
                chunks += 1;
            }
            Written::TimedOut => return true,
            Written::Lost => return false,
        }
    }
}

/// Writes the microphone frames the frame loop encoded since the last tick, dropping the
/// oldest when the socket fell more than a ring behind. A board with no mic request never
/// opens the ring, which would otherwise cost its heap on every page server.
async fn relay_voice(
    watch: &LinkWatch,
    voice: &voice::VoiceHub,
    stream: &mut Stream<'_, '_>,
    packet: &mut voice::Packet,
    last: &mut u32,
    out: &mut [u8],
) -> bool {
    if media::wanted() & media::WANT_MIC == 0 {
        return true;
    }
    let started = Instant::now();
    for _ in 0..voice::AUDIO_BURST_FRAMES {
        // A stalled link leaves the rest queued for the next tick instead of dropping audio.
        if started.elapsed() >= AUDIO_BURST_BUDGET {
            break;
        }
        if voice
            .outgoing()
            .take_next(core::slice::from_mut(packet), last)
            == 0
        {
            break;
        }
        let message = packet.message();
        out[FRAME_HEAD..FRAME_HEAD + message.len()].copy_from_slice(message);
        let Some(wire) = frame_in_place(out, 0x02, message.len()) else {
            continue;
        };
        match send_framed_within(stream, wire, AUDIO_WRITE_BUDGET, Some(watch), true).await {
            Written::Sent => {}
            Written::TimedOut => break,
            Written::Lost => {
                log::warn!("[WS] the microphone frame could not be sent");
                return false;
            }
        }
    }
    true
}

/// Streams one saved recording over the control lane, ending with an empty chunk at `total`.
async fn stream_recording(
    stream: &mut Stream<'_, '_>,
    hub: &'static RecordingHub,
    id: u8,
    total: u32,
    scratch: &mut [u8],
    watch: &LinkWatch,
) -> bool {
    let capacity = RECORDING_CHUNK_BYTES.min(scratch.len() - FRAME_HEAD - RECORDING_HEADER);
    let mut offset = 0u32;
    while offset < total {
        let payload_at = FRAME_HEAD + RECORDING_HEADER;
        let got =
            match hub.read_payload(id, offset, &mut scratch[payload_at..payload_at + capacity]) {
                Ok(0) => {
                    log::warn!("[WS] recording {id} ended before {total} B at {offset}");
                    return false;
                }
                Ok(got) => got,
                Err(error) => {
                    log::warn!("[WS] recording {id} read failed at {offset}: {error:?}");
                    return false;
                }
            };
        recording_header(&mut scratch[FRAME_HEAD..payload_at], id, total, offset);
        let Some(wire) = frame_in_place(scratch, 0x02, RECORDING_HEADER + got) else {
            return false;
        };
        if send_framed(stream, wire, Some(watch), true).await != Written::Sent {
            return false;
        }
        offset += got as u32;
    }
    let header_end = FRAME_HEAD + RECORDING_HEADER;
    recording_header(&mut scratch[FRAME_HEAD..header_end], id, total, total);
    let Some(wire) = frame_in_place(scratch, 0x02, RECORDING_HEADER) else {
        return false;
    };
    send_framed(stream, wire, Some(watch), true).await == Written::Sent
}

/// Sends the newest camera picture once per generation; the producer's device budget gate is
/// the only pace, so this path never adds a second wait on top of it.
async fn stream_video(
    watch: &LinkWatch,
    stream: &mut Stream<'_, '_>,
    video_gen: &mut u32,
    frame: &mut [u8],
) -> bool {
    if media::wanted() & media::WANT_VIDEO == 0 {
        return true;
    }
    let generation = media::camera().generation();
    if generation == *video_gen {
        return true;
    }
    *video_gen = generation;
    // A picture a racing publish tore is nobody's to retry, so the lane is released in both
    // arms: leaving it waiting would stop the producer encoding from now on.
    let sent = match media::camera().copy_with_meta(&mut frame[FRAME_HEAD + 5..]) {
        Some((len, geometry)) => {
            let width = (geometry >> 16) as usize;
            let height = (geometry & 0xffff) as usize;
            frame[FRAME_HEAD] = LANE_VIDEO_OUT;
            frame[FRAME_HEAD + 1] = (width >> 8) as u8;
            frame[FRAME_HEAD + 2] = width as u8;
            frame[FRAME_HEAD + 3] = (height >> 8) as u8;
            frame[FRAME_HEAD + 4] = height as u8;
            match frame_in_place(frame, 0x02, 5 + len) {
                Some(wire) => match send_framed(stream, wire, Some(watch), true).await {
                    Written::Sent => true,
                    Written::TimedOut => false,
                    Written::Lost => {
                        log::warn!("[WS] the camera frame could not be sent");
                        false
                    }
                },
                None => false,
            }
        }
        None => true,
    };
    media::camera().delivered();
    sent
}

/// The describe/manifest answer: device identity (`describe` only) and the module manifest.
fn describe_message(
    out: &mut [u8],
    id: Option<i64>,
    context: &RequestFacts<'_>,
    describe: bool,
) -> Option<usize> {
    let mut sink = Bounded::new(out);
    let ok = sink.write(if describe {
        b"{\"t\":\"describe\""
    } else {
        b"{\"t\":\"manifest\""
    }) && push_id(&mut sink, id)
        && (!describe || (sink.write(b",\"device\":") && write_device_json(&mut sink, context)))
        && sink.write(b",\"manifest\":")
        && write_manifest(&mut sink, context.state)
        && sink.write(b"}");
    ok.then(|| sink.written())
}

async fn write_ack(stream: &mut Stream<'_, '_>, id: Option<i64>, watch: &LinkWatch) -> bool {
    let mut out = [0u8; 48];
    let mut sink = Bounded::new(&mut out);
    let ok = sink.write(b"{\"t\":\"ack\"") && push_id(&mut sink, id) && sink.write(b"}");
    let len = sink.written();
    ok && send_text(stream, &out[..len], watch).await
}

/// An ack that carries the speaker counters, for a caller measuring a rate across two reads.
#[allow(clippy::too_many_arguments)]
async fn write_speaker(
    stream: &mut Stream<'_, '_>,
    id: Option<i64>,
    samples: u32,
    dropped: u32,
    flushes: u32,
    pcm_underruns: u32,
    pcm_underrun_ms: u32,
    rejected_batches: u32,
    ms: u32,
    watch: &LinkWatch,
) -> bool {
    let mut out = [0u8; 256];
    let Some(len) = speaker_ack(
        &mut out,
        id,
        samples,
        dropped,
        flushes,
        pcm_underruns,
        pcm_underrun_ms,
        rejected_batches,
        ms,
    ) else {
        return false;
    };
    send_text(stream, &out[..len], watch).await
}

#[allow(clippy::too_many_arguments)]
fn speaker_ack(
    out: &mut [u8],
    id: Option<i64>,
    samples: u32,
    dropped: u32,
    flushes: u32,
    pcm_underruns: u32,
    pcm_underrun_ms: u32,
    rejected_batches: u32,
    ms: u32,
) -> Option<usize> {
    let mut sink = Bounded::new(out);
    let ok = sink.write(b"{\"t\":\"ack\"")
        && push_id(&mut sink, id)
        && sink.write(b",\"samples\":")
        && push_i64(&mut sink, i64::from(samples))
        && sink.write(b",\"dropped\":")
        && push_i64(&mut sink, i64::from(dropped))
        && sink.write(b",\"flushes\":")
        && push_i64(&mut sink, i64::from(flushes))
        && sink.write(b",\"pcm_underruns\":")
        && push_i64(&mut sink, i64::from(pcm_underruns))
        && sink.write(b",\"pcm_underrun_ms\":")
        && push_i64(&mut sink, i64::from(pcm_underrun_ms))
        && sink.write(b",\"rejected_batches\":")
        && push_i64(&mut sink, i64::from(rejected_batches))
        && sink.write(b",\"ms\":")
        && push_i64(&mut sink, i64::from(ms))
        && sink.write(b"}");
    let len = sink.written();
    ok.then_some(len)
}

async fn write_err(
    stream: &mut Stream<'_, '_>,
    id: Option<i64>,
    reason: &str,
    watch: &LinkWatch,
) -> bool {
    let mut out = [0u8; 96];
    let mut sink = Bounded::new(&mut out);
    let ok = sink.write(b"{\"t\":\"err\"")
        && push_id(&mut sink, id)
        && sink.write(b",\"msg\":")
        && write_json_string(&mut sink, reason.as_bytes())
        && sink.write(b"}");
    let len = sink.written();
    ok && send_text(stream, &out[..len], watch).await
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

fn authenticate(bytes: &[u8], key: DeviceKey) -> bool {
    Object::parse(bytes)
        .and_then(|object| object.str("key").map(|text| key.matches(text)))
        .unwrap_or(false)
}

pub(super) async fn handshake(stream: &mut Stream<'_, '_>, key: &str) -> bool {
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

/// What one frame write did: a timeout leaves the session usable, an I/O error does not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Written {
    Sent,
    TimedOut,
    Lost,
}

pub(super) async fn send_text(stream: &mut Stream<'_, '_>, text: &[u8], watch: &LinkWatch) -> bool {
    send_frame(stream, 0x01, text, Some(watch), true).await == Written::Sent
}

async fn send_state(
    stream: &mut Stream<'_, '_>,
    buf: &mut [u8],
    body_len: usize,
    watch: &LinkWatch,
) -> Written {
    let Some(wire) = frame_in_place(buf, 0x01, body_len) else {
        return Written::Lost;
    };
    send_framed(stream, wire, Some(watch), true).await
}

/// One whole message; small payloads are copied beside their header so TLS emits one record.
pub(super) async fn send_frame(
    stream: &mut Stream<'_, '_>,
    opcode: u8,
    payload: &[u8],
    watch: Option<&LinkWatch>,
    message: bool,
) -> Written {
    if payload.len() <= SMALL_FRAME {
        let mut buf = [0u8; FRAME_HEAD + SMALL_FRAME];
        buf[FRAME_HEAD..FRAME_HEAD + payload.len()].copy_from_slice(payload);
        if let Some(wire) = frame_in_place(&mut buf, opcode, payload.len()) {
            return send_framed(stream, wire, watch, message).await;
        }
    }
    send_split_parts(stream, opcode, &[], payload, watch, message).await
}

/// One whole message whose bytes are a small stack prefix followed by a separately owned body,
/// so a channel with an application header never copies the body into a second allocation.
#[cfg(feature = "remote")]
pub(super) async fn send_frame_parts(
    stream: &mut Stream<'_, '_>,
    opcode: u8,
    prefix: &[u8],
    body: &[u8],
    watch: Option<&LinkWatch>,
    message: bool,
) -> Written {
    let total = prefix.len() + body.len();
    if total <= SMALL_FRAME {
        let mut buf = [0u8; FRAME_HEAD + SMALL_FRAME];
        buf[FRAME_HEAD..FRAME_HEAD + prefix.len()].copy_from_slice(prefix);
        buf[FRAME_HEAD + prefix.len()..FRAME_HEAD + total].copy_from_slice(body);
        if let Some(wire) = frame_in_place(&mut buf, opcode, total) {
            return send_framed(stream, wire, watch, message).await;
        }
    }
    send_split_parts(stream, opcode, prefix, body, watch, message).await
}

async fn send_framed(
    stream: &mut Stream<'_, '_>,
    wire: &[u8],
    watch: Option<&LinkWatch>,
    message: bool,
) -> Written {
    send_framed_within(stream, wire, WRITE_BUDGET, watch, message).await
}

pub(super) async fn send_framed_within(
    stream: &mut Stream<'_, '_>,
    wire: &[u8],
    budget: Duration,
    watch: Option<&LinkWatch>,
    message: bool,
) -> Written {
    match with_timeout(budget, write_all(stream, wire)).await {
        Ok(Ok(())) => {
            if let Some(watch) = watch {
                watch.note_ws_tx(wire.len(), message);
            }
            Written::Sent
        }
        Ok(Err(())) => Written::Lost,
        Err(_) => {
            log::warn!("[WS] a frame did not drain within {budget:?}");
            Written::TimedOut
        }
    }
}

/// Only an oversized control frame or a body with a prefix takes more than one write; small
/// prefixes ride in the stack header buffer beside the websocket head.
async fn send_split_parts(
    stream: &mut Stream<'_, '_>,
    opcode: u8,
    prefix: &[u8],
    body: &[u8],
    watch: Option<&LinkWatch>,
    message: bool,
) -> Written {
    const STACK_PREFIX: usize = 32;
    let total = prefix.len() + body.len();
    let mut head = [0u8; 10 + STACK_PREFIX];
    head[0] = 0x80 | opcode;
    let mut used = if total < 126 {
        head[1] = total as u8;
        2
    } else if total <= usize::from(u16::MAX) {
        head[1] = 126;
        head[2..4].copy_from_slice(&(total as u16).to_be_bytes());
        4
    } else {
        head[1] = 127;
        head[2..10].copy_from_slice(&(total as u64).to_be_bytes());
        10
    };
    let inline = prefix.len().min(STACK_PREFIX);
    head[used..used + inline].copy_from_slice(&prefix[..inline]);
    used += inline;
    let extra = &prefix[inline..];
    match with_timeout(WRITE_BUDGET, async {
        write_all(stream, &head[..used]).await?;
        if !extra.is_empty() {
            write_all(stream, extra).await?;
        }
        write_all(stream, body).await
    })
    .await
    {
        Ok(Ok(())) => {
            if let Some(watch) = watch {
                watch.note_ws_tx(used + extra.len() + body.len(), message);
            }
            Written::Sent
        }
        Ok(Err(())) => Written::Lost,
        Err(_) => {
            log::warn!("[WS] a frame did not drain within {WRITE_BUDGET:?}");
            Written::TimedOut
        }
    }
}

/// A socket write may take fewer bytes than it was handed; the frame parser on the other end
/// has no way to know, so a short write would desynchronise the stream.
pub(super) async fn write_all(stream: &mut Stream<'_, '_>, mut bytes: &[u8]) -> Result<(), ()> {
    while !bytes.is_empty() {
        match stream.write(bytes).await {
            Ok(0) | Err(()) => return Err(()),
            Ok(n) => bytes = &bytes[n..],
        }
    }
    Ok(())
}

pub(super) async fn close(
    stream: &mut Stream<'_, '_>,
    code: u16,
    watch: Option<&LinkWatch>,
) -> Written {
    send_frame(stream, 0x08, &code.to_be_bytes(), watch, false).await
}

pub(super) async fn write_http(
    stream: &mut Stream<'_, '_>,
    response: Response<'_>,
) -> Result<(), ()> {
    let mut head = [0u8; 256];
    let len = response.write_head(&mut head, true).ok_or(())?;
    write_all(stream, &head[..len]).await?;
    write_all(stream, response.body()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::web::WebConfig;

    #[test]
    fn the_speaker_query_carries_samples_dropped_and_flushes() {
        let mut out = [0u8; 256];
        let len = speaker_ack(&mut out, Some(9001), 32_000, 2, 3, 4, 500, 6, 4_500).expect("fits");
        assert_eq!(
            &out[..len],
            br#"{"t":"ack","id":9001,"samples":32000,"dropped":2,"flushes":3,"pcm_underruns":4,"pcm_underrun_ms":500,"rejected_batches":6,"ms":4500}"#
        );
        assert!(
            speaker_ack(
                &mut [0u8; 8],
                None,
                u32::MAX,
                u32::MAX,
                u32::MAX,
                0,
                0,
                0,
                0
            )
            .is_none()
        );
    }

    fn facts<'a>(state: Option<&'a WebState>) -> RequestFacts<'a> {
        RequestFacts {
            setup: false,
            key: DeviceKey::literal(b"ABCD1234"),
            name: b"vanling-1fc2",
            mac: [0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef],
            device: DeviceFacts {
                chip: "ESP32-S3",
                firmware: env!("CARGO_PKG_VERSION"),
                heap_total: 512 * 1024,
            },
            state,
            scan: None,
            scan_generation: 0,
            heap_free: 12_345,
            cert: None,
            web: WebConfig::DEFAULT,
            tls: cfg!(feature = "tls"),
        }
    }

    #[test]
    fn describe_carries_identity_and_the_manifest_and_manifest_alone_does_not() {
        let mut out = [0u8; MANIFEST_MSG_BYTES];
        let ctx = facts(None);
        let len = describe_message(&mut out, Some(7), &ctx, true).expect("describe fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert!(
            text.starts_with(r#"{"t":"describe","id":7,"device":{"name":"vanling-1fc2""#),
            "{text}"
        );
        assert!(text.contains(r#""mac":"02:1F:88:AB:CD:EF""#), "{text}");
        assert!(
            text.contains(r#""manifest":{"api":"/api/v1/manifest","version":1,"modules":["#),
            "{text}"
        );

        let len = describe_message(&mut out, Some(7), &ctx, false).expect("manifest fits");
        let text = core::str::from_utf8(&out[..len]).expect("ascii");
        assert!(
            text.starts_with(r#"{"t":"manifest","id":7,"manifest":{"api":"/api/v1/manifest""#),
            "{text}"
        );
        assert!(!text.contains(r#""device":"#), "{text}");
    }

    #[test]
    fn describe_reports_a_short_buffer_instead_of_truncating() {
        let ctx = facts(None);
        assert!(describe_message(&mut [0u8; 32], Some(1), &ctx, true).is_none());
        assert!(describe_message(&mut [0u8; 32], Some(1), &ctx, false).is_none());
        assert!(describe_message(&mut [0u8; MANIFEST_MSG_BYTES], None, &ctx, true).is_some());
    }

    #[test]
    fn a_volume_only_media_message_does_not_touch_the_microphone() {
        let parsed = Object::parse(br#"{"t":"media","volume":70}"#).expect("json");
        assert_eq!(control_media(&parsed), (None, Some(70)));
        let clamped = Object::parse(br#"{"t":"media","volume":140}"#).expect("json");
        assert_eq!(control_media(&clamped), (None, Some(100)));
        let audio = Object::parse(br#"{"t":"media","audio":false}"#).expect("json");
        assert_eq!(control_media(&audio), (Some(false), None));
    }

    #[test]
    fn a_media_message_selects_each_direction_tier_independently() {
        let parsed =
            Object::parse(br#"{"t":"media","videoTier":"high","remoteTier":"low"}"#).expect("json");
        assert_eq!(
            video_tiers(&parsed),
            (
                Some(media::ResourceTier::High),
                Some(media::ResourceTier::Low),
            )
        );
        let one = Object::parse(br#"{"t":"media","remoteTier":"unlimited"}"#).expect("json");
        assert_eq!(
            video_tiers(&one),
            (None, Some(media::ResourceTier::Unlimited))
        );
        let unknown = Object::parse(br#"{"t":"media","videoTier":"fast"}"#).expect("json");
        assert_eq!(video_tiers(&unknown), (None, None));
    }

    #[test]
    fn a_recording_chunk_header_fits_in_one_wire_frame() {
        let mut buf = [0u8; FRAME_HEAD + RECORDING_HEADER + 3];
        let at = FRAME_HEAD + RECORDING_HEADER;
        recording_header(&mut buf[FRAME_HEAD..at], 7, 3, 0);
        buf[at..].copy_from_slice(&[0xaa, 0xbb, 0xcc]);
        let wire = frame_in_place(&mut buf, 0x02, RECORDING_HEADER + 3).expect("frame");
        assert_eq!(wire[0], 0x82);
        assert_eq!(wire[1], 14);
        assert_eq!(&wire[2..5], &[0x16, 1, 7]);
    }

    #[test]
    fn an_open_text_request_parses_a_bounded_path_into_a_media_intent() {
        let object = Object::parse(br#"{"action":"openText","path":"notes/readme.txt"}"#).unwrap();
        let (path, intent) = open_text_request(&object).expect("valid open text");
        assert_eq!(path.as_str(), "notes/readme.txt");
        assert_eq!(intent, BusinessIntent::Media(MediaIntent::OpenText(path)));
        let missing = Object::parse(br#"{"action":"openText"}"#).unwrap();
        assert_eq!(open_text_request(&missing), Err("no path"));
        let too_long = alloc::format!(
            "{{\"action\":\"openText\",\"path\":\"{}\"}}",
            "a".repeat(129)
        );
        let object = Object::parse(too_long.as_bytes()).unwrap();
        assert_eq!(open_text_request(&object), Err("invalid path"));
    }

    #[test]
    fn a_play_media_request_accepts_music_and_video_and_rejects_other_files() {
        let object = Object::parse(br#"{"action":"playMedia","path":"music/track.opus"}"#).unwrap();
        let (path, intent) = play_media_request(&object).expect("valid track");
        assert_eq!(path.as_str(), "music/track.opus");
        assert_eq!(intent, BusinessIntent::Media(MediaIntent::PlayMusic(path)));
        let object = Object::parse(br#"{"action":"playMedia","path":"clips/CLIP.MJPG"}"#).unwrap();
        let (path, intent) = play_media_request(&object).expect("valid clip");
        assert_eq!(path.as_str(), "clips/CLIP.MJPG");
        assert_eq!(intent, BusinessIntent::Media(MediaIntent::PlayVideo(path)));
        for bad in [
            br#"{"action":"playMedia","path":"notes/readme.txt"}"#.as_slice(),
            br#"{"action":"playMedia","path":"clip.mp4"}"#.as_slice(),
            br#"{"action":"playMedia","path":"../x.mp3"}"#.as_slice(),
            br#"{"action":"playMedia"}"#.as_slice(),
        ] {
            let object = Object::parse(bad).unwrap();
            assert!(play_media_request(&object).is_err());
        }
    }

    #[test]
    fn a_file_listing_body_carries_entries_pagination_and_space() {
        use iot_core::drivers::storage::{FileTime, StorageSpace};
        let listing = FileListing {
            entries: alloc::vec![
                FileInfo {
                    name: "dir".into(),
                    path: "dir".into(),
                    is_dir: true,
                    size: 0,
                    modified: Some(FileTime {
                        year: 2026,
                        month: 1,
                        day: 2,
                        hour: 3,
                        minute: 4,
                        second: 5,
                    }),
                },
                FileInfo {
                    name: "a\"b.txt".into(),
                    path: "a\"b.txt".into(),
                    is_dir: false,
                    size: 42,
                    modified: None,
                },
            ],
            next: Some(2),
            total: 5,
            space: Some(StorageSpace {
                total_bytes: 1_000,
                free_bytes: Some(400),
            }),
        };
        let body = list_body("sub", &listing);
        let text = core::str::from_utf8(&body.0).expect("utf8");
        assert_eq!(
            text,
            r#"{"action":"list","path":"sub","entries":[{"name":"dir","path":"dir","dir":true,"size":0,"modified":"2026-01-02 03:04:05"},{"name":"a\"b.txt","path":"a\"b.txt","dir":false,"size":42}],"total":5,"next":2,"space":{"total":1000,"free":400}}"#
        );
        let unknown = list_body(
            "",
            &FileListing {
                entries: alloc::vec::Vec::new(),
                next: None,
                total: 0,
                space: Some(StorageSpace {
                    total_bytes: 10,
                    free_bytes: None,
                }),
            },
        );
        assert_eq!(
            core::str::from_utf8(&unknown.0).expect("utf8"),
            r#"{"action":"list","path":"","entries":[],"total":0,"space":{"total":10,"free":null}}"#
        );
        let stat = stat_body(&listing.entries[0]);
        assert_eq!(
            core::str::from_utf8(&stat.0).expect("utf8"),
            r#"{"action":"stat","entry":{"name":"dir","path":"dir","dir":true,"size":0,"modified":"2026-01-02 03:04:05"}}"#
        );
    }

    #[test]
    fn file_events_carry_transfer_progress_completion_and_errors() {
        let progress = file_event_body(&FileEvent::Progress {
            transfer: 3,
            offset: 2048,
            total: 4096,
        });
        assert_eq!(
            core::str::from_utf8(&progress.0).expect("utf8"),
            r#"{"t":"files","transfer":3,"event":"progress","offset":2048,"total":4096}"#
        );
        let complete = file_event_body(&FileEvent::Complete {
            transfer: 3,
            path: "a/b.bin".into(),
            size: 4096,
        });
        assert_eq!(
            core::str::from_utf8(&complete.0).expect("utf8"),
            r#"{"t":"files","transfer":3,"event":"complete","path":"a/b.bin","size":4096}"#
        );
        let error = file_event_body(&FileEvent::Error {
            transfer: 3,
            msg: "no space",
        });
        assert_eq!(
            core::str::from_utf8(&error.0).expect("utf8"),
            r#"{"t":"files","transfer":3,"event":"error","msg":"no space"}"#
        );
    }

    #[test]
    fn the_pause_diff_carries_the_server_countdown() {
        let previous = WebState {
            serving: true,
            ..WebState::default()
        };
        let paused = WebState {
            serving: false,
            resume_secs: 42,
            ..WebState::default()
        };
        let mut buf = [0u8; SCRATCH_BYTES];
        let len = encode_state(&paused, Some(previous), FIELD_ALL, &mut buf[FRAME_HEAD..])
            .expect("state diff fits");
        let text = core::str::from_utf8(&buf[FRAME_HEAD..FRAME_HEAD + len]).expect("ascii");
        assert!(
            text.starts_with(r#"{"t":"diff","d":{"server":{"serving":false,"resumeIn":42"#),
            "{text}"
        );
    }
}
