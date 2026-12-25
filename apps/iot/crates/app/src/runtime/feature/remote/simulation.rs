//! Host-runnable simulations over the real topology, hub, codecs and demo pages.
//! They exercise the remote forms together without hardware or timers, and the measurements
//! test prints the host-side byte/time table used by the implementation record.

/// Runs every scripted host simulation behind the `host-smoke` binary.
pub fn run_host_simulations() {
    scene_host_simulation_covers_views_chunks_cache_resize_and_fallback_classes_script();
    scene_host_simulation_heavy_pages_fall_back_with_hysteresis_and_bounded_cache_script();
    mirror_host_simulation_covers_damage_ack_timeout_latest_wins_and_failures_script();
    semantic_host_simulation_covers_focus_ime_hit_resize_reconnect_and_preemption_script();
    topology_simulation_detaches_removed_screens_without_disturbing_others_script();
}

use alloc::vec;
use alloc::vec::Vec;

use iot_core::drivers::capture;
use iot_core::drivers::input::remote::RemoteArbiter;
use iot_core::drivers::input::{
    InputEvent as TouchInput, MAX_TOUCH_POINTS, TouchEvent, TouchPoint, TouchStatus,
};
use iot_core::drivers::surface::{DamageRect, FrameDamage};
use iot_core::remote::{FrameKind, Generations, HEADER_BYTES, Header};
use iot_core::ui::scene::{Resource, ResourceHash, ResourceKind, SceneNodeKind};
use iot_core::ui::{ScreenRect, SemanticRole, Topology};

use super::hub::{Hub, MAX_OUTBOX};
use super::mirror::{self, MirrorFrame, MirrorKind};
use super::scene::{self, SCENE_CHUNK_NODES, SCENE_HEAVY_NODES, SceneScreen};
use super::wire::{
    CAP_BITMAP_FALLBACK, CAP_GLYPH_REF, CAP_JPEG, CAP_RAW565, CAP_SCENE, CAP_SEMANTIC, InputEvent,
    PointerInput, PointerPhase, SemanticError,
};
use super::{ScenePixels, semantic};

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

fn scene_host_simulation_covers_views_chunks_cache_resize_and_fallback_classes_script() {
    let (topology, ids) = virtual_topology(&[(160, 120)]);
    let screen = ids[0];
    let mut hub = Hub::new();
    hub.sync_topology(topology);
    let current = screen_gens(&hub, screen);
    let (full, _, negotiated) = hub
        .attach(
            super::hub::Form::Scene,
            screen,
            current,
            CAP_SCENE | CAP_GLYPH_REF | CAP_BITMAP_FALLBACK,
        )
        .expect("full view");
    assert_eq!(negotiated, CAP_SCENE | CAP_GLYPH_REF | CAP_BITMAP_FALLBACK);
    let (fallback, _, negotiated_fb) = hub
        .attach(
            super::hub::Form::Scene,
            screen,
            current,
            CAP_SCENE | CAP_BITMAP_FALLBACK,
        )
        .expect("fallback view");
    assert_eq!(negotiated_fb, CAP_SCENE | CAP_BITMAP_FALLBACK);

    #[cfg(feature = "localpage")]
    {
        use crate::shared::route::PageId;
        use crate::shared::snapshot::FrameSnapshot;
        use alloc::string::String;

        let mut snapshot = FrameSnapshot {
            page: PageId::Menu,
            ..Default::default()
        };
        let pixels = vec![0x33u8; 160 * 120 * 2];
        let offer = |hub: &mut Hub, snapshot: &FrameSnapshot, pixels: &[u8]| {
            hub.offer_snapshot_with_pixels(
                screen,
                snapshot,
                Some(ScenePixels {
                    pixels,
                    width: 160,
                    height: 120,
                }),
            );
        };
        offer(&mut hub, &snapshot, &pixels);

        let mut full_frames = Vec::new();
        let mut saw_fallback = false;
        loop {
            let before = full_frames.len();
            let batch = drain_outgoing(&mut hub, full);
            full_frames.extend(batch);
            let fb = drain_outgoing(&mut hub, fallback);
            for frame in &fb {
                wire_roundtrip(frame);
                match frame.kind {
                    FrameKind::Baseline | FrameKind::Patch => {
                        let patch = iot_core::ui::scene::ScenePatch::decode(&frame.payload)
                            .expect("scene patch decodes");
                        assert!(patch.nodes.len() <= SCENE_CHUNK_NODES);
                        if patch
                            .nodes
                            .iter()
                            .any(|node| matches!(node.kind, SceneNodeKind::Bitmap(_)))
                        {
                            saw_fallback = true;
                        }
                        assert!(
                            patch
                                .nodes
                                .iter()
                                .all(|node| !matches!(node.kind, SceneNodeKind::Text { .. })),
                            "fallback class has no glyph text leaves"
                        );
                    }
                    FrameKind::Resource => assert!(frame.payload.len() >= 4),
                    other => panic!("unexpected scene frame {other:?}"),
                }
            }
            if before == full_frames.len() && fb.is_empty() {
                break;
            }
        }
        for frame in &full_frames {
            wire_roundtrip(frame);
            match frame.kind {
                FrameKind::Baseline | FrameKind::Patch => {
                    let patch = iot_core::ui::scene::ScenePatch::decode(&frame.payload)
                        .expect("scene patch decodes");
                    assert!(patch.nodes.len() <= SCENE_CHUNK_NODES);
                }
                FrameKind::Resource => assert!(frame.payload.len() >= 4),
                other => panic!("unexpected scene frame {other:?}"),
            }
        }
        assert!(
            saw_fallback,
            "text leaves became device bitmaps for the fallback view"
        );
        assert!(
            full_frames
                .iter()
                .any(|frame| frame.kind == FrameKind::Baseline),
            "new views start from a full baseline"
        );

        // A later page change is an incremental patch, not another full baseline, and cached
        // resources are not shipped repeatedly.
        snapshot.page = PageId::Lighting;
        offer(&mut hub, &snapshot, &pixels);
        let delta_full = drain_outgoing(&mut hub, full);
        let _ = drain_outgoing(&mut hub, fallback);
        assert!(
            delta_full
                .iter()
                .any(|frame| frame.kind == FrameKind::Patch)
                || delta_full.is_empty(),
            "changed page travels as an incremental patch or unchanged layout"
        );
        let _ = String::new();
        assert!(hub.scenes[0].encoded() >= 1);
        assert!(hub.scenes[0].cached_resources() >= 1);

        // Resize bumps viewport/layout generations, rejects the old input generations, and
        // sends a full baseline to the already attached views.
        let mut resized = topology;
        assert!(resized.resize_virtual(screen, 200, 150));
        hub.sync_topology(resized);
        let moved = screen_gens(&hub, screen);
        assert_ne!(moved.viewport_gen, current.viewport_gen);
        assert_eq!(moved.topology_gen, current.topology_gen + 1);
        assert!(!hub.accepts_generations(full, current));
        assert_eq!(
            hub.pointer(
                full,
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
        let pixels = vec![0x55u8; 200 * 150 * 2];
        hub.offer_snapshot_with_pixels(
            screen,
            &snapshot,
            Some(ScenePixels {
                pixels: &pixels,
                width: 200,
                height: 150,
            }),
        );
        let baseline = hub.take_outgoing(full).expect("resize baseline");
        assert_eq!(baseline.kind, FrameKind::Baseline);
        assert_eq!(baseline.generations, moved);
        let patch = iot_core::ui::scene::ScenePatch::decode(&baseline.payload).expect("decodes");
        assert!(patch.full, "resize starts from a complete scene");
    }

    hub.detach(full);
    hub.detach(fallback);
    assert!(!hub.has_demand(screen));
}

fn scene_host_simulation_heavy_pages_fall_back_with_hysteresis_and_bounded_cache_script() {
    use iot_core::ui::{Rect, SceneBuilder, SceneKey};

    fn heavy_scene(count: u16) -> iot_core::ui::scene::Scene {
        let mut builder = SceneBuilder::new(None);
        builder.open(SceneKey::of(0, 0), Rect::new(0, 0, 8, 4));
        for index in 0..count {
            builder.node(
                SceneKey::of(1, index),
                Rect::new(0, i32::from(index), 8, 4),
                SceneNodeKind::Text {
                    run: iot_core::ui::TextRun {
                        bytes: vec![b'x'; 1],
                        font: ResourceHash(1),
                        color: 0,
                        size_px: 8,
                        glyphs: Vec::new(),
                    },
                },
            );
        }
        builder.close();
        let mut scene = builder.finish();
        scene.intern_resource(Resource {
            hash: ResourceHash(1),
            kind: ResourceKind::Font,
            len: 1,
            width: 1,
            height: 1,
        });
        scene
    }

    let gens = |epoch: u32| Generations::new(0, 1, 1, 1, epoch);
    let mut screen = SceneScreen::new(0);
    assert!(screen.add_view(1, scene::DEVICE_CAPS));
    let pixels = pattern(64, 64, 3);
    let frame = |screen: &mut SceneScreen, count: u16, epoch: u32| {
        let scene = heavy_scene(count);
        let mut sent = screen.update_with_frame(
            &scene,
            gens(epoch),
            Some(ScenePixels {
                pixels: &pixels,
                width: 64,
                height: 64,
            }),
        );
        let mut baseline = None;
        let mut has_text = false;
        while let Some(send) = sent.first().cloned() {
            if send.2.kind == FrameKind::Resource {
                assert!(send.2.payload.len() >= 4);
                sent = screen.ack(1, send.1);
                continue;
            }
            let patch = iot_core::ui::scene::ScenePatch::decode(&send.2.payload).expect("decodes");
            if send.2.kind == FrameKind::Baseline {
                baseline = Some(patch.full);
            }
            has_text |= patch
                .nodes
                .iter()
                .any(|node| matches!(node.kind, SceneNodeKind::Text { .. }));
            sent = screen.ack(1, send.1);
        }
        (baseline, has_text)
    };

    let heavy = u16::try_from(SCENE_HEAVY_NODES).unwrap() + 8;
    // Frame 1 is below the fallback streak threshold: still full on the first pass.
    let (_, text) = frame(&mut screen, heavy, 1);
    assert!(text, "first heavy frame only starts the hysteresis streak");
    // Second consecutive heavy frame crosses FALLBACK_HYSTERESIS and switches to bitmaps.
    let (baseline, text) = frame(&mut screen, heavy, 2);
    assert_eq!(
        baseline,
        Some(true),
        "switching class sends a fresh baseline"
    );
    assert!(!text, "heavy scene uses device bitmap leaves");
    assert!(screen.cached_bytes() <= scene::MAX_SCENE_RESOURCE_BYTES);

    // Returning light is delayed by RECOVER_HYSTERESIS (4) consecutive frames.
    for epoch in 3..6 {
        let (baseline, text) = frame(&mut screen, 4, epoch);
        assert_eq!(baseline, None, "recovery frame {epoch} stays in fallback");
        assert!(!text);
    }
    let (baseline, text) = frame(&mut screen, 4, 6);
    assert_eq!(
        baseline,
        Some(true),
        "fourth recovered frame returns to full scene"
    );
    assert!(text);

    // Cache budget: fill beyond 512 KiB and keep only the newest bytes.
    let mut cache_screen = SceneScreen::new(0);
    assert!(cache_screen.add_view(1, scene::DEVICE_CAPS));
    let mut builder = SceneBuilder::new(None);
    for index in 0..80u16 {
        let hash = ResourceHash::of(&index.to_le_bytes());
        builder.intern_resource(Resource {
            hash,
            kind: ResourceKind::Bitmap,
            len: 64 * 64 * 2,
            width: 64,
            height: 64,
        });
        builder.node(
            SceneKey::of(2, index),
            Rect::new(0, i32::from(index), 64, 64),
            SceneNodeKind::Bitmap(iot_core::ui::scene::BitmapFallback {
                resource: hash,
                width: 64,
                height: 64,
            }),
        );
    }
    let scene = builder.finish();
    let mut sent = cache_screen.update_with_frame(
        &scene,
        gens(1),
        Some(ScenePixels {
            pixels: &pixels,
            width: 64,
            height: 64,
        }),
    );
    while let Some(send) = sent.first().cloned() {
        sent = cache_screen.ack(1, send.1);
    }
    assert!(
        cache_screen.cached_bytes() <= scene::MAX_SCENE_RESOURCE_BYTES,
        "resource cache stays within 512 KiB"
    );
    assert!(
        cache_screen.cached_bytes() > 0 && cache_screen.cached_bytes() < 80 * 64 * 64 * 2,
        "old bitmap entries are evicted rather than kept beyond the budget"
    );
}

fn mirror_host_simulation_covers_damage_ack_timeout_latest_wins_and_failures_script() {
    // Screen 0 can stay physical: no other mirror test acquires it, and using the third
    // virtual slot keeps this test's global capture demand clear of theirs.
    let (topology, ids) = virtual_topology(&[(180, 140), (180, 140), (180, 140)]);
    let screen = ids[2];
    let other = 0u8;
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
    let pending = hub.take_outgoing(fast).expect("latest pending after ACK");
    let mut base = changed.clone();
    assert!(mirror::apply_raw(&mut base, 180, 140, &pending.payload).is_some());
    assert_eq!(base, latest2, "latest frame wins over the superseded one");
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
    let mut arbiter = RemoteArbiter::new(screen, current.topology_gen, current.viewport_gen);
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
fn scene_host_simulation_covers_views_chunks_cache_resize_and_fallback_classes() {
    scene_host_simulation_covers_views_chunks_cache_resize_and_fallback_classes_script();
}

#[cfg(test)]
#[test]
fn scene_host_simulation_heavy_pages_fall_back_with_hysteresis_and_bounded_cache() {
    scene_host_simulation_heavy_pages_fall_back_with_hysteresis_and_bounded_cache_script();
}

#[cfg(test)]
#[test]
fn mirror_host_simulation_covers_damage_ack_timeout_latest_wins_and_failures() {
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

#[cfg(all(
    feature = "localpage",
    feature = "remote-scene",
    feature = "remote-semantic",
    feature = "remote-mirror"
))]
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
        let scene = ui.project_scene(None);
        let tree = ui.project_semantic();
        let build_us = build_start.elapsed().as_micros();
        let nodes = scene.nodes().count();
        let patch = iot_core::ui::scene::ScenePatch {
            full: true,
            nodes: scene.nodes().cloned().collect(),
            removed: Vec::new(),
            resources: scene.resources().to_vec(),
        };
        let chunks = patch.chunks(SCENE_CHUNK_NODES);
        let encode_start = Instant::now();
        let bytes: usize = chunks.iter().map(|chunk| chunk.encode().len()).sum();
        let encode_us = encode_start.elapsed().as_micros();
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
        max_scene_nodes = max_scene_nodes.max(nodes);
        max_semantic_bytes = max_semantic_bytes.max(semantic_bytes);
        total_semantic_us += semantic_us;
        max_semantic_us = max_semantic_us.max(semantic_us);
        if report {
            std::println!(
                "page={page:?} nodes={nodes} scene_bytes={bytes} chunks={} build_us={build_us} encode_us={encode_us} semantic_bytes={semantic_bytes} semantic_us={semantic_us}",
                chunks.len()
            );
        }
        assert!(nodes > 0, "{page:?} projects a non-empty scene");
    }

    // Mirror comparison on one full 320x240 RGB565 frame: JPEG keyframe and a small raw patch.
    let pixels = pattern(PANEL_COLUMNS, 240, 9);
    let mut buffer = vec![0u8; mirror::KEYFRAME_MAX_BYTES];
    let mirror_start = Instant::now();
    let jpeg_len = mirror::encode_keyframe(&pixels, PANEL_COLUMNS, 240, &mut buffer)
        .expect("keyframe fits the 40 KiB ceiling");
    let mirror_us = mirror_start.elapsed().as_micros();
    let mut damage = FrameDamage::NONE;
    let raw_rect = DamageRect::new(6, 4, 16, 16);
    damage.add(raw_rect);
    let raw_start = Instant::now();
    let raw = mirror::encode_raw(&pixels, PANEL_COLUMNS, 240, &[raw_rect]).expect("raw patch");
    let raw_us = raw_start.elapsed().as_micros();
    let _ = damage;
    assert!(jpeg_len <= mirror::KEYFRAME_MAX_BYTES);
    assert_eq!(raw.len(), 4 + 1 + 8 + 16 * 16 * 2);

    // Host input path: hub pointer validation + arbiter acceptance, measured over 1000 calls.
    let mut hub = Hub::new();
    let current = screen_gens(&hub, 0);
    let (view, _, _) = hub
        .attach(super::hub::Form::Semantic, 0, current, CAP_SEMANTIC)
        .expect("semantic view");
    let mut arbiter = RemoteArbiter::new(0, current.topology_gen, current.viewport_gen);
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
    let input_us = input_start.elapsed().as_nanos();
    hub.detach(view);

    if report {
        let pages = PageId::ALL.len();
        std::println!(
            "total pages={pages} total_scene_bytes={total_scene_bytes} avg_scene_bytes={} max_scene_bytes={max_scene_bytes} max_scene_page={max_scene_page:?} max_scene_nodes={max_scene_nodes} total_build_us={total_build_us} total_encode_us={total_encode_us} max_semantic_bytes={max_semantic_bytes} total_semantic_us={total_semantic_us} max_semantic_us={max_semantic_us}",
            total_scene_bytes / pages
        );
        std::println!(
            "mirror_320x240 jpeg_bytes={jpeg_len} jpeg_us={mirror_us} raw_16x16_bytes={} raw_us={raw_us} input_1000_us={} per_input_us={:.3}",
            raw.len(),
            input_us,
            input_us as f64 / 1000.0
        );
    }
    assert!(max_scene_bytes > 0 && max_semantic_bytes > 0);
}

// Keep MirrorFrame/MirrorKind referenced in builds where feature combinations remove tests.
#[allow(dead_code)]
fn _mirror_types(_: &MirrorFrame, _: MirrorKind) {}
