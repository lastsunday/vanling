use super::*;

#[test]
fn a_default_state_fits_the_document_buffer() {
    let mut out = [0u8; STATE_BYTES];
    let len = WebState::default().json(&mut out).expect("default fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.starts_with('{') && text.ends_with('}'), "{text}");
    assert!(text.contains("\"page\":{\"code\":"), "{text}");
    assert!(text.contains("\"mac\":null"), "{text}");
    assert!(text.contains("\"address\":null"), "{text}");
    assert!(text.contains("\"glow\":{"), "{text}");
    assert!(text.contains("\"health\":{"), "{text}");
    assert!(text.contains("\"actions\":0"), "{text}");
    assert!(text.contains("\"input\":{"), "{text}");
    assert!(text.contains("\"motion\":{"), "{text}");
    assert!(text.contains("\"tilt\":[0,0,0]"), "{text}");
    assert!(text.contains("\"level\":0"), "{text}");
    assert!(text.contains("\"volume\":0"), "{text}");
    assert!(text.contains("\"server\":{\"serving\":false"), "{text}");
    assert!(
        text.contains("\"display\":{\"policy\":0,\"panelPresent\":false}"),
        "{text}"
    );
    assert!(text.contains("\"env_sensors\":[]"), "{text}");
    assert!(
        text.contains(
            "\"local_media\":{\"kind\":0,\"phase\":0,\"error\":0,\"paused\":false,\"path\":\"\"}"
        ),
        "{text}"
    );
    assert_eq!(text.matches("\"mode\":").count(), MAX_LIGHTS, "{text}");
}

#[test]
fn local_media_reports_the_open_file_and_diffs_as_its_own_group() {
    use crate::shared::model::{DeviceState, FilePath, LocalMediaKind, LocalMediaPhase};

    assert_eq!(field_mask("local_media"), Some(FIELD_LOCAL_MEDIA));
    assert_eq!(fields_mask(Some("local_media")), FIELD_LOCAL_MEDIA);
    assert_eq!(FIELD_LOCAL_MEDIA, 1 << 20);

    let mut state = DeviceState::default();
    let idle = WebState::snapshot(&state);
    let mut out = [0u8; STATE_BYTES];
    let len = idle
        .json_fields(&mut out, FIELD_LOCAL_MEDIA)
        .expect("idle group fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(
        text,
        r#"{"local_media":{"kind":0,"phase":0,"error":0,"paused":false,"path":""}}"#
    );

    state.local_media.open(
        LocalMediaKind::Text,
        FilePath::parse("notes/a\"b.txt").unwrap(),
    );
    state.local_media.phase = LocalMediaPhase::Active;
    let active = WebState::snapshot(&state);
    let len = active
        .diff_fields(&idle, &mut out, FIELD_LOCAL_MEDIA)
        .expect("active group fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(
        text,
        r#"{"local_media":{"kind":1,"phase":2,"error":0,"paused":false,"path":"notes/a\"b.txt"}}"#
    );
    let len = active
        .diff_fields(&idle, &mut out, FIELD_DISPLAY)
        .expect("masked out group is empty");
    assert_eq!(&out[..len], b"{}");
}

#[test]
fn the_worst_case_state_still_fits_the_buffer() {
    let mut state = WebState {
        page: u8::MAX,
        phase: 4,
        error: 6,
        ssid: [0u8; 32],
        ssid_len: 32,
        address: Some([255; 4]),
        mac: Some([255; 6]),
        saved: true,
        setup: true,
        serving: true,
        resume_secs: u16::MAX,
        web: WebConfig::DEFAULT,
        tls: true,
        cert: None,
        channel: Some(255),
        rssi: Some(-128),
        secured: Some(true),
        roles: [1, 2],
        backed: 63,
        lights: [WebLight {
            mode: 2,
            brightness: 255,
            hue: 255,
            saturation: 255,
            effect: 11,
            period: 5_000,
        }; MAX_LIGHTS],
        display: WebDisplay {
            policy: 1,
            panel_present: true,
        },
        backlight: 100,
        glow: WebGlow {
            scope: 2,
            pattern: 11,
            period: 5_000,
            hue: 255,
            saturation: 255,
            peak: 255,
        },
        audio: 2,
        playback: 1,
        volume: u8::MAX,
        muted: true,
        dropped: u32::MAX,
        health: WebHealth {
            heap_free: u32::MAX,
            heap_min: u32::MAX,
            clock: u16::MAX,
            uptime: u32::MAX,
            served: u32::MAX,
            actions: u32::MAX,
            rx_bytes: u64::MAX,
            tx_bytes: u64::MAX,
            ws_sessions: u32::MAX,
            ws_rx_bytes: u64::MAX,
            ws_tx_bytes: u64::MAX,
            ws_rx_messages: u64::MAX,
            ws_tx_messages: u64::MAX,
            temperature_c10: Some(i16::MIN),
            cpu_load: Some(u8::MAX),
            reset_reason: u8::MAX,
            crashed_boots: u16::MAX,
            stack_used: Some(u32::MAX),
            stack_total: Some(u32::MAX),
            chip_revision_major: Some(u8::MAX),
            chip_revision_minor: Some(u8::MAX),
        },
        input: WebInput {
            down: true,
            x: u16::MAX,
            y: u16::MAX,
        },
        motion: [i32::MIN; 6],
        motion_tilt: [i32::MIN; 3],
        motion_valid: true,
        level: u16::MAX,
        recordings: [WebRecording {
            id: u8::MAX,
            ms: u32::MAX,
            bytes: u32::MAX,
        }; MAX_RECORDINGS],
        recording_count: MAX_RECORDINGS as u8,
        local_media: WebLocalMedia {
            kind: 3,
            phase: 3,
            error: 9,
            paused: true,
            path: FilePath::from_bytes(&[b'x'; 128]).expect("max path"),
        },
        env_availability: 3,
        env_sensors: {
            use crate::shared::model::{SENSOR_READY, SensorEntry};
            let mut entries = [SensorEntry::empty(); MAX_SENSOR_ENTRIES];
            entries[0] = SensorEntry::bmp180(0x76, SENSOR_READY, i16::MIN, i32::MIN);
            entries[1] = SensorEntry::bmp180(0x77, SENSOR_READY, i16::MAX, i32::MAX);
            entries[2] = SensorEntry::dht12(0x5C, SENSOR_READY, i16::MAX, u16::MAX);
            for (offset, slot) in entries[3..MAX_SENSOR_ENTRIES - 1].iter_mut().enumerate() {
                *slot = SensorEntry::pcf8591(0x48 + offset as u8, SENSOR_READY, [u8::MAX; 4]);
            }
            entries
        },
        env_sensor_count: (MAX_SENSOR_ENTRIES - 1) as u8,
        clock_availability: 3,
        timezone: crate::shared::model::UtcOffset::default(),
        clock_write: 0,
        sntp_server: crate::shared::model::SntpServer::PRESETS[3],
        sntp_sync: 3,
        clock_time: Some(crate::shared::model::CivilTime {
            year: 2099,
            month: 12,
            date: 31,
            hour: 23,
            minute: 59,
            second: 59,
        }),
        pcf_config: crate::shared::model::PcfConfig::default(),
        log_config: crate::shared::model::LogConfig {
            enabled: false,
            flush_interval_secs: 600,
            segment_bytes: 4 * 1024 * 1024,
            total_bytes: 16 * 1024 * 1024,
            retention_days: 365,
        },
    };
    // Quotes escape to two bytes each, so a hostile SSID is the widest form.
    state.ssid = [b'"'; 32];
    let mut out = [0u8; STATE_BYTES];
    let len = state.json(&mut out).expect("the worst case fits");
    assert!(len < STATE_BYTES, "state took {len} of {STATE_BYTES} B");
}

#[test]
fn the_snapshot_shows_the_lamp_the_device_actually_renders() {
    use crate::drivers::network::{LinkStatus, NetworkMode};
    use crate::shared::model::{Backed, NetworkState};

    let mut state = DeviceState {
        lights: [LightState::boot(), LightState::Off],
        surface_roles: [SurfaceRole::Lamp, SurfaceRole::Absent],
        backed: Backed {
            files: false,
            network: true,
            ..Backed::NONE
        },
        network: NetworkState {
            link: LinkStatus {
                mode: NetworkMode::Setup {
                    host: SetupHost::AccessPoint,
                    cancellable: false,
                },
                ..LinkStatus::default()
            },
            ..Default::default()
        },
        ..DeviceState::default()
    };
    let snapshot = WebState::snapshot(&state);
    assert_eq!(
        snapshot.lights[0],
        light(LightState::SETUP),
        "the page reads the lamp the renderer shows, not the raw page light"
    );
    assert_ne!(snapshot.lights[0], light(LightState::boot()));

    state.take_lamp_control();
    assert_eq!(
        WebState::snapshot(&state).lights[0],
        light(LightState::boot()),
        "a user action releases the notice and shows the page light again"
    );
}

#[test]
fn the_snapshot_carries_the_action_counter_in_health() {
    let state = crate::shared::model::DeviceState {
        actions: 9,
        ..Default::default()
    };
    let snapshot = WebState::snapshot(&state);
    assert_eq!(snapshot.health.actions, 9);
    let mut out = [0u8; STATE_BYTES];
    let len = snapshot.json(&mut out).expect("actions fit");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"actions\":9"), "{text}");
}

#[test]
fn health_carries_traffic_and_websocket_counters() {
    let mut state = crate::shared::model::DeviceState::default();
    state.server.rx_bytes = u64::from(u32::MAX) + 7;
    state.server.tx_bytes = 9_000;
    state.server.ws_sessions = 2;
    state.server.ws_rx_bytes = 1_200;
    state.server.ws_tx_bytes = 3_400;
    state.server.ws_rx_messages = 5;
    state.server.ws_tx_messages = 6;
    let snapshot = WebState::snapshot(&state);
    assert_eq!(snapshot.health.rx_bytes, u64::from(u32::MAX) + 7);
    assert_eq!(snapshot.health.tx_bytes, 9_000);
    assert_eq!(snapshot.health.ws_sessions, 2);
    assert_eq!(snapshot.health.ws_rx_bytes, 1_200);
    assert_eq!(snapshot.health.ws_tx_bytes, 3_400);
    assert_eq!(snapshot.health.ws_rx_messages, 5);
    assert_eq!(snapshot.health.ws_tx_messages, 6);
    let mut out = [0u8; STATE_BYTES];
    let len = snapshot
        .json_fields(&mut out, FIELD_HEALTH)
        .expect("health fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"rxBytes\":4294967302"), "{text}");
    assert!(text.contains("\"txBytes\":9000"), "{text}");
    assert!(text.contains("\"wsSessions\":2"), "{text}");
    assert!(text.contains("\"wsRxBytes\":1200"), "{text}");
    assert!(text.contains("\"wsTxBytes\":3400"), "{text}");
    assert!(text.contains("\"wsRxMessages\":5"), "{text}");
    assert!(text.contains("\"wsTxMessages\":6"), "{text}");

    let previous = WebState {
        page: snapshot.page,
        ..WebState::default()
    };
    let len = snapshot
        .diff_fields(&previous, &mut out, FIELD_HEALTH)
        .expect("a health diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.starts_with("{\"health\":{"), "{text}");
    let len = snapshot
        .diff_fields(&snapshot, &mut out, FIELD_HEALTH)
        .expect("an unchanged health group writes an empty object");
    assert_eq!(&out[..len], b"{}");
    let len = snapshot
        .diff_fields(&previous, &mut out, FIELD_PAGE)
        .expect("a masked-out health group writes an empty object");
    assert_eq!(&out[..len], b"{}");
}

#[test]
fn the_display_group_carries_policy_and_panel_presence_and_diffs_as_a_unit() {
    use crate::shared::model::{DisplayPolicy, DisplayState};

    assert_eq!(field_mask("display"), Some(FIELD_DISPLAY));
    assert_eq!(fields_mask(Some("display")), FIELD_DISPLAY);
    assert_eq!(FIELD_DISPLAY, 1 << 18);

    let mut state = crate::shared::model::DeviceState {
        display: DisplayState {
            policy: DisplayPolicy::Sync,
            panel_present: true,
        },
        ..Default::default()
    };
    let snapshot = WebState::snapshot(&state);
    assert_eq!(
        snapshot.display,
        WebDisplay {
            policy: 0,
            panel_present: true
        }
    );
    let mut out = [0u8; STATE_BYTES];
    let len = snapshot
        .json_fields(&mut out, FIELD_DISPLAY)
        .expect("the display group fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(text, r#"{"display":{"policy":0,"panelPresent":true}}"#);

    let previous = WebState::default();
    let len = snapshot
        .diff_fields(&previous, &mut out, FIELD_DISPLAY)
        .expect("a display diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(text, r#"{"display":{"policy":0,"panelPresent":true}}"#);

    state.display.policy = DisplayPolicy::RemoteOnly;
    state.display.panel_present = false;
    let snapshot = WebState::snapshot(&state);
    let len = snapshot
        .diff_fields(&previous, &mut out, FIELD_DISPLAY)
        .expect("a policy diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(text, r#"{"display":{"policy":1,"panelPresent":false}}"#);

    let len = snapshot
        .diff_fields(&snapshot, &mut out, FIELD_DISPLAY)
        .expect("unchanged display writes nothing");
    assert_eq!(&out[..len], b"{}");
}

#[test]
fn the_server_group_carries_the_effective_listeners_and_diffs_as_a_unit() {
    assert_eq!(field_mask("server"), Some(FIELD_SERVER));
    assert_eq!(fields_mask(Some("server")), FIELD_SERVER);
    assert_eq!(FIELD_SERVER, 1 << 17);

    let mut state = crate::shared::model::DeviceState::default();
    state.server.serving = false;
    state.server.resume_secs = 42;
    state.server.web = WebConfig::DEFAULT;
    let snapshot = WebState::snapshot(&state);
    assert!(!snapshot.serving);
    assert_eq!(snapshot.resume_secs, 42);
    assert_eq!(snapshot.web, WebConfig::DEFAULT);
    assert_eq!(snapshot.tls, cfg!(feature = "tls"));

    let mut out = [0u8; STATE_BYTES];
    let len = snapshot
        .json_fields(&mut out, FIELD_SERVER)
        .expect("the server group fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    let expected = if cfg!(feature = "tls") {
        r#"{"server":{"serving":false,"resumeIn":42,"http":true,"https":true,"redirect":true,"tls":true}}"#
    } else {
        r#"{"server":{"serving":false,"resumeIn":42,"http":true,"https":true,"redirect":true,"tls":false}}"#
    };
    assert_eq!(text, expected);

    let previous = WebState {
        serving: true,
        ..snapshot
    };
    let len = snapshot
        .diff_fields(&previous, &mut out, FIELD_SERVER)
        .expect("a server diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(text, expected);

    let len = snapshot
        .diff_fields(&previous, &mut out, FIELD_LEVEL)
        .expect("a masked-out server group writes nothing");
    assert_eq!(&out[..len], b"{}");
}

#[test]
fn a_named_link_is_written_with_its_address() {
    let mut state = WebState {
        ssid_len: 4,
        saved: true,
        address: Some([192, 168, 1, 20]),
        mac: Some([0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef]),
        channel: Some(6),
        rssi: Some(-55),
        secured: Some(true),
        ..WebState::default()
    };
    state.ssid[..4].copy_from_slice(b"home");
    let mut out = [0u8; STATE_BYTES];
    let len = state.json(&mut out).expect("a link fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"ssid\":\"home\""), "{text}");
    assert!(text.contains("\"address\":\"192.168.1.20\""), "{text}");
    assert!(text.contains("\"mac\":\"02:1F:88:AB:CD:EF\""), "{text}");
    assert!(text.contains("\"saved\":true"), "{text}");
    assert!(text.contains("\"channel\":6"), "{text}");
    assert!(text.contains("\"rssi\":-55"), "{text}");
    assert!(text.contains("\"secured\":true"), "{text}");
}

#[test]
fn a_document_that_does_not_fit_is_refused_rather_than_truncated() {
    let mut out = [0u8; 8];
    assert!(WebState::default().json(&mut out).is_none());
}

#[test]
fn a_subscription_names_fields_and_ignores_unknown_ones() {
    assert_eq!(fields_mask(None), FIELD_ALL);
    assert_eq!(fields_mask(Some("page, level")), FIELD_PAGE | FIELD_LEVEL);
    assert_eq!(fields_mask(Some("volume")), FIELD_VOLUME);
    assert_eq!(fields_mask(Some("recordings")), FIELD_RECORDINGS);
    assert_eq!(fields_mask(Some("page,bogus")), FIELD_PAGE);
    assert_eq!(fields_mask(Some("bogus")), 0);
    assert_eq!(fields_mask(Some("")), 0);
}

#[test]
fn a_full_document_carries_every_group_while_a_diff_honours_the_mask() {
    let previous = WebState::default();
    let current = WebState {
        page: 1,
        level: 42,
        ..WebState::default()
    };
    let mut out = [0u8; STATE_BYTES];
    let len = current.json(&mut out).expect("the full document fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"page\":"), "{text}");
    assert!(text.contains("\"level\":42"), "{text}");
    assert!(text.contains("\"health\":"), "{text}");

    let len = current
        .diff_fields(&previous, &mut out, FIELD_PAGE)
        .expect("page fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"page\":"), "{text}");
    assert!(!text.contains("\"level\""), "{text}");

    let len = current
        .diff_fields(&previous, &mut out, FIELD_LEVEL)
        .expect("level fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"level\":42"), "{text}");
    assert!(!text.contains("\"page\""), "{text}");

    let len = current
        .diff_fields(&previous, &mut out, FIELD_INPUT)
        .expect("an untouched group writes an empty object");
    assert_eq!(&out[..len], b"{}");
    let same = WebState {
        level: 42,
        ..current
    };
    let len = same
        .diff_fields(&current, &mut out, FIELD_LEVEL)
        .expect("an unchanged value writes an empty object");
    assert_eq!(&out[..len], b"{}");

    let louder = WebState {
        volume: 75,
        ..previous
    };
    let len = louder
        .diff_fields(&previous, &mut out, FIELD_VOLUME)
        .expect("volume fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(text, "{\"volume\":75}");
}

#[test]
fn recordings_are_written_and_diffed_as_a_group() {
    let previous = WebState::default();
    let current = WebState {
        recording_count: 2,
        recordings: [
            WebRecording {
                id: 3,
                ms: 1_250,
                bytes: 4_096,
            },
            WebRecording {
                id: 1,
                ms: 20,
                bytes: 64,
            },
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
        ],
        ..WebState::default()
    };
    let mut out = [0u8; STATE_BYTES];
    let len = current
        .json_fields(&mut out, FIELD_RECORDINGS)
        .expect("recordings fit");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(
        text,
        r#"{"recordings":[{"id":3,"ms":1250,"bytes":4096},{"id":1,"ms":20,"bytes":64}]}"#
    );

    let len = current
        .diff_fields(&previous, &mut out, FIELD_RECORDINGS)
        .expect("a changed list fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(
        text,
        r#"{"recordings":[{"id":3,"ms":1250,"bytes":4096},{"id":1,"ms":20,"bytes":64}]}"#
    );

    let len = current
        .diff_fields(&current, &mut out, FIELD_RECORDINGS)
        .expect("an unchanged list writes an empty object");
    assert_eq!(&out[..len], b"{}");
    let len = current
        .diff_fields(&previous, &mut out, FIELD_LEVEL)
        .expect("a masked-out group writes an empty object");
    assert_eq!(&out[..len], b"{}");
}

#[test]
fn the_fifth_capability_bit_is_recording() {
    let mut state = crate::shared::model::DeviceState::default();
    assert_eq!(backed_code(&state) & 32, 0);
    state.backed.recording = true;
    assert_eq!(backed_code(&state) & 32, 32);
    let snapshot = WebState::snapshot(&state);
    assert_eq!(snapshot.backed & 32, 32);
}

#[test]
fn a_full_state_wraps_the_document_with_the_state_message_envelope() {
    let state = WebState {
        level: 42,
        ..WebState::default()
    };
    let mut out = [0u8; STATE_BYTES + 64];
    let len = full_message(&state, &mut out).expect("the full message fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(
        text.starts_with(r#"{"t":"state","state":{"page":"#),
        "{text}"
    );
    assert!(text.ends_with('}'), "{text}");
    assert!(text.contains(r#""level":42"#), "{text}");
    assert_eq!(full_message(&state, &mut [0u8; 8]), None);
}

#[test]
fn a_recordings_diff_is_only_sent_when_the_subscription_keeps_its_bit() {
    let previous = WebState::default();
    let current = WebState {
        recording_count: 1,
        recordings: [
            WebRecording {
                id: 2,
                ms: 40,
                bytes: 12,
            },
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
            WebRecording::default(),
        ],
        ..WebState::default()
    };
    let mut out = [0u8; STATE_BYTES + 64];
    let mask = fields_mask(Some("recordings"));
    assert_eq!(mask & (1 << 16), 1 << 16);
    let len = diff_message(&current, &previous, mask, &mut out).expect("changed");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(
        text,
        r#"{"t":"diff","d":{"recordings":[{"id":2,"ms":40,"bytes":12}]}}"#
    );

    let level_only = fields_mask(Some("level"));
    assert!(
        diff_message(&current, &previous, level_only, &mut out).is_none(),
        "a changed group outside the mask must not wake the page"
    );
    assert_eq!(fields_mask(None) & (1 << 16), 1 << 16);
}

#[test]
fn health_carries_chip_diagnostics_and_writes_nulls_when_absent() {
    use crate::diagnostics::{ChipDiagnostics, ChipRevision, ResetReason, StackPeak};

    let mut state = crate::shared::model::DeviceState::default();
    let snapshot = WebState::snapshot(&state);
    assert_eq!(snapshot.health.temperature_c10, None);
    assert_eq!(snapshot.health.cpu_load, None);
    assert_eq!(snapshot.health.reset_reason, ResetReason::Unknown.code());
    assert_eq!(snapshot.health.crashed_boots, 0);
    assert_eq!(snapshot.health.stack_used, None);
    assert_eq!(snapshot.health.chip_revision_major, None);
    let mut out = [0u8; STATE_BYTES];
    let len = snapshot
        .json_fields(&mut out, FIELD_HEALTH)
        .expect("health fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"temperatureC10\":null"), "{text}");
    assert!(text.contains("\"cpuLoad\":null"), "{text}");
    assert!(text.contains("\"stackUsed\":null"), "{text}");
    assert!(text.contains("\"chipRevisionMajor\":null"), "{text}");
    assert!(text.contains("\"resetReason\":0"), "{text}");

    state.diagnostics.chip = ChipDiagnostics {
        temperature_c10: Some(427),
        reset_reason: ResetReason::Watchdog,
        crashed_boots: 2,
        second_core_stack: Some(StackPeak {
            used: 4_780,
            total: 8_192,
        }),
        chip_revision: Some(ChipRevision { major: 0, minor: 2 }),
    };
    state.diagnostics.cpu_load = Some(37);
    let snapshot = WebState::snapshot(&state);
    let len = snapshot
        .json_fields(&mut out, FIELD_HEALTH)
        .expect("health fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains("\"temperatureC10\":427"), "{text}");
    assert!(text.contains("\"cpuLoad\":37"), "{text}");
    assert!(text.contains("\"resetReason\":3"), "{text}");
    assert!(text.contains("\"crashedBoots\":2"), "{text}");
    assert!(text.contains("\"stackUsed\":4780"), "{text}");
    assert!(text.contains("\"stackTotal\":8192"), "{text}");
    assert!(text.contains("\"chipRevisionMajor\":0"), "{text}");
    assert!(text.contains("\"chipRevisionMinor\":2"), "{text}");
}

#[test]
fn sensor_availability_and_clock_fields_diff_as_one_sensor_group() {
    use crate::shared::model::{CivilTime, DeviceState, SENSOR_INVALID, SENSOR_READY, SensorEntry};

    assert_eq!(field_mask("sensors"), Some(FIELD_SENSORS));
    assert_eq!(fields_mask(Some("sensors")), FIELD_SENSORS);
    assert_eq!(FIELD_SENSORS, 1 << 19);

    let mut state = DeviceState::default();
    let unsupported = WebState::snapshot(&state);
    assert_eq!(
        (unsupported.env_availability, unsupported.clock_availability),
        (0, 0)
    );

    state.sensors.supported = true;
    let absent = WebState::snapshot(&state);
    assert_eq!((absent.env_availability, absent.clock_availability), (1, 1));
    assert_eq!(absent.clock_time, None);
    let mut out = [0u8; STATE_BYTES];
    let len = absent
        .json_fields(&mut out, FIELD_SENSORS)
        .expect("the sensor group fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(
        text,
        r#"{"env_availability":1,"clock_availability":1,"timezone_minutes":480,"clock_write":0,"sntp_server":"pool.ntp.org","sntp_sync":0,"clock_year":0,"clock_month":0,"clock_date":0,"clock_hour":0,"clock_minute":0,"clock_second":0,"pcf_config":[[0,0,0,0],[0,0,0,0],[0,0,0,0],[0,0,0,0],[0,0,0,0],[0,0,0,0],[0,0,0,0],[0,0,0,0]],"log_enabled":true,"log_flush_secs":30,"log_segment_bytes":524288,"log_total_bytes":2097152,"log_retention_days":30,"env_sensors":[]}"#
    );

    state
        .sensors
        .set(&[SensorEntry::pcf8591(0x48, SENSOR_READY, [127; 4])]);
    let pcf_only = WebState::snapshot(&state);
    assert_eq!(
        (pcf_only.env_availability, pcf_only.clock_availability),
        (2, 1)
    );
    let len = pcf_only
        .diff_fields(&absent, &mut out, FIELD_SENSORS)
        .expect("a sensor diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains(r#""env_availability":2"#), "{text}");
    assert!(text.contains(r#""clock_availability":1"#), "{text}");
    assert!(
        text.contains(
            r#""env_sensors":[{"kind":3,"address":72,"state":1,"raw_adc":[127,127,127,127]}]"#
        ),
        "{text}"
    );
    let len = pcf_only
        .diff_fields(&absent, &mut out, FIELD_DISPLAY)
        .expect("a masked-out sensor group writes nothing");
    assert_eq!(&out[..len], b"{}");

    let clock = CivilTime {
        year: 2026,
        month: 12,
        date: 30,
        hour: 23,
        minute: 59,
        second: 58,
    };
    state.sensors.set(&[
        SensorEntry::dht12(0x5C, SENSOR_READY, 234, 456),
        SensorEntry::ds3231(0x68, SENSOR_INVALID, CivilTime::default()),
    ]);
    let partial = WebState::snapshot(&state);
    assert_eq!(
        (partial.env_availability, partial.clock_availability),
        (3, 2)
    );
    assert_eq!(partial.clock_time, None);

    state.sensors.set(&[
        SensorEntry::dht12(0x5C, SENSOR_READY, 234, 456),
        SensorEntry::ds3231(0x68, SENSOR_READY, clock),
    ]);
    let valid = WebState::snapshot(&state);
    assert_eq!((valid.env_availability, valid.clock_availability), (3, 3));
    assert_eq!(
        valid.clock_time,
        Some(CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 7,
            minute: 59,
            second: 58,
        })
    );
    assert_eq!(valid.timezone, crate::shared::model::UtcOffset::default());
    let len = valid
        .json_fields(&mut out, FIELD_SENSORS)
        .expect("the valid sensor group fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains(r#""clock_year":2026"#), "{text}");
    assert!(text.contains(r#""clock_second":58"#), "{text}");
    let len = valid
        .diff_fields(&partial, &mut out, FIELD_SENSORS)
        .expect("a clock diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains(r#""clock_availability":3"#), "{text}");
    assert!(text.contains(r#""clock_year":2026"#), "{text}");
    let len = valid
        .diff_fields(&valid, &mut out, FIELD_SENSORS)
        .expect("an unchanged sensor group writes nothing");
    assert_eq!(&out[..len], b"{}");
}

#[test]
fn timezone_shifts_local_clock_projection_and_persists_in_the_sensor_group() {
    use crate::shared::model::{
        CivilTime, ClockWrite, DeviceState, SENSOR_READY, SensorEntry, UtcOffset,
    };

    let mut state = DeviceState::default();
    state.sensors.supported = true;
    state.sensors.set(&[SensorEntry::ds3231(
        0x68,
        SENSOR_READY,
        CivilTime {
            year: 2026,
            month: 12,
            date: 31,
            hour: 20,
            minute: 0,
            second: 0,
        },
    )]);
    state.timezone = UtcOffset::from_minutes(-300).expect("valid offset");
    state.clock_write = ClockWrite::Confirmed;
    let snapshot = WebState::snapshot(&state);
    let local = snapshot.clock_time.expect("local time");
    assert_eq!((local.year, local.month, local.date), (2026, 12, 31));
    assert_eq!((local.hour, local.minute), (15, 0));
    assert_eq!(snapshot.timezone.minutes(), -300);
    assert_eq!(snapshot.clock_write, 2);
    let mut out = [0u8; STATE_BYTES];
    let len = snapshot
        .json_fields(&mut out, FIELD_SENSORS)
        .expect("the sensor group fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains(r#""timezone_minutes":-300"#), "{text}");
    assert!(text.contains(r#""clock_write":2"#), "{text}");
    assert!(text.contains(r#""clock_hour":15"#), "{text}");

    state.clock_write = ClockWrite::Failed;
    let failed = WebState::snapshot(&state);
    let len = failed
        .diff_fields(&snapshot, &mut out, FIELD_SENSORS)
        .expect("a clock-write diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains(r#""clock_write":3"#), "{text}");
    assert!(text.contains(r#""timezone_minutes":-300"#), "{text}");
}

#[test]
fn environment_readings_are_projected_per_slot_and_diff_without_changing_availability() {
    use crate::shared::model::{
        CivilTime, DeviceState, SENSOR_ABSENT, SENSOR_INVALID, SENSOR_READY, SensorEntry,
    };

    let mut state = DeviceState::default();
    state.sensors.supported = true;
    state.sensors.set(&[
        SensorEntry::bmp180(0x77, SENSOR_READY, 174, 100_672),
        SensorEntry::dht12(0x5C, SENSOR_READY, 172, 442),
        SensorEntry::ds3231(
            0x68,
            SENSOR_READY,
            CivilTime {
                year: 2026,
                month: 12,
                date: 30,
                hour: 23,
                minute: 59,
                second: 58,
            },
        ),
        SensorEntry::pcf8591(0x48, SENSOR_READY, [132; 4]),
        SensorEntry::pcf8591(0x49, SENSOR_ABSENT, [0; 4]),
    ]);
    let snapshot = WebState::snapshot(&state);
    assert_eq!(snapshot.env_sensor_count, 3);
    let mut out = [0u8; STATE_BYTES];
    let len = snapshot
        .json_fields(&mut out, FIELD_SENSORS)
        .expect("environment readings fit");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(
        text.contains(
            r#""env_sensors":[{"kind":0,"address":119,"state":1,"temperature_c10":174,"pressure_pa":100672},{"kind":1,"address":92,"state":1,"temperature_c10":172,"humidity_rh_x10":442},{"kind":3,"address":72,"state":1,"raw_adc":[132,132,132,132]}]"#
        ),
        "{text}"
    );
    assert!(!text.contains(r#""kind":2"#), "{text}");

    state.sensors.set(&[
        SensorEntry::bmp180(0x77, SENSOR_READY, 174, 100_672),
        SensorEntry::dht12(0x5C, SENSOR_INVALID, 0, 0),
    ]);
    let invalid = WebState::snapshot(&state);
    assert_eq!(invalid.env_availability, 3);
    let len = invalid
        .json_fields(&mut out, FIELD_SENSORS)
        .expect("invalid slot state fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(
        text.contains(r#"{"kind":1,"address":92,"state":2}"#),
        "{text}"
    );

    state.sensors.set(&[
        SensorEntry::bmp180(0x77, SENSOR_READY, 174, 100_672),
        SensorEntry::dht12(0x5C, SENSOR_READY, 172, 442),
    ]);
    let before = WebState::snapshot(&state);
    state.sensors.set(&[
        SensorEntry::bmp180(0x77, SENSOR_READY, 174, 100_672),
        SensorEntry::dht12(0x5C, SENSOR_READY, 173, 442),
    ]);
    let after = WebState::snapshot(&state);
    assert_eq!(before.env_availability, after.env_availability);
    let len = after
        .diff_fields(&before, &mut out, FIELD_SENSORS)
        .expect("reading change diff fits");
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains(r#""temperature_c10":173"#), "{text}");
    assert!(text.contains(r#""env_sensors":"#), "{text}");
}
