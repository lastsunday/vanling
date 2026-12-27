//! Host-runnable simulations over the real topology, hub, codecs and demo pages.
//! They exercise the remote forms together without hardware or timers, and the measurements
//! test prints the host-side byte/time table used by the implementation record.

/// Runs every scripted host simulation behind the `host-smoke` binary.
pub fn run_host_simulations() {
    scene_host_simulation_covers_snapshot_chunks_resources_resize_and_delta_script();
    mirror_host_simulation_covers_damage_ack_timeout_latest_wins_and_failures_script();
    semantic_host_simulation_covers_focus_ime_hit_resize_reconnect_and_preemption_script();
    topology_simulation_detaches_removed_screens_without_disturbing_others_script();
}

use alloc::vec;
use alloc::vec::Vec;

use iot_core::drivers::capture;
use iot_core::drivers::input::remote::RemoteArbiter;
use iot_core::drivers::input::{
    ButtonEvent, ButtonInfo, ButtonRecognizer, InputEvent as TouchInput, MAX_TOUCH_POINTS,
    TouchEvent, TouchPoint, TouchStatus,
};
#[cfg(test)]
use iot_core::drivers::media;
use iot_core::drivers::surface::{DamageRect, FrameDamage};
use iot_core::remote::{FrameKind, Generations, HEADER_BYTES, Header};
use iot_core::ui::{ScreenRect, SemanticRole, Topology};

use super::hub::{Hub, MAX_OUTBOX};
use super::mirror::{self, MirrorFrame, MirrorKind};
use super::scene;
use super::wire::{
    ButtonInput, ButtonPhase, CAP_JPEG, CAP_RAW565, CAP_SCENE, CAP_SEMANTIC, InputEvent,
    PointerInput, PointerPhase, SemanticError,
};
use super::{ScenePixels, semantic};

#[cfg(test)]
fn ui_frame(width: usize, height: usize, seed: u8) -> Vec<u8> {
    let mut out = vec![0u8; width * height * 2];
    for y in 0..height {
        for x in 0..width {
            let mut color = iot_core::light::Rgb(
                (14 + x * 26 / width) as u8,
                (18 + y * 24 / height) as u8,
                (34 + (x + y) * 20 / (width + height)) as u8,
            );
            let accent = seed.wrapping_mul(31);
            // Top bar with an accent pill.
            if y >= 10 && y < 34 && x >= 12 && x < width - 12 {
                color = iot_core::light::Rgb(34, 46, 68);
                if x >= 24 && x < 140 && y >= 16 && y < 28 {
                    color = iot_core::light::Rgb(70 + accent, 132, 196);
                }
            }
            // Two cards with header stripes and text-like rows.
            let card = |cx0: usize, cy0: usize, cx1: usize, cy1: usize| {
                x >= cx0 && x < cx1 && y >= cy0 && y < cy1
            };
            if card(16, 48, 152, 196) || card(168, 48, width - 16, 196) {
                color = iot_core::light::Rgb(28, 38, 56);
                let row = y - 48;
                if row < 26 && x >= 24 && x < 144 && (x < 144 || true) {
                    color = iot_core::light::Rgb(42, 56, 80);
                }
                if row >= 40 && (row / 12) % 2 == 0 && x > 26 && x < 140 && (x / 7) % 5 != 0 {
                    color = iot_core::light::Rgb(172, 186, 206);
                }
                if x >= 168
                    && row >= 40
                    && (row / 12) % 2 == 0
                    && x < width - 28
                    && (x / 9) % 4 != 0
                {
                    color = iot_core::light::Rgb(148, 166, 190);
                }
            }
            // Bottom action row with a primary button.
            if y >= 208 && y < 232 && x >= 16 && x < width - 16 {
                color = iot_core::light::Rgb(36, 48, 68);
                if x >= width - 108 && x < width - 24 {
                    color = iot_core::light::Rgb(88, 176, 132);
                }
            }
            let value = iot_core::light::rgb565(color);
            let at = (y * width + x) * 2;
            out[at..at + 2].copy_from_slice(&value.to_be_bytes());
        }
    }
    out
}

fn captured<'a>(
    screen_id: u8,
    pixels: &'a [u8],
    width: usize,
    height: usize,
    damage: FrameDamage,
) -> iot_core::drivers::capture::CapturedFrame<'a> {
    iot_core::drivers::capture::CapturedFrame {
        screen_id,
        frame: pixels,
        width,
        height,
        damage,
        at_ms: 10,
    }
}

fn screen_gens(hub: &Hub, screen: u8) -> Generations {
    hub.current_generations(screen).expect("known screen")
}

fn virtual_topology(sizes: &[(u16, u16)]) -> (Topology, Vec<u8>) {
    let mut topology = Topology::new();
    let mut ids = Vec::new();
    let mut x = 400i16;
    for &(width, height) in sizes {
        let id = topology
            .add_virtual(width, height, ScreenRect::new(x, 0, width, height))
            .expect("virtual screen room");
        ids.push(id);
        x = x.saturating_add(400);
    }
    (topology, ids)
}

fn pattern(width: usize, height: usize, seed: u8) -> Vec<u8> {
    let mut out = vec![0u8; width * height * 2];
    for (index, chunk) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let x = (index % width) as u32;
        let y = (index / width) as u32;
        let value = ((x * 17 + y * 31 + u32::from(seed) * 53) & 0xffff) as u16;
        chunk.copy_from_slice(&value.to_be_bytes());
    }
    out
}

/// Wire header roundtrip for a hub frame, as transport sends it.
fn wire_roundtrip(frame: &super::hub::Outgoing) -> Header {
    let header = Header::new(frame.kind, frame.seq, frame.generations);
    let bytes = header.encode_frame(&frame.payload);
    let decoded = Header::decode(&bytes).expect("header decodes");
    assert_eq!(&bytes[HEADER_BYTES..], &frame.payload[..]);
    decoded
}

fn drain_outgoing(hub: &mut Hub, view: u32) -> Vec<super::hub::Outgoing> {
    let mut frames = Vec::new();
    while let Some(frame) = hub.take_outgoing(view) {
        assert!(hub.ack(view, frame.seq), "frame {frame:?} can be acked");
        frames.push(frame);
    }
    frames
}

fn assemble_snapshot_chunks(frames: &[super::hub::Outgoing], kind: FrameKind) -> Option<Vec<u8>> {
    let mut count = None;
    let mut parts: Vec<Option<&[u8]>> = Vec::new();
    for frame in frames.iter().filter(|frame| frame.kind == kind) {
        let payload = frame.payload.as_slice();
        assert!(payload.len() >= scene::SNAPSHOT_CHUNK_HEADER_BYTES);
        let index = u16::from_le_bytes([payload[0], payload[1]]) as usize;
        let total = u16::from_le_bytes([payload[2], payload[3]]) as usize;
        assert!(total > 0);
        assert!(count.replace(total).is_none_or(|seen| seen == total));
        if parts.len() < total {
            parts.resize(total, None);
        }
        parts[index] = Some(&payload[scene::SNAPSHOT_CHUNK_HEADER_BYTES..]);
    }
    let count = count?;
    let mut bytes = Vec::new();
    for part in parts.into_iter().take(count) {
        bytes.extend_from_slice(part?);
    }
    Some(bytes)
}

fn scene_host_simulation_covers_snapshot_chunks_resources_resize_and_delta_script() {
    let (topology, ids) = virtual_topology(&[(160, 120)]);
    let screen = ids[0];
    let mut hub = Hub::new();
    hub.sync_topology(topology);
    let current = screen_gens(&hub, screen);
    assert_eq!(
        hub.attach(super::hub::Form::Scene, screen, current, 0),
        Err(super::hub::AttachError::Capability)
    );
    let (view, _, negotiated) = hub
        .attach(super::hub::Form::Scene, screen, current, CAP_SCENE)
        .expect("scene view");
    assert_eq!(negotiated, CAP_SCENE);

    #[cfg(feature = "projection")]
    {
        use crate::shared::route::PageId;
        use crate::shared::snapshot::FrameSnapshot;
        use crate::shared::snapshot::codec::{self, SnapshotArena};

        let mut snapshot = FrameSnapshot {
            page: PageId::Menu,
            ..Default::default()
        };
        let pixels = pattern(160, 120, 3);
        let offer = |hub: &mut Hub, snapshot: &FrameSnapshot, pixels: &[u8]| {
            hub.offer_snapshot_with_pixels(
                screen,
                snapshot,
                Some(ScenePixels {
                    pixels,
                    width: 160,
                    height: 120,
                }),
                crate::shared::snapshot::FrameOverrides::default(),
            );
        };
        offer(&mut hub, &snapshot, &pixels);
        let frames = drain_outgoing(&mut hub, view);
        for frame in &frames {
            wire_roundtrip(frame);
            assert!(matches!(frame.kind, FrameKind::Baseline | FrameKind::Patch));
        }
        assert!(frames.iter().any(|frame| frame.kind == FrameKind::Baseline));
        assert!(!frames.iter().any(|frame| frame.kind == FrameKind::Patch));
        let baseline =
            assemble_snapshot_chunks(&frames, FrameKind::Baseline).expect("baseline chunks");
        let mut arena = SnapshotArena::default();
        let decoded = codec::decode_frame(&baseline, &mut arena).expect("baseline decodes");
        assert_eq!(decoded.page, PageId::Menu);
        assert_eq!(decoded.screen_width, 160);
        assert_eq!(decoded.screen_height, 120);

        // A page change on an idle view travels as a delta against that baseline.
        snapshot.page = PageId::Lighting;
        offer(&mut hub, &snapshot, &pixels);
        let delta_frames = drain_outgoing(&mut hub, view);
        assert!(
            delta_frames
                .iter()
                .any(|frame| frame.kind == FrameKind::Patch)
        );
        assert!(
            !delta_frames
                .iter()
                .any(|frame| frame.kind == FrameKind::Baseline)
        );
        let delta =
            assemble_snapshot_chunks(&delta_frames, FrameKind::Patch).expect("delta chunks");
        let (next, updated) =
            codec::decode_update(&baseline, &delta, &mut arena).expect("delta applies to baseline");
        assert_eq!(updated.page, PageId::Lighting);
        let baseline = next;

        // Camera frames travel as real image resources in the fixed camera slot.
        snapshot.page = PageId::Camera;
        offer(&mut hub, &snapshot, &pixels);
        let camera_frames = drain_outgoing(&mut hub, view);
        let resources: Vec<_> = camera_frames
            .iter()
            .filter(|frame| frame.kind == FrameKind::Resource)
            .collect();
        assert!(!resources.is_empty(), "camera frame is sent as a resource");
        for frame in &resources {
            wire_roundtrip(frame);
            let payload = &frame.payload;
            assert!(payload.len() >= scene::RESOURCE_CHUNK_HEADER_BYTES);
            assert_eq!(
                u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]),
                scene::CAMERA_FRAME_RESOURCE
            );
            assert_eq!(payload[4], scene::RESOURCE_KIND_RGB565);
            assert_eq!(u16::from_le_bytes([payload[5], payload[6]]), 160);
            assert_eq!(u16::from_le_bytes([payload[7], payload[8]]), 120);
        }
        assert!(hub.scenes[0].encoded() >= 2);
        assert!(hub.scenes[0].cached_resources() >= 1);
        let delta = assemble_snapshot_chunks(&camera_frames, FrameKind::Patch)
            .expect("camera snapshot delta");
        let (next, updated) =
            codec::decode_update(&baseline, &delta, &mut arena).expect("camera delta applies");
        assert_eq!(updated.page, PageId::Camera);

        // Resize bumps generations, rejects old input generations, and resends a baseline.
        let mut resized = topology;
        assert!(resized.resize_virtual(screen, 200, 150));
        hub.sync_topology(resized);
        let moved = screen_gens(&hub, screen);
        assert_ne!(moved.viewport_gen, current.viewport_gen);
        assert_eq!(moved.topology_gen, current.topology_gen + 1);
        assert!(!hub.accepts_generations(view, current));
        assert_eq!(
            hub.pointer(
                view,
                current,
                PointerInput {
                    id: 1,
                    seq: 1,
                    x: 4,
                    y: 4,
                    phase: PointerPhase::Down,
                }
            ),
            Err(SemanticError::Stale)
        );
        let pixels = pattern(200, 150, 5);
        hub.offer_snapshot_with_pixels(
            screen,
            &snapshot,
            Some(ScenePixels {
                pixels: &pixels,
                width: 200,
                height: 150,
            }),
            crate::shared::snapshot::FrameOverrides::default(),
        );
        let resized_frames = drain_outgoing(&mut hub, view);
        assert!(
            resized_frames
                .iter()
                .any(|frame| frame.kind == FrameKind::Baseline)
        );
        assert!(
            !resized_frames
                .iter()
                .any(|frame| frame.kind == FrameKind::Patch)
        );
        let baseline = assemble_snapshot_chunks(&resized_frames, FrameKind::Baseline)
            .expect("resize baseline chunks");
        let decoded = codec::decode_frame(&baseline, &mut arena).expect("resize baseline decodes");
        assert_eq!(decoded.screen_width, 200);
        assert_eq!(decoded.screen_height, 150);
        assert_eq!(resized_frames[0].generations, moved);
        let _ = next;
    }

    hub.detach(view);
    assert!(!hub.has_demand(screen));
}

fn mirror_host_simulation_covers_damage_ack_timeout_latest_wins_and_failures_script() {
    // Use two virtual slots, never physical screen 0, so this test's global capture demand
    // stays clear of the screen renderer tests that read capture demand for screen 0.
    let (topology, ids) = virtual_topology(&[(180, 140), (320, 240), (180, 140)]);
    let screen = ids[2];
    let other = ids[1];
    let mut hub = Hub::new();
    hub.sync_topology(topology);
    let current = screen_gens(&hub, screen);
    let other_current = screen_gens(&hub, other);
    let (fast, _, _) = hub
        .attach(
            super::hub::Form::Mirror,
            screen,
            current,
            CAP_JPEG | CAP_RAW565,
        )
        .expect("fast");
    let (slow, _, _) = hub
        .attach(
            super::hub::Form::Mirror,
            screen,
            current,
            CAP_JPEG | CAP_RAW565,
        )
        .expect("slow");
    let (elsewhere, _, _) = hub
        .attach(super::hub::Form::Mirror, other, other_current, CAP_JPEG)
        .expect("elsewhere");
    assert!(capture::acquire(screen) && capture::acquire(other));

    let first_pixels = pattern(180, 140, 1);
    hub.offer_frame(captured(screen, &first_pixels, 180, 140, FrameDamage::FULL));
    let a = hub.take_outgoing(fast).expect("fast keyframe");
    let b = hub.take_outgoing(slow).expect("slow keyframe");
    assert_eq!(a.kind, FrameKind::Keyframe);
    assert_eq!(b.kind, FrameKind::Keyframe);
    assert_eq!(a.payload, b.payload, "encoded once and fanned out");
    assert_eq!(a.seq, b.seq);
    assert!(a.payload.starts_with(&[0xff, 0xd8]) && a.payload.ends_with(&[0xff, 0xd9]));
    assert!(a.payload.len() <= mirror::KEYFRAME_MAX_BYTES);
    wire_roundtrip(&a);
    assert!(hub.ack(fast, a.seq));
    assert!(hub.take_outgoing(fast).is_none());

    // The slow view holds its own ACK window; other screens keep flowing independently.
    assert!(
        hub.take_outgoing(slow).is_none(),
        "slow view waits for ACK or timeout"
    );

    // Timeout retransmits the in-flight keyframe with a fresh sequence.
    assert!(hub.timeout(slow));
    let resend = hub.take_outgoing(slow).expect("slow timeout retransmit");
    assert_eq!(resend.kind, FrameKind::Keyframe);
    assert_ne!(resend.seq, b.seq);
    assert_eq!(resend.payload, b.payload);
    assert!(hub.ack(slow, resend.seq));

    let other_pixels = pattern(320, 240, 7);
    hub.offer_frame(captured(other, &other_pixels, 320, 240, FrameDamage::FULL));
    let other_frame = hub.take_outgoing(elsewhere).expect("independent screen");
    assert_eq!(other_frame.kind, FrameKind::Keyframe);
    assert!(hub.ack(elsewhere, other_frame.seq));

    // Small damage becomes a RAW patch whose pixels reconstruct the damaged rectangle.
    let mut changed = first_pixels.clone();
    let rect = DamageRect::new(6, 4, 8, 6);
    for y in rect.y..rect.y + rect.h {
        for x in rect.x..rect.x + rect.w {
            let at = (usize::from(y) * 180 + usize::from(x)) * 2;
            changed[at..at + 2].copy_from_slice(&0xbeefu16.to_be_bytes());
        }
    }
    let mut damage = FrameDamage::NONE;
    damage.add(rect);
    hub.offer_frame(captured(screen, &changed, 180, 140, damage));
    let patch = hub.take_outgoing(fast).expect("raw patch");
    assert_eq!(patch.kind, FrameKind::PatchRaw);
    assert!(patch.payload.starts_with(b"MRW1"));
    let mut applied = first_pixels.clone();
    assert!(mirror::apply_raw(&mut applied, 180, 140, &patch.payload).is_some());
    assert_eq!(applied, changed, "raw patch updates exactly the damage");
    assert!(mirror::apply_raw(&mut applied, 180, 140, b"bad").is_none());
    let slow_patch = hub.take_outgoing(slow).expect("slow raw patch");
    assert_eq!(slow_patch.kind, FrameKind::PatchRaw);
    assert_eq!(slow_patch.payload, patch.payload, "raw encode is shared");
    assert!(hub.ack(slow, slow_patch.seq));
    hub.detach(slow);

    // Latest-wins: while fast waits on its patch, two newer frames queue only the newest.
    hub.offer_frame(captured(screen, &changed, 180, 140, damage));
    assert!(hub.take_outgoing(fast).is_none());
    let mut latest = changed.clone();
    for y in 0..6u16 {
        for x in 0..8u16 {
            let at = (usize::from(y + 4) * 180 + usize::from(x + 6)) * 2;
            latest[at..at + 2].copy_from_slice(&0x1234u16.to_be_bytes());
        }
    }
    hub.offer_frame(captured(screen, &latest, 180, 140, damage));
    let mut latest2 = latest.clone();
    for y in 0..6u16 {
        for x in 0..8u16 {
            let at = (usize::from(y + 4) * 180 + usize::from(x + 6)) * 2;
            latest2[at..at + 2].copy_from_slice(&0x4321u16.to_be_bytes());
        }
    }
    hub.offer_frame(captured(screen, &latest2, 180, 140, damage));
    assert!(hub.ack(fast, patch.seq));
    assert!(
        hub.take_outgoing(fast).is_none(),
        "no capture while ACK returns"
    );
    hub.offer_frame(captured(screen, &latest2, 180, 140, FrameDamage::NONE));
    let pending = hub.take_outgoing(fast).expect("buffered damage after ACK");
    let mut base = changed.clone();
    assert!(mirror::apply_raw(&mut base, 180, 140, &pending.payload).is_some());
    assert_eq!(base, latest2, "latest pixels with accumulated damage win");
    assert!(hub.ack(fast, pending.seq));

    // A frame too short to encode fails closed: nothing queued, no panic.
    let encoded_before = hub
        .mirrors
        .iter()
        .find(|state| state.screen_id() == screen)
        .map(|s| s.encoded());
    hub.offer_frame(captured(screen, &[0u8; 8], 180, 140, FrameDamage::FULL));
    assert!(hub.take_outgoing(fast).is_none());
    assert!(hub.take_outgoing(slow).is_none());
    let encoded_after = hub
        .mirrors
        .iter()
        .find(|state| state.screen_id() == screen)
        .map(|s| s.encoded());
    assert_eq!(encoded_before, encoded_after);

    // Outbox is bounded per view; queue drops oldest when a stalled outbox fills.
    for _ in 0..(MAX_OUTBOX + 4) {
        let _ = hub.take_outgoing(fast);
    }
    hub.detach(slow);
    hub.detach(fast);
    hub.detach(elsewhere);
    assert!(!hub.has_demand(screen));
    assert!(!hub.has_demand(other));
    capture::release(screen);
    capture::release(other);
}

fn semantic_host_simulation_covers_focus_ime_hit_resize_reconnect_and_preemption_script() {
    use crate::shared::snapshot::FrameSnapshot;

    let (topology, ids) = virtual_topology(&[(180, 140)]);
    let screen = ids[0];
    let mut hub = Hub::new();
    hub.sync_topology(topology);
    let current = screen_gens(&hub, screen);
    let (view, _, _) = hub
        .attach(super::hub::Form::Semantic, screen, current, CAP_SEMANTIC)
        .expect("semantic view");
    let snapshot = FrameSnapshot {
        page: crate::shared::route::PageId::Menu,
        ..Default::default()
    };
    hub.offer_snapshot(screen, &snapshot);
    let baseline = hub.take_outgoing(view).expect("semantic baseline");
    assert_eq!(baseline.kind, FrameKind::Baseline);
    wire_roundtrip(&baseline);
    let decoded = semantic::decode_snapshot(&baseline.payload).expect("snapshot decodes");
    assert_eq!(decoded.version, iot_core::ui::SEMANTIC_VERSION);
    assert_eq!(decoded.width, 180);
    assert_eq!(decoded.generations, current);
    assert!(
        decoded
            .nodes
            .iter()
            .any(|node| node.role == SemanticRole::Text as u8)
    );
    assert!(hub.ack(view, baseline.seq));

    // Explicit focus and IME stay device-authoritative and bounded.
    hub.set_focus(view, current, 12).expect("focus");
    assert_eq!(
        hub.next_semantic(),
        Some(InputEvent::Focus {
            tag: 12,
            focused: true
        })
    );
    hub.ime(view, current, b"hello").expect("ime");
    assert_eq!(
        hub.next_semantic(),
        Some(InputEvent::Ime {
            tag: 12,
            bytes: b"hello".to_vec()
        })
    );
    assert_eq!(
        hub.ime(view, current, &[b'x'; semantic::MAX_TEXT_BYTES + 1]),
        Err(SemanticError::BadRequest)
    );
    hub.set_focus(view, current, 0).expect("unfocus");
    let _ = hub.next_semantic();
    assert_eq!(
        hub.ime(view, current, b"x"),
        Err(SemanticError::BadRequest),
        "IME is refused without focused control"
    );

    // Hit coordinates are device pixels stamped into the remote input stream.
    let down = PointerInput {
        id: 3,
        seq: 1,
        x: 42,
        y: 17,
        phase: PointerPhase::Down,
    };
    hub.pointer(view, current, down).expect("pointer");
    let remote = hub.next_remote().expect("remote input");
    assert_eq!(remote.screen_id, screen);
    assert_eq!(
        (remote.topology_gen, remote.viewport_gen),
        (current.topology_gen, current.viewport_gen)
    );
    assert_eq!(remote.event.points()[0].x, 42);
    assert_eq!(remote.event.points()[0].y, 17);
    assert_eq!(remote.event.points()[0].status, TouchStatus::Down);
    assert_eq!(
        hub.pointer(view, current, PointerInput { seq: 1, ..down }),
        Err(SemanticError::Stale)
    );

    // Physical touch preempts and cancels the held remote contact.
    let mut arbiter = RemoteArbiter::new(
        screen,
        current.topology_gen,
        current.viewport_gen,
        current.layout_gen,
        current.state_epoch,
    );
    assert!(arbiter.accept(remote, 1).is_some());
    assert_eq!(arbiter.held_count(), 1);
    let physical = TouchInput::Touch(TouchEvent {
        points: [TouchPoint {
            id: 0,
            x: 1,
            y: 1,
            status: TouchStatus::Down,
        }; MAX_TOUCH_POINTS],
        len: 1,
    });
    let cancel = arbiter
        .note_physical(&physical)
        .expect("remote contact cancelled");
    let TouchInput::Touch(release) = cancel else {
        panic!("release event");
    };
    assert_eq!(release.points()[0].status, TouchStatus::Release);
    assert_eq!(arbiter.held_count(), 0);
    assert!(
        arbiter.accept(remote, 1).is_none(),
        "remote preempted while physical held"
    );

    // Remote button edges share the view input sequence and become device-side clicks.
    hub.set_buttons(vec![ButtonInfo {
        id: 0,
        label: "Boot",
    }]);
    hub.button(
        view,
        current,
        ButtonInput {
            id: 0,
            seq: 2,
            phase: ButtonPhase::Down,
        },
    )
    .expect("remote down");
    let button_down = hub.next_remote_button().expect("queued button down");
    assert_eq!(arbiter.accept_button(button_down, 1), Some((0, true)));
    let mut recognizer = ButtonRecognizer::new();
    assert!(recognizer.press(1));
    hub.button(
        view,
        current,
        ButtonInput {
            id: 0,
            seq: 3,
            phase: ButtonPhase::Up,
        },
    )
    .expect("remote up");
    let button_up = hub.next_remote_button().expect("queued button up");
    assert_eq!(arbiter.accept_button(button_up, 60), Some((0, false)));
    let mut button_events = Vec::new();
    assert!(recognizer.release(60, &mut |event| button_events.push(event)));
    assert_eq!(button_events, vec![TouchInput::Button(ButtonEvent::Click)]);
    assert_eq!(arbiter.note_physical_buttons(1), 0);

    // Resize resynchronises with a full baseline at the new generations.
    let mut resized = topology;
    assert!(resized.resize_virtual(screen, 240, 160));
    hub.sync_topology(resized);
    let moved = screen_gens(&hub, screen);
    assert_eq!(
        hub.pointer(view, current, PointerInput { seq: 2, ..down }),
        Err(SemanticError::Stale)
    );
    hub.offer_snapshot(screen, &snapshot);
    let refreshed = hub.take_outgoing(view).expect("resize baseline");
    assert_eq!(refreshed.kind, FrameKind::Baseline);
    let decoded = semantic::decode_snapshot(&refreshed.payload).expect("decodes");
    assert_eq!(decoded.width, 240);
    assert_eq!(decoded.generations, moved);
    assert!(hub.ack(view, refreshed.seq));

    // Reconnect attaches a fresh view and receives the shared baseline without re-encoding.
    let old_view = view;
    hub.detach(old_view);
    let (reconnected, _, _) = hub
        .attach(super::hub::Form::Semantic, screen, moved, CAP_SEMANTIC)
        .expect("reconnected");
    let resumed = hub
        .take_outgoing(reconnected)
        .expect("baseline on reconnect");
    assert_eq!(
        semantic::decode_snapshot(&resumed.payload)
            .unwrap()
            .generations,
        moved
    );
    assert_eq!(
        hub.pointer(old_view, moved, down),
        Err(SemanticError::Detached)
    );

    // Redaction applies to the projection copy only, never to the source snapshot.
    use crate::shared::snapshot::{NO_REDACTION, RedactionMask, ScreenProjection};
    let mut source = FrameSnapshot::default();
    source.clipboard.set(b"private");
    let presentation = hub.topology().presentation(screen).expect("presentation");
    let projection = ScreenProjection::of(
        presentation,
        RedactionMask::from_bits(RedactionMask::CLIPBOARD | RedactionMask::CERT),
    );
    let projected = projection.project_frame(&source, &projection.redaction);
    assert!(projected.snapshot.clipboard.is_empty());
    assert_eq!(source.clipboard.as_bytes(), b"private");
    let clear = ScreenProjection::of(presentation, NO_REDACTION);
    assert_eq!(
        clear
            .project_frame(&source, &clear.redaction)
            .snapshot
            .clipboard
            .as_bytes(),
        b"private"
    );
    hub.detach(reconnected);
}

fn topology_simulation_detaches_removed_screens_without_disturbing_others_script() {
    let (topology, ids) = virtual_topology(&[(160, 120), (120, 90)]);
    let kept = ids[0];
    let removed = ids[1];
    let mut hub = Hub::new();
    hub.sync_topology(topology);
    let kept_gens = screen_gens(&hub, kept);
    let removed_gens = screen_gens(&hub, removed);
    let (kept_view, _, _) = hub
        .attach(super::hub::Form::Semantic, kept, kept_gens, CAP_SEMANTIC)
        .expect("kept");
    let (removed_view, _, _) = hub
        .attach(super::hub::Form::Scene, removed, removed_gens, CAP_SCENE)
        .expect("removed");
    hub.pointer(
        removed_view,
        removed_gens,
        PointerInput {
            id: 1,
            seq: 1,
            x: 2,
            y: 2,
            phase: PointerPhase::Down,
        },
    )
    .expect("removed view controls");
    assert_eq!(hub.controller_lease(), Some(removed_view));

    let mut next = topology;
    assert!(next.remove(removed));
    hub.sync_topology(next);
    assert_eq!(
        hub.controller_lease(),
        None,
        "removed screen releases the lease"
    );
    assert!(hub.view_detached(removed_view));
    assert!(!hub.view_detached(kept_view));
    assert!(hub.current_generations(removed).is_none());
    let kept_now = screen_gens(&hub, kept);
    assert_eq!(kept_now.topology_gen, kept_gens.topology_gen + 1);
    assert!(hub.accepts_generations(kept_view, kept_now));
    assert!(!hub.accepts_generations(kept_view, kept_gens));
    assert!(
        hub.take_remote_cancel(),
        "topology change cancels held contacts"
    );
    hub.detach(kept_view);
    assert!(hub.detach(removed_view).is_empty());
}

#[cfg(test)]
#[test]
fn scene_host_simulation_covers_snapshot_chunks_resources_resize_and_delta() {
    scene_host_simulation_covers_snapshot_chunks_resources_resize_and_delta_script();
}

#[cfg(feature = "projection")]
#[test]
fn camera_scene_snapshot_carries_readout_overrides_and_resends_resources_on_reconnect() {
    use crate::shared::route::PageId;
    use crate::shared::snapshot::FrameSnapshot;
    use crate::shared::snapshot::codec::{self, FrameOverrides, SnapshotArena};
    use iot_core::drivers::camera::{CameraCounters, CameraSnapshot};

    let (topology, ids) = virtual_topology(&[(160, 120)]);
    let screen = ids[0];
    let mut hub = Hub::new();
    hub.sync_topology(topology);
    let current = screen_gens(&hub, screen);
    let (view, _, _) = hub
        .attach(super::hub::Form::Scene, screen, current, CAP_SCENE)
        .expect("scene view");
    let snapshot = FrameSnapshot {
        page: PageId::Camera,
        ..Default::default()
    };
    let readout = CameraSnapshot {
        counters: CameraCounters {
            frames: 17,
            repeated: 1,
            restarts: 2,
            finished: 18,
        },
        geometry: None,
        starting: false,
        fault: None,
    };
    let mut overrides = FrameOverrides {
        ground: Some(Some(iot_core::light::Rgb(0, 0, 0))),
        fps: Some(41),
        debug: Some(true),
        camera: Some(readout),
        ..FrameOverrides::default()
    };
    let pixels_a = pattern(160, 120, 3);
    let offer = |hub: &mut Hub, pixels: &[u8], overrides: FrameOverrides| {
        hub.offer_snapshot_with_pixels(
            screen,
            &snapshot,
            Some(ScenePixels {
                pixels,
                width: 160,
                height: 120,
            }),
            overrides,
        );
    };
    offer(&mut hub, &pixels_a, overrides);
    let frames = drain_outgoing(&mut hub, view);
    assert!(frames.iter().any(|frame| frame.kind == FrameKind::Resource));
    let baseline = assemble_snapshot_chunks(&frames, FrameKind::Baseline).expect("baseline");
    let mut arena = SnapshotArena::default();
    let decoded = codec::decode_frame(&baseline, &mut arena).expect("decodes");
    assert_eq!(decoded.camera, readout);
    assert_eq!(decoded.fps, 41);
    assert!(decoded.debug);
    assert_eq!(decoded.ground, Some(iot_core::light::Rgb(0, 0, 0)));
    assert_eq!((decoded.screen_width, decoded.screen_height), (160, 120));

    // An unchanged raw picture is not resent; only the snapshot delta carries the FPS tick.
    overrides.fps = Some(42);
    offer(&mut hub, &pixels_a, overrides);
    let frames = drain_outgoing(&mut hub, view);
    assert!(!frames.iter().any(|frame| frame.kind == FrameKind::Resource));
    let delta = assemble_snapshot_chunks(&frames, FrameKind::Patch).expect("patch");
    let (baseline, decoded) = codec::decode_update(&baseline, &delta, &mut arena).expect("delta");
    assert_eq!(decoded.fps, 42);

    // A fresh view receives the current raw resource before the snapshot baseline.
    let (next_view, _, _) = hub
        .attach(super::hub::Form::Scene, screen, current, CAP_SCENE)
        .expect("reconnected view");
    let replay = drain_outgoing(&mut hub, next_view);
    let first_resource = replay
        .iter()
        .position(|frame| frame.kind == FrameKind::Resource)
        .expect("replayed camera resource");
    let first_baseline = replay
        .iter()
        .position(|frame| frame.kind == FrameKind::Baseline)
        .expect("replayed baseline");
    assert!(first_resource < first_baseline);
    hub.detach(next_view);

    // A changed picture replaces the cached resource and is sent as a new complete update.
    let pixels_b = pattern(160, 120, 7);
    offer(&mut hub, &pixels_b, overrides);
    let frames = drain_outgoing(&mut hub, view);
    assert!(frames.iter().any(|frame| frame.kind == FrameKind::Resource));
    let _ = baseline;
    hub.detach(view);
}

#[cfg(feature = "projection")]
#[test]
fn tiled_camera_scene_resources_send_only_changed_tiles_and_legacy_views_get_full_frames() {
    use super::wire::CAP_SCENE_TILES;
    use crate::shared::route::PageId;
    use crate::shared::snapshot::FrameSnapshot;

    let (topology, ids) = virtual_topology(&[(160, 120)]);
    let screen = ids[0];
    let mut hub = Hub::new();
    hub.sync_topology(topology);
    let current = screen_gens(&hub, screen);
    let (tiled_view, _, negotiated) = hub
        .attach(
            super::hub::Form::Scene,
            screen,
            current,
            CAP_SCENE | CAP_SCENE_TILES,
        )
        .expect("tiled scene view");
    assert_eq!(negotiated, CAP_SCENE | CAP_SCENE_TILES);
    let (legacy_view, _, negotiated) = hub
        .attach(super::hub::Form::Scene, screen, current, CAP_SCENE)
        .expect("legacy scene view");
    assert_eq!(negotiated, CAP_SCENE);

    let snapshot = FrameSnapshot {
        page: PageId::Camera,
        ..Default::default()
    };
    let pixels_a = pattern(160, 120, 3);
    let offer = |hub: &mut Hub, pixels: &[u8]| {
        hub.offer_snapshot_with_pixels(
            screen,
            &snapshot,
            Some(ScenePixels {
                pixels,
                width: 160,
                height: 120,
            }),
            crate::shared::snapshot::FrameOverrides::default(),
        );
    };

    offer(&mut hub, &pixels_a);
    for view in [tiled_view, legacy_view] {
        let frames = drain_outgoing(&mut hub, view);
        let resources: Vec<_> = frames
            .iter()
            .filter(|frame| frame.kind == FrameKind::Resource)
            .collect();
        assert!(!resources.is_empty());
        for frame in resources {
            wire_roundtrip(frame);
            assert_eq!(frame.payload[4], scene::RESOURCE_KIND_RGB565);
        }
    }

    let mut pixels_b = pixels_a.clone();
    let changed = (1 * 160 + 1) * 2;
    pixels_b[changed] ^= 0xff;
    pixels_b[changed + 1] ^= 0xff;
    offer(&mut hub, &pixels_b);

    let tiled_frames = drain_outgoing(&mut hub, tiled_view);
    let resources: Vec<_> = tiled_frames
        .iter()
        .filter(|frame| frame.kind == FrameKind::Resource)
        .collect();
    assert_eq!(resources.len(), 1, "one changed 32x32 tile is sent");
    let frame = resources[0];
    wire_roundtrip(frame);
    let payload = frame.payload.as_slice();
    assert_eq!(
        u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]),
        scene::CAMERA_FRAME_RESOURCE
    );
    assert_eq!(payload[4], scene::RESOURCE_KIND_RGB565_TILE);
    assert_eq!(u16::from_le_bytes([payload[5], payload[6]]), 160);
    assert_eq!(u16::from_le_bytes([payload[7], payload[8]]), 120);
    assert_eq!(u16::from_le_bytes([payload[9], payload[10]]), 0);
    assert_eq!(u16::from_le_bytes([payload[11], payload[12]]), 1);
    assert_eq!(
        (
            u16::from_le_bytes([payload[13], payload[14]]),
            u16::from_le_bytes([payload[15], payload[16]]),
            u16::from_le_bytes([payload[17], payload[18]]),
            u16::from_le_bytes([payload[19], payload[20]]),
        ),
        (0, 0, 32, 32)
    );
    assert_eq!(
        payload.len(),
        scene::RESOURCE_TILE_HEADER_BYTES + 32 * 32 * 2
    );
    let mut expected = Vec::new();
    for row in 0..32usize {
        let start = row * 160 * 2;
        expected.extend_from_slice(&pixels_b[start..start + 32 * 2]);
    }
    assert_eq!(&payload[scene::RESOURCE_TILE_HEADER_BYTES..], expected);

    let legacy_frames = drain_outgoing(&mut hub, legacy_view);
    let resources: Vec<_> = legacy_frames
        .iter()
        .filter(|frame| frame.kind == FrameKind::Resource)
        .collect();
    assert!(resources.len() > 1, "legacy view gets bounded full chunks");
    for frame in resources {
        wire_roundtrip(frame);
        assert_eq!(frame.payload[4], scene::RESOURCE_KIND_RGB565);
        assert_eq!(
            u16::from_le_bytes([frame.payload[5], frame.payload[6]]),
            160
        );
        assert_eq!(
            u16::from_le_bytes([frame.payload[7], frame.payload[8]]),
            120
        );
        assert!(
            frame.payload.len()
                <= scene::RESOURCE_CHUNK_HEADER_BYTES + scene::SCENE_RESOURCE_CHUNK_BYTES
        );
    }

    hub.detach(tiled_view);
    hub.detach(legacy_view);
}

#[cfg(test)]
#[test]
fn mirror_host_simulation_covers_damage_ack_timeout_latest_wins_and_failures() {
    let _capture = super::capture_test_lock();
    mirror_host_simulation_covers_damage_ack_timeout_latest_wins_and_failures_script();
}

#[cfg(test)]
#[test]
fn semantic_host_simulation_covers_focus_ime_hit_resize_reconnect_and_preemption() {
    semantic_host_simulation_covers_focus_ime_hit_resize_reconnect_and_preemption_script();
}

#[cfg(test)]
#[test]
fn topology_simulation_detaches_removed_screens_without_disturbing_others() {
    topology_simulation_detaches_removed_screens_without_disturbing_others_script();
}

#[cfg(feature = "projection")]
#[test]
fn host_measurements_for_records() {
    use crate::services::descriptor;
    use crate::shared::route::PageId;
    use crate::shared::snapshot::FrameSnapshot;
    use crate::shared::surface;
    use iot_core::ui::PaintScreen;
    use iot_core::ui::panel::PANEL_COLUMNS;
    use std::time::Instant;

    let report = std::env::var("IOT_REMOTE_MEASURE").is_ok();
    let topology = Topology::new();
    let presentation = topology.presentation(0).expect("physical");
    let paint = PaintScreen {
        instance: 0,
        fps: 0,
        debug: false,
        spl_offset_db: 0,
        probe: None,
        theme: Default::default(),
    };
    let generations = Generations::new(
        0,
        presentation.topology_gen,
        presentation.viewport_gen,
        presentation.layout_gen,
        presentation.state_epoch,
    );

    let mut max_scene_bytes = 0usize;
    let mut max_scene_page = PageId::Input;
    let mut total_scene_bytes = 0usize;
    let mut total_build_us = 0u128;
    let mut total_encode_us = 0u128;
    let mut max_scene_nodes = 0usize;
    let mut max_semantic_bytes = 0usize;
    let mut total_semantic_us = 0u128;
    let mut max_semantic_us = 0u128;

    for page in PageId::ALL {
        let snapshot = FrameSnapshot {
            page,
            ..Default::default()
        };
        let build_start = Instant::now();
        let mut ui = surface::headless_for(paint, presentation);
        descriptor(page).view()(&snapshot, &mut ui);
        surface::finish(&mut ui);
        let tree = ui.project_semantic();
        let build_us = build_start.elapsed().as_micros();
        let encode_start = Instant::now();
        let encoded = crate::shared::snapshot::codec::encode_frame(&snapshot);
        let bytes = encoded.len();
        let encode_us = encode_start.elapsed().as_micros();
        let chunks = bytes.div_ceil(super::scene::SCENE_CHUNK_BYTES);
        let semantic_start = Instant::now();
        let semantic_bytes = semantic::encode_snapshot(&tree, generations).len();
        let semantic_us = semantic_start.elapsed().as_micros();
        max_scene_bytes = max_scene_bytes.max(bytes);
        if bytes == max_scene_bytes {
            max_scene_page = page;
        }
        total_scene_bytes += bytes;
        total_build_us += build_us;
        total_encode_us += encode_us;
        max_scene_nodes = max_scene_nodes.max(bytes);
        max_semantic_bytes = max_semantic_bytes.max(semantic_bytes);
        total_semantic_us += semantic_us;
        max_semantic_us = max_semantic_us.max(semantic_us);
        if report {
            std::println!(
                "page={page:?} snapshot_bytes={bytes} chunks={chunks} build_us={build_us} encode_us={encode_us} semantic_bytes={semantic_bytes} semantic_us={semantic_us}"
            );
        }
        assert!(bytes > 0, "{page:?} encodes a non-empty snapshot");
    }

    // Mirror comparison on one full 320x240 RGB565 frame: JPEG keyframe qualities, pixel diff
    // against the RGB565 source, and a small RAW patch checked for byte-exact reconstruction.
    let (frame_w, frame_h) = (PANEL_COLUMNS, 240usize);
    let pixels = ui_frame(frame_w, frame_h, 9);
    let mut source_rgb = vec![0u8; frame_w * frame_h * 3];
    for (index, chunk) in pixels.as_chunks::<2>().0.iter().enumerate() {
        let value = u16::from_be_bytes([chunk[0], chunk[1]]);
        let r5 = (value >> 11) & 0x1f;
        let g6 = (value >> 5) & 0x3f;
        let b5 = value & 0x1f;
        let rgb = [
            ((r5 << 3) | (r5 >> 2)) as u8,
            ((g6 << 2) | (g6 >> 4)) as u8,
            ((b5 << 3) | (b5 >> 2)) as u8,
        ];
        source_rgb[index * 3..index * 3 + 3].copy_from_slice(&rgb);
    }
    let mut buffer = vec![0u8; mirror::KEYFRAME_MAX_BYTES];
    let mut decoded = vec![0u8; frame_w * frame_h * 3];
    let qualities = [20u8, 35, 50, 65, 80, 95];
    let mut default_jpeg_len = 0usize;
    let mut default_jpeg_us = 0u128;
    {
        let mut decoded = decoded.as_mut_slice();
        let mut buffer = buffer.as_mut_slice();
        let mut compare = |quality: u8, report: bool| {
            let mut total_us = 0u128;
            let mut bytes = 0usize;
            for _ in 0..3 {
                let start = Instant::now();
                bytes = mirror::encode_keyframe(&pixels, frame_w, frame_h, quality, &mut buffer)
                    .expect("keyframe fits the 40 KiB ceiling");
                total_us += start.elapsed().as_micros();
            }
            let us = total_us / 3;
            assert!(media::decode_jpeg_rgb(
                &buffer[..bytes],
                frame_w,
                frame_h,
                &mut decoded
            ));
            let mut abs_sum = 0u64;
            let mut sq_sum = 0u64;
            let mut over = 0usize;
            let threshold = 24i32;
            for (source, pixel) in source_rgb
                .as_chunks::<3>()
                .0
                .iter()
                .zip(decoded.as_chunks::<3>().0)
            {
                let mut pixel_over = false;
                for channel in 0..3 {
                    let diff = i32::from(source[channel]) - i32::from(pixel[channel]);
                    let abs = diff.unsigned_abs();
                    abs_sum += u64::from(abs);
                    sq_sum += (diff * diff) as u64;
                    if abs > threshold as u32 {
                        pixel_over = true;
                    }
                }
                if pixel_over {
                    over += 1;
                }
            }
            let samples = (frame_w * frame_h * 3) as f64;
            let pixels = (frame_w * frame_h) as f64;
            let mae = abs_sum as f64 / samples;
            let mse = sq_sum as f64 / samples;
            let psnr = if mse == 0.0 {
                f64::INFINITY
            } else {
                10.0 * ((255.0 * 255.0) / mse).log10()
            };
            let over_ratio = over as f64 / pixels;
            let est_fps = if us == 0 {
                0.0
            } else {
                1_000_000.0 / us as f64
            };
            if quality == super::wire::MIRROR_DEFAULT_QUALITY {
                default_jpeg_len = bytes;
                default_jpeg_us = us;
            }
            if report {
                std::println!(
                    "mirror_keyframe quality={quality} bytes={bytes} encode_us={us} est_fps={est_fps:.1} mae={mae:.3} psnr_db={psnr:.2} over24_ratio={over_ratio:.5}"
                );
            }
            (bytes, us)
        };
        for quality in qualities {
            compare(quality, report);
        }
        let _ = compare;
    }
    let _ = &mut decoded;
    let mut damage = FrameDamage::NONE;
    let raw_rect = DamageRect::new(6, 4, 16, 16);
    damage.add(raw_rect);
    let raw_start = Instant::now();
    let raw = mirror::encode_raw(&pixels, frame_w, frame_h, &[raw_rect]).expect("raw patch");
    let raw_us = raw_start.elapsed().as_micros();
    let mut restored = vec![0u8; pixels.len()];
    mirror::apply_raw(&mut restored, frame_w, frame_h, &raw).expect("raw applies");
    let exact = (4..20).all(|y| {
        (6..22).all(|x| {
            let at = (y * frame_w + x) * 2;
            restored[at..at + 2] == pixels[at..at + 2]
        })
    });
    assert!(
        exact,
        "RAW patch reconstructs the damaged pixels byte-exactly"
    );
    assert!(default_jpeg_len <= mirror::KEYFRAME_MAX_BYTES);
    assert_eq!(raw.len(), 4 + 1 + 8 + 16 * 16 * 2);
    let jpeg_len = default_jpeg_len;
    let mirror_us = default_jpeg_us;

    // Host input path: hub pointer validation + arbiter acceptance, measured over 1000 calls.
    let mut hub = Hub::new();
    let current = screen_gens(&hub, 0);
    let (view, _, _) = hub
        .attach(super::hub::Form::Semantic, 0, current, CAP_SEMANTIC)
        .expect("semantic view");
    let mut arbiter = RemoteArbiter::new(
        0,
        current.topology_gen,
        current.viewport_gen,
        current.layout_gen,
        current.state_epoch,
    );
    let input_start = Instant::now();
    for step in 1..=1000u32 {
        let input = PointerInput {
            id: 1,
            seq: step,
            x: i16::try_from(step % 320).unwrap(),
            y: 120,
            phase: if step % 2 == 1 {
                PointerPhase::Down
            } else {
                PointerPhase::Move
            },
        };
        hub.pointer(view, current, input).expect("pointer");
        let remote = hub.next_remote().expect("queued");
        let _ = arbiter.accept(remote, u64::from(step));
    }
    let input_ns = input_start.elapsed().as_nanos();
    hub.detach(view);

    if report {
        let pages = PageId::ALL.len();
        std::println!(
            "total pages={pages} total_scene_bytes={total_scene_bytes} avg_scene_bytes={} max_scene_bytes={max_scene_bytes} max_scene_page={max_scene_page:?} max_snapshot_bytes={max_scene_nodes} total_build_us={total_build_us} total_encode_us={total_encode_us} max_semantic_bytes={max_semantic_bytes} total_semantic_us={total_semantic_us} max_semantic_us={max_semantic_us}",
            total_scene_bytes / pages
        );
        std::println!(
            "mirror_320x240 default_quality_jpeg_bytes={jpeg_len} default_quality_jpeg_us={mirror_us} raw_16x16_bytes={} raw_us={raw_us} raw_lossless=true input_1000_ns={} per_input_ns={:.3}",
            raw.len(),
            input_ns,
            input_ns as f64 / 1000.0
        );
    }
    assert!(max_scene_bytes > 0 && max_semantic_bytes > 0);
}

// Keep MirrorFrame/MirrorKind referenced in builds where feature combinations remove tests.
#[allow(dead_code)]
fn _mirror_types(_: &MirrorFrame, _: MirrorKind) {}
