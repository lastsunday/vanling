//! The three independent remote-screen WebSocket channels: `/ws/mirror`, `/ws/semantic`
//! and `/ws/scene`. Each authenticates the device key in its first `hello`, exchanges
//! 24-byte-header binary frames through its own hub view, and drops stale generations.

use alloc::vec;

use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer};
use iot_core::remote::{FrameKind, Generations, Header};
use iot_core::web::json::Object;
use iot_core::web::{Request, Response, Status};

use super::LinkWatch;
use super::tls::Stream;
use super::ws::{self, Written};
use crate::runtime::feature::remote::hub::{self, Form};
use crate::runtime::feature::remote::wire::{
    self, ErrorCode, PointerInput, PointerPhase, SemanticError,
};
use crate::web::ws::{Event, next_frame};

const REMOTE_RX_BYTES: usize = 2_048;
const AUTH_WINDOW: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(25);
const ACK_TIMEOUT: Duration = Duration::from_millis(1_000);

/// Serves one remote channel after a successful key hello; always drops its view.
pub(super) async fn serve(
    stream: &mut Stream<'_, '_>,
    request: &Request<'_>,
    watch: &LinkWatch,
    form: Form,
) -> bool {
    let Some(key) = request.header("sec-websocket-key") else {
        let _ = ws::write_http(stream, Response::text(Status::BadRequest, "no key")).await;
        return true;
    };
    if !ws::handshake(stream, key).await {
        return true;
    }
    let mut _session = None;
    let mut rx = vec![0u8; REMOTE_RX_BYTES];
    let mut rx_len = 0usize;
    let mut view: Option<u32> = None;
    let mut screen_id = 0u8;
    let mut inflight: Option<(u16, Instant)> = None;
    let deadline = Instant::now() + AUTH_WINDOW;

    'serve: loop {
        if !watch.serving() {
            if view.is_some() {
                let _ = ws::close(stream, 1001, Some(watch)).await;
            }
            break;
        }
        let mut closed = false;
        while let Some(parsed) = next_frame(&mut rx[..rx_len]) {
            let (used, payload, event) = match parsed {
                Ok(parsed) => parsed,
                Err(code) => {
                    let _ = ws::close(stream, code, Some(watch)).await;
                    closed = true;
                    break;
                }
            };
            watch.note_ws_rx(used, matches!(event, Event::Text | Event::Binary));
            match event {
                Event::Close => {
                    let _ = ws::close(stream, 1000, Some(watch)).await;
                    closed = true;
                    break;
                }
                Event::Ping => {
                    if ws::send_frame(stream, 0x0a, &rx[payload], Some(watch), false).await
                        != Written::Sent
                    {
                        closed = true;
                        break;
                    }
                }
                Event::Pong | Event::Ignore => {}
                Event::Text => {
                    let text = &rx[payload];
                    if view.is_none() {
                        let Ok(text) = core::str::from_utf8(text) else {
                            let _ = error(stream, watch, ErrorCode::BadRequest, None).await;
                            closed = true;
                            break;
                        };
                        match wire::parse_hello(text) {
                            Ok(hello) => {
                                if !watch.key().matches(&hello.key) {
                                    let _ =
                                        error(stream, watch, ErrorCode::Unauthorized, None).await;
                                    closed = true;
                                    break;
                                }
                                let Some(current) = hub::current_generations(hello.screen_id)
                                else {
                                    let _ =
                                        error(stream, watch, ErrorCode::Unsupported, None).await;
                                    closed = true;
                                    break;
                                };
                                match hub::attach(
                                    form,
                                    hello.screen_id,
                                    current,
                                    hello.capabilities,
                                ) {
                                    Some((attached, generations, caps)) => {
                                        _session = Some(watch.ws_session());
                                        view = Some(attached);
                                        screen_id = hello.screen_id;
                                        let ready = wire::encode_ready(&wire::Ready {
                                            screen_id: hello.screen_id,
                                            generations,
                                            capabilities: caps,
                                            session: attached,
                                        });
                                        if !ws::send_text(stream, ready.as_bytes(), watch).await {
                                            closed = true;
                                            break;
                                        }
                                    }
                                    None => {
                                        let _ = error(
                                            stream,
                                            watch,
                                            ErrorCode::Unsupported,
                                            Some(current),
                                        )
                                        .await;
                                        closed = true;
                                        break;
                                    }
                                }
                            }
                            Err(code) => {
                                let _ = error(stream, watch, code, None).await;
                                closed = true;
                                break;
                            }
                        }
                    } else if let Some(active) = view {
                        let Ok(text) = core::str::from_utf8(text) else {
                            let _ = error(stream, watch, ErrorCode::BadRequest, None).await;
                            closed = true;
                            break;
                        };
                        if !handle_text(stream, watch, active, text, &mut inflight).await {
                            closed = true;
                            break;
                        }
                        if hub::view_detached(active) {
                            let _ = ws::close(stream, 1000, Some(watch)).await;
                            closed = true;
                            break;
                        }
                    }
                }
                Event::Binary => {
                    if let Some(active) = view {
                        let alive = handle_binary(stream, watch, active, &rx[payload]).await;
                        if !alive {
                            closed = true;
                        }
                    }
                }
            }
            rx.copy_within(used..rx_len, 0);
            rx_len -= used;
            if closed {
                break;
            }
        }
        if closed {
            break;
        }
        if rx_len == rx.len() {
            let _ = ws::close(stream, 1009, Some(watch)).await;
            break;
        }
        if let Some(active) = view {
            if hub::view_detached(active) {
                let topology_gen = hub::current_generations(screen_id)
                    .map(|g| g.topology_gen)
                    .unwrap_or(0);
                let detach = wire::encode_detach(screen_id, topology_gen, "removed");
                let _ = ws::send_text(stream, detach.as_bytes(), watch).await;
                break;
            }
            if let Some(out) = hub::take_outgoing(active) {
                let header = wire::binary_header(out.kind, out.seq, out.generations);
                let bytes = header.encode_frame(&out.payload);
                match ws::send_frame(stream, 0x02, &bytes, Some(watch), true).await {
                    Written::Sent | Written::TimedOut => {
                        inflight = Some((out.seq, Instant::now()));
                        continue 'serve;
                    }
                    Written::Lost => break,
                }
            }
            if let Some((_, at)) = inflight
                && at.elapsed() >= ACK_TIMEOUT
            {
                inflight = None;
                hub::timeout(active);
            }
        }
        let wait = if view.is_some() {
            TICK
        } else {
            deadline.saturating_duration_since(Instant::now())
        };
        if wait.as_ticks() == 0 {
            let _ = ws::close(stream, 1008, Some(watch)).await;
            break;
        }
        match select(stream.read(&mut rx[rx_len..]), Timer::after(wait)).await {
            Either::First(Ok(0)) | Either::First(Err(())) => break,
            Either::First(Ok(n)) => rx_len += n,
            Either::Second(()) => {
                if view.is_none() {
                    let _ = ws::close(stream, 1008, Some(watch)).await;
                    break;
                }
            }
        }
    }
    if let Some(active) = view {
        let _ = hub::detach(active);
    }
    true
}

async fn error(
    stream: &mut Stream<'_, '_>,
    watch: &LinkWatch,
    code: ErrorCode,
    generations: Option<Generations>,
) -> bool {
    let text = wire::encode_error(code, generations.unwrap_or_default());
    ws::send_text(stream, text.as_bytes(), watch).await
}

async fn handle_text(
    stream: &mut Stream<'_, '_>,
    watch: &LinkWatch,
    view: u32,
    text: &str,
    inflight: &mut Option<(u16, Instant)>,
) -> bool {
    let Some(object) = Object::parse(text.as_bytes()) else {
        return error(stream, watch, ErrorCode::BadRequest, None).await;
    };
    let Some(kind) = object.str("t") else {
        return error(stream, watch, ErrorCode::BadRequest, None).await;
    };
    match kind {
        "ack" => {
            let Ok((seq, _)) = wire::parse_ack(text) else {
                return error(stream, watch, ErrorCode::BadRequest, None).await;
            };
            if hub::ack(view, seq) || inflight.is_some_and(|(sent, _)| sent == seq) {
                *inflight = None;
            }
            true
        }
        "pointer" => {
            let Some(generations) = parse_generations(&object) else {
                return error(stream, watch, ErrorCode::BadRequest, None).await;
            };
            let Some(input) = parse_pointer(&object) else {
                return error(stream, watch, ErrorCode::BadRequest, Some(generations)).await;
            };
            match hub::pointer(view, generations, input) {
                Ok(()) => true,
                Err(err) => error(stream, watch, semantic_code(err), Some(generations)).await,
            }
        }
        "focus" => {
            let Some(generations) = parse_generations(&object) else {
                return error(stream, watch, ErrorCode::BadRequest, None).await;
            };
            let Some(tag) = object.int("tag").and_then(|raw| u16::try_from(raw).ok()) else {
                return error(stream, watch, ErrorCode::BadRequest, Some(generations)).await;
            };
            match hub::set_focus(view, generations, tag) {
                Ok(()) => true,
                Err(err) => error(stream, watch, semantic_code(err), Some(generations)).await,
            }
        }
        "ime" => {
            let Some(generations) = parse_generations(&object) else {
                return error(stream, watch, ErrorCode::BadRequest, None).await;
            };
            let Some(bytes) = object.str("text") else {
                return error(stream, watch, ErrorCode::BadRequest, Some(generations)).await;
            };
            match hub::ime(view, generations, bytes.as_bytes()) {
                Ok(()) => true,
                Err(err) => error(stream, watch, semantic_code(err), Some(generations)).await,
            }
        }
        "detach" => {
            let _ = hub::detach(view);
            true
        }
        "caps" => {
            let Some(caps) = object.int("caps").and_then(|raw| u32::try_from(raw).ok()) else {
                return error(stream, watch, ErrorCode::BadRequest, None).await;
            };
            if hub::renegotiate(view, caps) {
                true
            } else {
                error(stream, watch, ErrorCode::Unsupported, None).await
            }
        }
        _ => error(stream, watch, ErrorCode::BadRequest, None).await,
    }
}

async fn handle_binary(
    stream: &mut Stream<'_, '_>,
    watch: &LinkWatch,
    view: u32,
    bytes: &[u8],
) -> bool {
    let Some(header) = Header::decode(bytes) else {
        return error(stream, watch, ErrorCode::BadRequest, None).await;
    };
    let payload = &bytes[iot_core::remote::HEADER_BYTES..];
    match header.kind {
        FrameKind::Capability => {
            if payload.len() != 4 {
                return error(
                    stream,
                    watch,
                    ErrorCode::BadRequest,
                    Some(header.generations),
                )
                .await;
            }
            if !hub::accepts_generations(view, header.generations) {
                return error(stream, watch, ErrorCode::Stale, Some(header.generations)).await;
            }
            let caps = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
            if hub::renegotiate(view, caps) {
                true
            } else {
                error(
                    stream,
                    watch,
                    ErrorCode::Unsupported,
                    Some(header.generations),
                )
                .await
            }
        }
        FrameKind::Input => {
            // [id u8][seq u32 LE][x i16 LE][y i16 LE][phase u8]
            if payload.len() < 10 {
                return error(
                    stream,
                    watch,
                    ErrorCode::BadRequest,
                    Some(header.generations),
                )
                .await;
            }
            let id = payload[0];
            let seq = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
            let x = i16::from_le_bytes([payload[5], payload[6]]);
            let y = i16::from_le_bytes([payload[7], payload[8]]);
            let phase = match payload[9] {
                0 => PointerPhase::Down,
                1 => PointerPhase::Move,
                2 => PointerPhase::Up,
                3 => PointerPhase::Cancel,
                _ => {
                    return error(
                        stream,
                        watch,
                        ErrorCode::BadRequest,
                        Some(header.generations),
                    )
                    .await;
                }
            };
            let input = PointerInput {
                id,
                seq,
                x,
                y,
                phase,
            };
            match hub::pointer(view, header.generations, input) {
                Ok(()) => true,
                Err(err) => {
                    error(stream, watch, semantic_code(err), Some(header.generations)).await
                }
            }
        }
        _ => true,
    }
}

fn parse_generations(object: &Object) -> Option<Generations> {
    let read = |name: &str| -> Option<u64> { u64::try_from(object.int(name)?).ok() };
    Some(Generations::new(
        u8::try_from(read("screen_id")?).ok()?,
        u32::try_from(read("topology_gen")?).ok()?,
        u32::try_from(read("viewport_gen")?).ok()?,
        u32::try_from(read("layout_gen")?).ok()?,
        u32::try_from(read("state_epoch")?).ok()?,
    ))
}

fn parse_pointer(object: &Object) -> Option<PointerInput> {
    let id = u8::try_from(object.int("id")?).ok()?;
    let seq = u32::try_from(object.int("seq")?).ok()?;
    let x = i16::try_from(object.int("x")?).ok()?;
    let y = i16::try_from(object.int("y")?).ok()?;
    let phase = match object.str("phase")? {
        "down" => PointerPhase::Down,
        "move" => PointerPhase::Move,
        "up" => PointerPhase::Up,
        "cancel" => PointerPhase::Cancel,
        _ => return None,
    };
    Some(PointerInput {
        id,
        seq,
        x,
        y,
        phase,
    })
}

fn semantic_code(error: SemanticError) -> ErrorCode {
    match error {
        SemanticError::Stale => ErrorCode::Stale,
        SemanticError::BadRequest => ErrorCode::BadRequest,
        SemanticError::Unauthorized => ErrorCode::Unauthorized,
        SemanticError::Detached => ErrorCode::Detached,
    }
}
