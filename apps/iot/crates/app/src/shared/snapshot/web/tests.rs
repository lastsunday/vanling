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
    assert!(text.contains("\"input\":{"), "{text}");
    assert!(text.contains("\"motion\":{"), "{text}");
    assert!(text.contains("\"tilt\":[0,0,0]"), "{text}");
    assert!(text.contains("\"level\":0"), "{text}");
    assert!(text.contains("\"volume\":0"), "{text}");
    assert_eq!(text.matches("\"mode\":").count(), MAX_LIGHTS, "{text}");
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
        channel: Some(255),
        rssi: Some(-128),
        secured: Some(true),
        roles: [1, 2],
        backed: 31,
        lights: [WebLight {
            mode: 2,
            brightness: 255,
            hue: 255,
            effect: 11,
            period: 5_000,
        }; MAX_LIGHTS],
        backlight: 100,
        glow: WebGlow {
            scope: 2,
            pattern: 11,
            period: 5_000,
            hue: 255,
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
    };
    // Quotes escape to two bytes each, so a hostile SSID is the widest form.
    state.ssid = [b'"'; 32];
    let mut out = [0u8; STATE_BYTES];
    let len = state.json(&mut out).expect("the worst case fits");
    assert!(len < STATE_BYTES, "state took {len} of {STATE_BYTES} B");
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
