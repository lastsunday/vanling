use super::*;
use crate::assets::WEB;
use crate::shared::intent::{BusinessIntent, WebIntent};
use crate::shared::snapshot::STATE_BYTES;
use iot_core::provision::PIECE_BYTES;
use iot_core::web::WebConfig;

const KEY: DeviceKey = DeviceKey::literal(b"ABCD1234");

fn context<'a>(setup: bool, state: Option<&'a WebState>) -> RequestFacts<'a> {
    RequestFacts {
        setup,
        key: KEY,
        name: b"vanling-1fc2",
        mac: [0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef],
        device: DeviceFacts {
            chip: "ESP32-S3",
            firmware: env!("CARGO_PKG_VERSION"),
            heap_total: 512 * 1024,
        },
        state,
        scan: None,
        scan_generation: 7,
        heap_free: 12_345,
        cert: None,
        web: WebConfig::DEFAULT,
        tls: true,
    }
}

fn get<'a>(path: &str, scratch: &'a mut [u8], context: &RequestFacts<'_>) -> Action<'a> {
    let raw: &'static [u8] = alloc::boxed::Box::leak(
        alloc::format!("GET {path} HTTP/1.1\r\nHost: 192.168.4.1\r\nAccept-Encoding: gzip\r\n\r\n")
            .into_bytes()
            .into_boxed_slice(),
    );
    let request = Request::parse(raw).expect("a request");
    route(&request, scratch, context)
}

fn status_of(action: Action<'_>) -> Status {
    match action {
        Action::Reply(reply) => reply.response.status,
        Action::Scan(response) => response.status,
    }
}

#[test]
fn hello_is_open_and_names_the_setup_host() {
    let mut scratch = [0u8; 1_024];
    let ctx = context(true, None);
    let Action::Reply(reply) = get("/api/v1/hello", &mut scratch, &ctx) else {
        panic!("hello is not a list");
    };
    let text = core::str::from_utf8(reply.response.body()).expect("ascii");
    assert!(text.contains("\"name\":\"vanling-1fc2\""), "{text}");
    assert!(text.contains("\"setup\":true"), "{text}");
    assert!(text.contains("\"mac\":\"02:1F:88:AB:CD:EF\""), "{text}");
    assert!(text.contains("\"chip\":\"ESP32-S3\""), "{text}");
    assert!(text.contains("\"fw\":\""), "{text}");
    assert!(text.contains("\"heapTotal\":524288"), "{text}");
}

#[test]
fn a_session_opens_only_on_the_access_point() {
    let mut scratch = [0u8; 1_024];
    let request = Request::parse(b"POST /api/v1/session HTTP/1.1\r\nContent-Length: 0\r\n\r\n")
        .expect("a request");
    let setup = context(true, None);
    match route(&request, &mut scratch, &setup) {
        Action::Reply(reply) => {
            assert_eq!(reply.response.status, Status::Ok);
            assert_eq!(
                core::str::from_utf8(reply.response.body()).expect("ascii"),
                "{\"key\":\"ABCD1234\"}"
            );
        }
        _ => panic!("a session is an answer"),
    }

    let lan = context(false, None);
    assert_eq!(
        status_of(route(&request, &mut scratch, &lan)),
        Status::Forbidden
    );
}

#[test]
fn a_typed_key_is_taken_only_on_the_setup_host_and_only_from_the_key_holder() {
    const BODY: &[u8] = b"{\"key\":\"abcd2345\"}";
    let raw: &'static [u8] =
        b"POST /api/v1/key HTTP/1.1\r\nX-Device-Key: ABCD1234\r\nContent-Length: 18\r\n\r\n{\"key\":\"abcd2345\"}";
    let request = Request::parse(raw).expect("a request");
    assert_eq!(request.body, BODY);

    let mut scratch = [0u8; 1_024];
    let setup = context(true, None);
    match route(&request, &mut scratch, &setup) {
        Action::Reply(reply) => {
            assert_eq!(reply.response.status, Status::Ok);
            assert_eq!(
                reply.intent,
                Some(BusinessIntent::Web(WebIntent::SetKey(DeviceKey::literal(
                    b"ABCD2345"
                ))))
            );
        }
        _ => panic!("a key is an answer"),
    }

    let lan = context(false, None);
    assert_eq!(
        status_of(route(&request, &mut scratch, &lan)),
        Status::Forbidden
    );

    let raw: &'static [u8] =
        b"POST /api/v1/key HTTP/1.1\r\nContent-Length: 18\r\n\r\n{\"key\":\"abcd2345\"}";
    let request = Request::parse(raw).expect("a request");
    assert_eq!(
        status_of(route(&request, &mut scratch, &setup)),
        Status::Unauthorized
    );
}

#[test]
fn the_web_switches_need_the_setup_host_and_the_key() {
    let mut scratch = [0u8; 1_024];
    let setup = context(true, None);
    let lan = context(false, None);

    assert_eq!(
        status_of(get("/api/v1/web", &mut scratch, &setup)),
        Status::Unauthorized
    );
    let raw: &'static [u8] = b"GET /api/v1/web HTTP/1.1\r\nX-Device-Key: ABCD1234\r\n\r\n";
    let request = Request::parse(raw).expect("a request");
    assert_eq!(
        status_of(route(&request, &mut scratch, &lan)),
        Status::Forbidden
    );
    match route(&request, &mut scratch, &setup) {
        Action::Reply(reply) => {
            assert_eq!(reply.response.status, Status::Ok);
            assert_eq!(
                core::str::from_utf8(reply.response.body()).expect("ascii"),
                r#"{"http":true,"https":true,"redirect":true,"tls":true}"#
            );
        }
        _ => panic!("the web settings are an answer"),
    }

    let post = |body: &str| -> &'static [u8] {
        alloc::boxed::Box::leak(
            alloc::format!(
                "POST /api/v1/web HTTP/1.1\r\nX-Device-Key: ABCD1234\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
            .into_boxed_slice(),
        )
    };
    let request =
        Request::parse(post(r#"{"http":true,"https":false,"redirect":true}"#)).expect("a request");
    match route(&request, &mut scratch, &setup) {
        Action::Reply(reply) => {
            assert_eq!(reply.response.status, Status::Ok);
            assert_eq!(
                reply.intent,
                Some(BusinessIntent::Web(WebIntent::SetWeb(
                    WebConfig::resolve(true, false, true).expect("http only")
                )))
            );
        }
        _ => panic!("the web settings are an answer"),
    }
    assert_eq!(
        status_of(route(&request, &mut scratch, &lan)),
        Status::Forbidden
    );

    for body in [
        r#"{"http":false,"https":false,"redirect":false}"#,
        r#"{"http":false,"https":false,"redirect":0}"#,
        r#"{"http":true,"https":true}"#,
    ] {
        let request = Request::parse(post(body)).expect("a request");
        assert_eq!(
            status_of(route(&request, &mut scratch, &setup)),
            Status::BadRequest,
            "{body}"
        );
    }
}

#[test]
fn a_no_tls_build_reports_and_accepts_http_only() {
    let mut scratch = [0u8; 1_024];
    let setup = RequestFacts {
        tls: false,
        web: WebConfig::DEFAULT,
        ..context(true, None)
    };
    let raw: &'static [u8] = b"GET /api/v1/web HTTP/1.1\r\nX-Device-Key: ABCD1234\r\n\r\n";
    let request = Request::parse(raw).expect("a request");
    match route(&request, &mut scratch, &setup) {
        Action::Reply(reply) => {
            assert_eq!(reply.response.status, Status::Ok);
            assert_eq!(
                core::str::from_utf8(reply.response.body()).expect("ascii"),
                r#"{"http":true,"https":false,"redirect":false,"tls":false}"#
            );
        }
        _ => panic!("the web settings are an answer"),
    }
    for (body, status) in [
        (
            r#"{"http":true,"https":false,"redirect":false}"#,
            Status::Ok,
        ),
        (
            r#"{"http":true,"https":true,"redirect":false}"#,
            Status::BadRequest,
        ),
        (
            r#"{"http":true,"https":true,"redirect":true}"#,
            Status::BadRequest,
        ),
        (
            r#"{"http":false,"https":true,"redirect":false}"#,
            Status::BadRequest,
        ),
    ] {
        let post: &'static [u8] = alloc::boxed::Box::leak(
            alloc::format!(
                "POST /api/v1/web HTTP/1.1\r\nX-Device-Key: ABCD1234\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
            .into_boxed_slice(),
        );
        let request = Request::parse(post).expect("a request");
        assert_eq!(
            status_of(route(&request, &mut scratch, &setup)),
            status,
            "{body}"
        );
    }
}

#[test]
fn the_state_needs_the_key_and_a_published_snapshot() {
    let mut scratch = [0u8; STATE_BYTES];
    let ctx = context(false, None);
    assert_eq!(
        status_of(get("/api/v1/state", &mut scratch, &ctx)),
        Status::Unauthorized
    );

    let state = WebState::default();
    let ctx = context(false, Some(&state));
    let request = Request::parse(b"GET /api/v1/state HTTP/1.1\r\nX-Device-Key: ABCD1234\r\n\r\n")
        .expect("a request");
    match route(&request, &mut scratch, &ctx) {
        Action::Reply(reply) => {
            assert_eq!(reply.response.status, Status::Ok);
            let text = core::str::from_utf8(reply.response.body()).expect("ascii");
            assert!(text.starts_with('{'), "{text}");
        }
        _ => panic!("the state is an answer"),
    }
}

#[test]
fn a_wrong_key_is_refused_and_the_scan_needs_the_setup_host() {
    let mut scratch = [0u8; 1_024];
    let state = WebState::default();
    let ctx = context(false, Some(&state));
    let request = Request::parse(b"GET /api/v1/state HTTP/1.1\r\nX-Device-Key: WRONG999\r\n\r\n")
        .expect("a request");
    assert_eq!(
        status_of(route(&request, &mut scratch, &ctx)),
        Status::Unauthorized
    );

    let request = Request::parse(b"GET /api/v1/scan HTTP/1.1\r\nX-Device-Key: ABCD1234\r\n\r\n")
        .expect("a request");
    assert_eq!(
        status_of(route(&request, &mut scratch, &ctx)),
        Status::ServiceUnavailable
    );
}

#[test]
fn an_action_body_becomes_the_device_verb_it_names() {
    let object =
        Object::parse(br#"{"op":"light","instance":1,"action":"toggle"}"#).expect("an object");
    let ctx = context(false, None);
    let effect = dispatch("light", &object, &ctx).expect("a light verb");
    assert_eq!(
        effect.intent,
        Some(BusinessIntent::Light {
            instance: 1,
            action: LightAction::TogglePower
        })
    );

    let object =
        Object::parse(br#"{"op":"network","action":"forget","ssid":"home"}"#).expect("an object");
    let effect = dispatch("network", &object, &ctx).expect("a network verb");
    assert!(matches!(
        effect.intent,
        Some(BusinessIntent::Network(NetworkIntent::Forget(_)))
    ));
}

#[test]
fn the_clock_action_carries_a_full_validated_calendar_time() {
    use crate::shared::model::CivilTime;

    let ctx = context(false, None);
    let body =
        br#"{"op":"clock","year":2026,"month":12,"date":30,"hour":23,"minute":59,"second":58}"#;
    let object = Object::parse(body).expect("an object");
    let verb = dispatch("clock", &object, &ctx).expect("a clock verb");
    assert_eq!(
        verb.intent,
        Some(BusinessIntent::System(SystemIntent::SetClock(CivilTime {
            year: 2026,
            month: 12,
            date: 30,
            hour: 15,
            minute: 59,
            second: 58,
        })))
    );

    for bad in [
        br#"{"op":"clock","year":2026,"month":2,"date":29,"hour":12,"minute":0,"second":0}"#
            .as_slice(),
        br#"{"op":"clock","year":2026,"month":13,"date":1,"hour":12,"minute":0,"second":0}"#,
        br#"{"op":"clock","year":2026,"month":12,"date":30,"hour":24,"minute":0,"second":0}"#,
        br#"{"op":"clock","year":2026,"month":12,"date":30,"hour":12,"minute":0,"second":60}"#,
        br#"{"op":"clock","year":2026,"month":12,"date":30,"hour":12,"minute":0}"#,
    ] {
        let object = Object::parse(bad).expect("an object");
        assert!(dispatch("clock", &object, &ctx).is_err(), "{body:?}");
    }

    let leap = Object::parse(
        br#"{"op":"clock","year":2024,"month":2,"date":29,"hour":0,"minute":0,"second":0}"#,
    )
    .expect("an object");
    assert!(dispatch("clock", &leap, &ctx).is_ok());
}

#[test]
fn cert_and_network_actions_nominate_their_services() {
    let ctx = context(false, None);
    let object =
        Object::parse(br#"{"op":"cert","action":"names","names":"dev.local,lab"}"#).unwrap();
    let mut names = CertNames::empty();
    names.set_from_text("dev.local,lab").unwrap();
    assert_eq!(
        dispatch("cert", &object, &ctx).expect("a cert verb").intent,
        Some(BusinessIntent::Certificate(CertificateIntent::SetNames(
            names
        )))
    );
    let object = Object::parse(br#"{"op":"cert","action":"regenerate"}"#).unwrap();
    assert_eq!(
        dispatch("cert", &object, &ctx).expect("a cert verb").intent,
        Some(BusinessIntent::Certificate(CertificateIntent::Regenerate))
    );

    let cases: [(&[u8], BusinessIntent); 4] = [
        (
            br#"{"op":"network","action":"join","ssid":"home","password":"secret"}"#,
            BusinessIntent::Network(NetworkIntent::Join(
                Credentials::from_text("home", "secret").unwrap(),
            )),
        ),
        (
            br#"{"op":"network","action":"leave"}"#,
            BusinessIntent::Network(NetworkIntent::Disconnect),
        ),
        (
            br#"{"op":"network","action":"forget","ssid":"home"}"#,
            BusinessIntent::Network(NetworkIntent::Forget(Ssid::from_octets(b"home"))),
        ),
        (
            br#"{"op":"network","action":"rescan"}"#,
            BusinessIntent::Network(NetworkIntent::Rescan),
        ),
    ];
    for (body, expected) in cases {
        let object = Object::parse(body).unwrap();
        assert_eq!(
            dispatch("network", &object, &ctx)
                .expect("a network verb")
                .intent,
            Some(expected)
        );
    }
    let join_no_password =
        Object::parse(br#"{"op":"network","action":"join","ssid":"open-network"}"#).unwrap();
    assert_eq!(
        dispatch("network", &join_no_password, &ctx)
            .expect("an open network needs no password")
            .intent,
        Some(BusinessIntent::Network(NetworkIntent::Join(
            Credentials::from_text("open-network", "").unwrap()
        )))
    );
    let too_long = Object::parse(
        br#"{"op":"network","action":"join","ssid":"this-ssid-is-far-too-long-for-the-radio","password":""}"#,
    )
    .unwrap();
    assert!(dispatch("network", &too_long, &ctx).is_err());
    let bad_name =
        Object::parse(br#"{"op":"cert","action":"names","names":"not a host!"}"#).unwrap();
    assert!(dispatch("cert", &bad_name, &ctx).is_err());
}

#[test]
fn the_certificate_read_comes_from_the_device_snapshot() {
    let mut scratch = [0u8; 1_024];
    let mut cert = CertInfo {
        fingerprint: [0xab; 32],
        names: CertNames::empty(),
    };
    cert.names.set_from_text("vanling.local").unwrap();
    let mut ctx = context(false, None);
    ctx.cert = Some(cert);
    let request = Request::parse(b"GET /api/v1/cert HTTP/1.1\r\nX-Device-Key: ABCD1234\r\n\r\n")
        .expect("a request");
    match route(&request, &mut scratch, &ctx) {
        Action::Reply(reply) => {
            assert_eq!(reply.response.status, Status::Ok);
            assert!(reply.intent.is_none());
            let text = core::str::from_utf8(reply.response.body()).expect("ascii");
            assert!(text.starts_with(r#"{"fingerprint":"AB:AB:"#), "{text}");
            assert!(text.ends_with(r#"","names":["vanling.local"]}"#), "{text}");
        }
        _ => panic!("the certificate is an answer"),
    }
    let ctx = context(false, None);
    assert_eq!(
        status_of(route(&request, &mut scratch, &ctx)),
        Status::ServiceUnavailable
    );
}

#[test]
fn web_pause_and_serve_work_on_every_board_but_stop_needs_local_recovery() {
    let mut headless = WebState::default();
    headless.roles = [2, 0];
    let ctx = context(false, Some(&headless));
    let cases = [
        ("serve", WebIntent::SetServing(true)),
        ("pause", WebIntent::Pause),
    ];
    for (action, expected) in cases {
        let raw = alloc::format!(r#"{{"op":"web","action":"{action}"}}"#);
        let object = Object::parse(raw.as_bytes()).expect("an object");
        let effect = dispatch("web", &object, &ctx).expect("a web verb");
        assert_eq!(effect.intent, Some(BusinessIntent::Web(expected)));
    }
    let stop = Object::parse(br#"{"op":"web","action":"stop"}"#).expect("an object");
    assert!(dispatch("web", &stop, &ctx).is_err());

    let mut screen = WebState::default();
    screen.roles = [1, 0];
    let ctx = context(false, Some(&screen));
    let effect = dispatch("web", &stop, &ctx).expect("a screen can hold stop");
    assert_eq!(
        effect.intent,
        Some(BusinessIntent::Web(WebIntent::SetServing(false)))
    );
    for body in [
        br#"{"op":"web"}"#.as_slice(),
        br#"{"op":"web","action":"reboot"}"#.as_slice(),
    ] {
        let object = Object::parse(body).expect("an object");
        assert!(dispatch("web", &object, &ctx).is_err());
    }
}

#[test]
fn web_config_updates_listeners_and_requires_a_supported_combination() {
    let ctx = context(false, None);
    let object = Object::parse(
        br#"{"op":"web","action":"config","http":false,"https":true,"redirect":true}"#,
    )
    .expect("an object");
    let effect = dispatch("web", &object, &ctx).expect("a web config verb");
    assert_eq!(
        effect.intent,
        Some(BusinessIntent::Web(WebIntent::SetWeb(WebConfig {
            http: false,
            https: true,
            redirect: false,
        })))
    );

    for body in [
        br#"{"op":"web","action":"config"}"#.as_slice(),
        br#"{"op":"web","action":"config","http":false,"https":false,"redirect":false}"#.as_slice(),
        br#"{"op":"web","action":"config","http":true,"https":"yes","redirect":false}"#.as_slice(),
    ] {
        let object = Object::parse(body).expect("an object");
        assert!(
            dispatch("web", &object, &ctx).is_err(),
            "{body:?} was taken"
        );
    }

    let mut no_tls = context(false, None);
    no_tls.tls = false;
    let https_only = Object::parse(
        br#"{"op":"web","action":"config","http":false,"https":true,"redirect":false}"#,
    )
    .expect("an object");
    assert!(dispatch("web", &https_only, &no_tls).is_err());
    let http_only = Object::parse(
        br#"{"op":"web","action":"config","http":true,"https":false,"redirect":false}"#,
    )
    .expect("an object");
    assert_eq!(
        dispatch("web", &http_only, &no_tls)
            .expect("http only")
            .intent,
        Some(BusinessIntent::Web(WebIntent::SetWeb(WebConfig::HTTP_ONLY)))
    );
}

#[test]
fn a_system_reboot_maps_to_the_system_intent_and_bad_actions_are_refused() {
    let ctx = context(false, None);
    let object = Object::parse(br#"{"op":"system","action":"reboot"}"#).expect("an object");
    let effect = dispatch("system", &object, &ctx).expect("a system verb");
    assert_eq!(
        effect.intent,
        Some(BusinessIntent::System(SystemIntent::Reboot))
    );

    for body in [
        br#"{"op":"system"}"#.as_slice(),
        br#"{"op":"system","action":"shutdown"}"#.as_slice(),
        br#"{"op":"system","action":"restart"}"#.as_slice(),
    ] {
        let object = Object::parse(body).expect("an object");
        assert!(
            dispatch("system", &object, &ctx).is_err(),
            "{body:?} was taken"
        );
    }
}

#[test]
fn a_playback_play_names_one_of_the_five_prompt_tones() {
    let ctx = context(false, None);
    for (name, sound) in [
        ("tap", Sound::Tap),
        ("notice", Sound::Notice),
        ("warn", Sound::Warn),
        ("error", Sound::Error),
        ("rise", Sound::Rise),
    ] {
        let body = alloc::format!(r#"{{"op":"playback","action":"play","sound":"{name}"}}"#);
        let object = Object::parse(body.as_bytes()).expect("an object");
        assert_eq!(
            dispatch("playback", &object, &ctx).expect(name).intent,
            Some(BusinessIntent::Playback(PlaybackAction::Play(sound))),
            "{name}"
        );
    }
    for body in [
        br#"{"op":"playback","action":"play"}"#.as_slice(),
        br#"{"op":"playback","action":"play","sound":"sweep"}"#.as_slice(),
        br#"{"op":"playback","action":"play","sound":"Tap"}"#.as_slice(),
        br#"{"op":"playback","action":"play","sound":"unknown"}"#.as_slice(),
        br#"{"op":"playback","action":"next"}"#.as_slice(),
    ] {
        let object = Object::parse(body).expect("an object");
        assert!(
            dispatch("playback", &object, &ctx).is_err(),
            "{body:?} was taken"
        );
    }
}

#[test]
fn a_broken_action_is_refused_by_name() {
    let ctx = context(false, None);
    for (op, body) in [
        ("light", br#"{"op":"light","action":"spin"}"#.as_slice()),
        ("playback", br#"{"op":"playback","action":"mute"}"#.as_slice()),
        ("recording", br#"{"op":"recording","action":"spin"}"#.as_slice()),
        ("recording", br#"{"op":"recording","action":"play"}"#.as_slice()),
        ("recording", br#"{"op":"recording","action":"delete","id":256}"#.as_slice()),
        (
            "network",
            br#"{"op":"network","action":"join","ssid":"this-ssid-is-far-too-long-for-the-radio","password":""}"#.as_slice(),
        ),
    ] {
        let object = Object::parse(body).expect("an object");
        assert!(dispatch(op, &object, &ctx).is_err(), "{body:?} was taken");
    }
}

#[test]
fn a_lamp_setting_is_absolute_and_keeps_its_effect() {
    let ctx = context(false, None);
    let object = Object::parse(
        br#"{"op":"lamp","instance":0,"mode":"breath","effect":3,"brightness":180,"hue":128,"saturation":0,"period":2400}"#,
    )
    .expect("an object");
    assert_eq!(
        dispatch("lamp", &object, &ctx).expect("a lamp verb").intent,
        Some(BusinessIntent::Light {
            instance: 0,
            action: LightAction::Configure(LightConfig {
                mode: LightMode::Breath,
                brightness: 180,
                hue: 128,
                saturation: Some(0),
                period_ms: 2_400,
                effect: Effect::Aurora,
            }),
        })
    );
}

#[test]
fn a_lamp_action_with_the_websocket_envelope_reaches_dispatch() {
    let ctx = context(false, None);
    let object = Object::parse(
        br#"{"t":"op","id":2,"op":"lamp","instance":0,"mode":"solid","brightness":77,"hue":0,"period":3000,"effect":3}"#,
    )
    .expect("an object");
    assert_eq!(
        dispatch("lamp", &object, &ctx).expect("a lamp verb").intent,
        Some(BusinessIntent::Light {
            instance: 0,
            action: LightAction::Configure(LightConfig {
                mode: LightMode::Solid,
                brightness: 77,
                hue: 0,
                saturation: None,
                period_ms: 3_000,
                effect: Effect::Aurora,
            }),
        })
    );
}

#[test]
fn a_glow_setting_carries_milliseconds() {
    let ctx = context(false, None);
    let object = Object::parse(
        br#"{"op":"glow","scope":2,"pattern":5,"period":3000,"hue":28,"saturation":0,"peak":0}"#,
    )
    .expect("an object");
    assert_eq!(
        dispatch("glow", &object, &ctx).expect("a glow verb").intent,
        Some(BusinessIntent::Lighting(LightingIntent::Configure(
            GlowConfig {
                scope: GlowScope::Everywhere,
                pattern: Effect::Pulse,
                period_ms: 3_000,
                hue: 28,
                saturation: Some(0),
                peak: 0,
            },
        )))
    );
}

#[test]
fn out_of_range_lamp_and_glow_values_are_refused() {
    let ctx = context(false, None);
    for (op, body) in [
        (
            "lamp",
            br#"{"op":"lamp","mode":"solid","brightness":256}"#.as_slice(),
        ),
        (
            "lamp",
            br#"{"op":"lamp","mode":"breath","period":499}"#.as_slice(),
        ),
        ("lamp", br#"{"op":"lamp","mode":"spin"}"#.as_slice()),
        (
            "lamp",
            br#"{"op":"lamp","mode":"breath","effect":12}"#.as_slice(),
        ),
        (
            "lamp",
            br#"{"op":"lamp","mode":"solid","saturation":256}"#.as_slice(),
        ),
        ("glow", br#"{"op":"glow","scope":3,"pattern":1}"#.as_slice()),
        (
            "glow",
            br#"{"op":"glow","scope":1,"pattern":12}"#.as_slice(),
        ),
        (
            "glow",
            br#"{"op":"glow","scope":1,"pattern":1,"period":5001}"#.as_slice(),
        ),
        (
            "glow",
            br#"{"op":"glow","scope":1,"pattern":1,"saturation":256}"#.as_slice(),
        ),
    ] {
        let object = Object::parse(body).expect("an object");
        assert!(dispatch(op, &object, &ctx).is_err(), "{body:?} was taken");
    }
}

#[test]
fn the_setup_host_redirects_a_captive_probe() {
    let mut scratch = [0u8; 1_024];
    let ctx = context(true, None);
    if WEB.is_none() {
        return;
    }
    for path in ["/generate_204", "/hotspot-detect.html", "/deep/route"] {
        let Action::Reply(reply) = get(path, &mut scratch, &ctx) else {
            panic!("{path} is an answer");
        };
        assert_eq!(reply.response.status, Status::Redirect, "{path}");
        assert_eq!(reply.response.location, Some(BASE_URL), "{path}");
        assert!(!reply.response.body().is_empty(), "{path}");
    }
}

#[test]
fn the_setup_host_serves_the_setup_entry() {
    let Some(bundle) = WEB.as_ref() else {
        return;
    };
    let Some(setup) = bundle.file("/setup.html") else {
        panic!("the setup entry is missing; rebuild iot-ui");
    };
    let mut scratch = [0u8; 1_024];
    let ctx = context(true, None);
    let Action::Reply(reply) = get("/", &mut scratch, &ctx) else {
        panic!("the root is an answer");
    };
    assert_eq!(reply.response.status, Status::Ok);
    assert_eq!(reply.response.content_type, "text/html; charset=utf-8");
    assert_eq!(reply.response.content_encoding, Some("gzip"));
    assert_eq!(
        reply.response.body(),
        setup.gzip.expect("the setup entry is gzip")
    );
}

#[test]
fn the_station_serves_the_spa_for_unknown_paths() {
    let mut scratch = [0u8; 1_024];
    let ctx = context(false, None);
    if WEB.is_some() {
        for path in ["/", "/deep/route", "/no-such-page"] {
            let Action::Reply(reply) = get(path, &mut scratch, &ctx) else {
                panic!("{path} is an answer");
            };
            assert_eq!(reply.response.status, Status::Ok, "{path}");
            assert_eq!(reply.response.content_type, "text/html; charset=utf-8");
            assert_eq!(reply.response.content_encoding, Some("gzip"));
            assert!(!reply.response.body().is_empty());
        }
        let Action::Reply(reply) = get("/assets/nope.js", &mut scratch, &ctx) else {
            panic!("a missing asset is an answer");
        };
        assert_eq!(reply.response.status, Status::NotFound);
    } else {
        let Action::Reply(reply) = get("/", &mut scratch, &ctx) else {
            panic!("the root is an answer");
        };
        assert_eq!(reply.response.status, Status::ServiceUnavailable);
    }

    let Action::Reply(reply) = get("/favicon.ico", &mut scratch, &ctx) else {
        panic!("the icon is an answer");
    };
    assert_eq!(reply.response.status, Status::NoContent);
}

#[test]
fn every_api_answer_head_fits_the_piece_buffer() {
    let mut scratch = [0u8; 1_024];
    let state = WebState::default();
    let ctx = context(true, Some(&state));
    for path in ["/api/v1/hello", "/api/v1/state", "/api/v1/scan"] {
        let Action::Reply(reply) = get(path, &mut scratch, &ctx) else {
            continue;
        };
        let mut head = [0u8; PIECE_BYTES];
        assert!(
            reply.response.write_head(&mut head, false).is_some(),
            "{path} does not fit"
        );
    }
}

#[test]
fn the_manifest_follows_the_board_capabilities_and_keeps_assets_optional() {
    let mut state = WebState::default();
    state.roles[0] = 2;
    state.backed = 1 | 2 | 4 | 8 | 16 | 32 | 64;
    let mut out = [0u8; 2_048];
    let mut sink = Bounded::new(&mut out);
    assert!(write_manifest(&mut sink, Some(&state)));
    let len = sink.written();
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(
        text.starts_with(r#"{"api":"/api/v1/manifest","version":1,"modules":["#),
        "{text}"
    );
    for ty in [
        "system",
        "network",
        "lights",
        "motion",
        "audio",
        "playback",
        "camera",
        "recording",
        "files",
    ] {
        assert!(
            text.contains(&format!(r#""type":"{ty}""#)),
            "{ty} missing from {text}"
        );
    }
    assert!(
        text.contains(
            r#"{"type":"lights","instance":0,"version":"1.0","fields":["roles","lights"],"groups":["rgb"],"actions":["light","lamp"]}"#
        ),
        "{text}"
    );
    assert!(
        !text.contains(r#""type":"display""#),
        "a lamp-only board has no screen controls: {text}"
    );
    assert!(text.contains(r#""assets":["/ws/video"]"#), "{text}");
    assert!(text.contains(r#""groups":["media"]"#), "{text}");
    assert!(
        text.contains(
            r#""actions":["page","settings","cert","reboot","web","web-config","clock","timezone","sntp","sntp-sync","pcf-channel","pcf-preset","log-config"]"#
        ),
        "{text}"
    );
    assert!(
        text.contains(
            r#"{"type":"recording","instance":0,"version":"1.0","fields":["recordings"],"groups":["media"],"actions":["recording"]}"#
        ),
        "{text}"
    );
    assert!(
        text.contains(
            r#"{"type":"files","instance":0,"version":"1.0","fields":["backed","sensors","local_media"],"groups":["files"],"actions":["files"]}"#
        ),
        "{text}"
    );

    let mut screen = WebState::default();
    screen.roles[0] = 1;
    let mut screen_out = [0u8; 2_048];
    let mut sink = Bounded::new(&mut screen_out);
    assert!(write_manifest(&mut sink, Some(&screen)));
    let len = sink.written();
    let screen_text = core::str::from_utf8(&screen_out[..len]).expect("ascii");
    assert!(
        screen_text.contains(
            r#"{"type":"display","instance":0,"version":"1.0","fields":["page","roles","display","backlight","glow"],"groups":["display"],"actions":["page","display","lighting","glow"]}"#
        ),
        "{screen_text}"
    );
    assert!(
        !screen_text.contains(r#""type":"lights""#),
        "a screen-only board has no lamp controls: {screen_text}"
    );

    let mut bare = [0u8; 2_048];
    let mut sink = Bounded::new(&mut bare);
    assert!(write_manifest(&mut sink, None));
    let len = sink.written();
    let text = core::str::from_utf8(&bare[..len]).expect("ascii");
    assert!(text.contains(r#""type":"system""#), "{text}");
    assert!(!text.contains(r#""type":"display""#), "{text}");
    assert!(!text.contains(r#""type":"lights""#), "{text}");
    if cfg!(feature = "wifi") {
        assert!(text.contains(r#""type":"network""#), "{text}");
    }
}

#[test]
fn remote_entries_follow_compiled_support_and_ignore_panel_presence() {
    let mut state = WebState::default();
    state.roles[0] = 2;
    state.display.panel_present = false;
    let mut out = [0u8; 4_096];
    let mut sink = Bounded::new(&mut out);
    assert!(write_manifest(&mut sink, Some(&state)));
    let len = sink.written();
    let text = core::str::from_utf8(&out[..len]).expect("ascii");
    assert!(text.contains(r#""type":"lights""#), "{text}");
    assert!(!text.contains(r#""type":"display""#), "{text}");
    for (ty, asset) in [
        ("remote-mirror", "/ws/mirror"),
        ("remote-scene", "/ws/scene"),
    ] {
        if !cfg!(feature = "remote") {
            assert!(
                !text.contains(&format!(r#""type":"{ty}""#)),
                "{ty} leaked into {text}"
            );
            continue;
        }
        let mirror_supported = ty != "remote-mirror" || cfg!(feature = "raster");
        if !mirror_supported {
            assert!(
                !text.contains(&format!(r#""type":"{ty}""#)),
                "{ty} leaked into {text}"
            );
            continue;
        }
        let expected = format!(
            r#"{{"type":"{ty}","instance":0,"version":"1.0","fields":["screen"],"groups":["remote"],"actions":[],"assets":["{asset}"]}}"#
        );
        assert!(text.contains(&expected), "{ty} missing from {text}");
    }

    let mut attached = WebState::default();
    attached.roles[0] = 1;
    attached.display.panel_present = true;
    let mut out = [0u8; 4_096];
    let mut sink = Bounded::new(&mut out);
    assert!(write_manifest(&mut sink, Some(&attached)));
    let len = sink.written();
    let with_panel = core::str::from_utf8(&out[..len]).expect("ascii");
    assert_eq!(
        with_panel.contains(r#""type":"remote-scene""#),
        text.contains(r#""type":"remote-scene""#)
    );
}

#[test]
fn display_actions_map_to_the_display_intent() {
    use crate::shared::intent::DisplayIntent;
    use crate::shared::model::DisplayPolicy;

    let ctx = context(false, None);
    for (body, policy) in [
        (
            br#"{"op":"display","action":"policy","policy":"sync"}"#.as_slice(),
            DisplayPolicy::Sync,
        ),
        (
            br#"{"op":"display","action":"policy","policy":"remoteOnly"}"#.as_slice(),
            DisplayPolicy::RemoteOnly,
        ),
    ] {
        let object = Object::parse(body).expect("an object");
        let verb = dispatch("display", &object, &ctx).expect("a display verb");
        assert_eq!(
            verb.intent,
            Some(BusinessIntent::Display(DisplayIntent::SetPolicy(policy)))
        );
        assert!(verb.download.is_none());
    }
    let bad = Object::parse(br#"{"op":"display","action":"policy","policy":"dim"}"#).unwrap();
    assert!(dispatch("display", &bad, &ctx).is_err());
    let bad_action =
        Object::parse(br#"{"op":"display","action":"other","policy":"sync"}"#).unwrap();
    assert!(dispatch("display", &bad_action, &ctx).is_err());
}

#[cfg(feature = "remote")]
#[test]
fn the_removed_screen_ticket_http_route_is_not_found() {
    let mut scratch = [0u8; 256];
    let raw: &'static [u8] = b"POST /api/v1/screen/ticket HTTP/1.1\r\nX-Device-Key: ABCD1234\r\nContent-Length: 15\r\n\r\n{\"screen_id\":0}";
    let request = Request::parse(raw).expect("a request");
    let ctx = context(false, None);
    assert_eq!(
        status_of(route(&request, &mut scratch, &ctx)),
        Status::NotFound
    );
    let raw: &'static [u8] =
        b"POST /api/v1/screen/ticket HTTP/1.1\r\nContent-Length: 15\r\n\r\n{\"screen_id\":0}";
    let request = Request::parse(raw).expect("a request");
    assert_eq!(
        status_of(route(&request, &mut scratch, &ctx)),
        Status::Unauthorized
    );
}

#[test]
fn the_timezone_action_validates_fixed_offsets_and_clock_uses_state_timezone() {
    let object = Object::parse(br#"{"op":"timezone","minutes":-300}"#).expect("an object");
    let ctx = context(false, None);
    let verb = dispatch("timezone", &object, &ctx).expect("a timezone verb");
    assert_eq!(
        verb.intent,
        Some(BusinessIntent::System(SystemIntent::SetTimezone(
            crate::shared::model::UtcOffset::from_minutes(-300).expect("valid")
        )))
    );
    for bad in [
        br#"{"op":"timezone","minutes":855}"#.as_slice(),
        br#"{"op":"timezone","minutes":-735}"#,
        br#"{"op":"timezone","minutes":61}"#,
        br#"{"op":"timezone","minutes":31}"#,
        br#"{"op":"timezone"}"#,
    ] {
        let object = Object::parse(bad).expect("an object");
        assert!(dispatch("timezone", &object, &ctx).is_err());
    }

    let mut state = WebState::default();
    state.timezone = crate::shared::model::UtcOffset::from_minutes(-300).expect("valid");
    let ctx = context(false, Some(&state));
    let body =
        br#"{"op":"clock","year":2026,"month":12,"date":30,"hour":19,"minute":59,"second":58}"#;
    let object = Object::parse(body).expect("an object");
    let verb = dispatch("clock", &object, &ctx).expect("a clock verb");
    assert_eq!(
        verb.intent,
        Some(BusinessIntent::System(SystemIntent::SetClock(
            crate::shared::model::CivilTime {
                year: 2026,
                month: 12,
                date: 31,
                hour: 0,
                minute: 59,
                second: 58,
            }
        )))
    );
}

#[test]
fn the_sntp_actions_validate_the_server_and_trigger_manual_sync() {
    let ctx = context(false, None);
    let object =
        Object::parse(br#"{"op":"sntp","server":" Time.Cloudflare.COM "}"#).expect("an object");
    let verb = dispatch("sntp", &object, &ctx).expect("an sntp verb");
    assert_eq!(
        verb.intent,
        Some(BusinessIntent::System(SystemIntent::SetSntpServer(
            crate::shared::model::SntpServer::from_text("time.cloudflare.com").expect("valid")
        )))
    );
    for bad in [
        br#"{"op":"sntp"}"#.as_slice(),
        br#"{"op":"sntp","server":""}"#,
        br#"{"op":"sntp","server":"bad..host"}"#,
        br#"{"op":"sntp","server":"2001:db8::1"}"#,
    ] {
        let object = Object::parse(bad).expect("an object");
        assert!(dispatch("sntp", &object, &ctx).is_err(), "{bad:?}");
    }
    let object = Object::parse(br#"{"op":"sntp-sync"}"#).expect("an object");
    let verb = dispatch("sntp-sync", &object, &ctx).expect("a sync verb");
    assert_eq!(
        verb.intent,
        Some(BusinessIntent::System(SystemIntent::SyncSntp))
    );
}

#[test]
fn pcf_actions_validate_address_channel_kind_and_preset() {
    let ctx = context(false, None);
    for bad in [
        br#"{"op":"pcf-channel","address":71,"channel":0,"kind":1}"#.as_slice(),
        br#"{"op":"pcf-channel","address":80,"channel":0,"kind":1}"#,
        br#"{"op":"pcf-channel","address":72,"channel":4,"kind":1}"#,
        br#"{"op":"pcf-channel","address":72,"channel":0,"kind":5}"#,
        br#"{"op":"pcf-channel","address":72,"channel":0}"#,
        br#"{"op":"pcf-preset","address":71,"preset":1}"#,
        br#"{"op":"pcf-preset","address":72,"preset":3}"#,
        br#"{"op":"pcf-preset","address":72}"#,
    ] {
        let object = Object::parse(bad).expect("an object");
        let op = object.str("op").expect("an op");
        assert!(dispatch(op, &object, &ctx).is_err(), "{bad:?}");
    }

    let mut state = WebState::default();
    let object =
        Object::parse(br#"{"op":"pcf-preset","address":72,"preset":1}"#).expect("an object");
    let verb =
        dispatch("pcf-preset", &object, &context(false, Some(&state))).expect("a preset verb");
    let Some(BusinessIntent::System(SystemIntent::SetPcfConfig(config))) = verb.intent else {
        panic!("expected a PCF config intent");
    };
    assert_eq!(config.preset(0x48), crate::shared::model::PcfPreset::Yl40);
    state.pcf_config = config;

    let object = Object::parse(br#"{"op":"pcf-channel","address":72,"channel":2,"kind":2}"#)
        .expect("an object");
    let verb =
        dispatch("pcf-channel", &object, &context(false, Some(&state))).expect("a channel verb");
    let Some(BusinessIntent::System(SystemIntent::SetPcfConfig(config))) = verb.intent else {
        panic!("expected a PCF config intent");
    };
    assert_eq!(config.preset(0x48), crate::shared::model::PcfPreset::Custom);
    assert_eq!(
        config.channel(0x48, 2),
        Some(crate::shared::model::PcfChannelKind::Ldr)
    );
    assert_eq!(
        config.channel(0x48, 0),
        Some(crate::shared::model::PcfChannelKind::Ldr),
        "the route edits the channel it names and keeps the rest"
    );
}

#[test]
fn the_log_config_action_validates_ranges_and_carries_all_fields() {
    use crate::shared::model::LogConfig;

    let ctx = context(false, None);
    let object = Object::parse(
        br#"{"op":"log-config","enabled":false,"flush_secs":30,"segment_bytes":131072,"total_bytes":1048576,"retention_days":7}"#,
    )
    .expect("an object");
    let verb = dispatch("log-config", &object, &ctx).expect("a log config verb");
    assert_eq!(
        verb.intent,
        Some(BusinessIntent::System(SystemIntent::SetLogConfig(
            LogConfig {
                enabled: false,
                flush_interval_secs: 30,
                segment_bytes: 131_072,
                total_bytes: 1_048_576,
                retention_days: 7,
            }
        )))
    );
    let legacy = Object::parse(
        br#"{"op":"log-config","flush_secs":30,"segment_bytes":131072,"total_bytes":1048576,"retention_days":7}"#,
    )
    .expect("an object");
    assert_eq!(
        dispatch("log-config", &legacy, &ctx)
            .expect("legacy payload")
            .intent,
        Some(BusinessIntent::System(SystemIntent::SetLogConfig(
            LogConfig {
                enabled: true,
                flush_interval_secs: 30,
                segment_bytes: 131_072,
                total_bytes: 1_048_576,
                retention_days: 7,
            }
        )))
    );

    for bad in [
        br#"{"op":"log-config","flush_secs":4,"segment_bytes":131072,"total_bytes":1048576,"retention_days":7}"#.as_slice(),
        br#"{"op":"log-config","flush_secs":30,"segment_bytes":1024,"total_bytes":1048576,"retention_days":7}"#,
        br#"{"op":"log-config","flush_secs":30,"segment_bytes":131072,"total_bytes":1024,"retention_days":7}"#,
        br#"{"op":"log-config","flush_secs":30,"segment_bytes":2097152,"total_bytes":1048576,"retention_days":7}"#,
        br#"{"op":"log-config","flush_secs":30,"segment_bytes":131072,"total_bytes":1048576,"retention_days":0}"#,
        br#"{"op":"log-config","flush_secs":30,"segment_bytes":131072,"total_bytes":1048576}"#,
    ] {
        let object = Object::parse(bad).expect("an object");
        assert!(dispatch("log-config", &object, &ctx).is_err(), "{bad:?}");
    }
}

#[test]
fn the_manifest_refuses_a_buffer_that_cannot_hold_it() {
    let mut tiny = [0u8; 24];
    let mut sink = Bounded::new(&mut tiny);
    assert!(!write_manifest(&mut sink, None));
}

#[test]
fn recording_actions_map_to_their_intents_and_download_id() {
    let ctx = context(false, None);
    for (body, expected) in [
        (
            r#"{"op":"recording","action":"start"}"#.as_bytes(),
            RecordingIntent::Start,
        ),
        (
            r#"{"op":"recording","action":"stop"}"#.as_bytes(),
            RecordingIntent::Stop,
        ),
        (
            r#"{"op":"recording","action":"refresh"}"#.as_bytes(),
            RecordingIntent::Refresh,
        ),
        (
            r#"{"op":"recording","action":"stopPlay"}"#.as_bytes(),
            RecordingIntent::StopPlay,
        ),
        (
            r#"{"op":"recording","action":"play","id":4}"#.as_bytes(),
            RecordingIntent::Play(4),
        ),
        (
            r#"{"op":"recording","action":"delete","id":9}"#.as_bytes(),
            RecordingIntent::Delete(9),
        ),
    ] {
        let object = Object::parse(body).expect("an object");
        let verb = dispatch("recording", &object, &ctx).expect("a recording verb");
        assert_eq!(verb.intent, Some(BusinessIntent::Recording(expected)));
        assert!(verb.download.is_none());
    }
}

#[test]
fn recording_download_is_a_read_with_no_intent() {
    let ctx = context(false, None);
    let object = Object::parse(br#"{"op":"recording","action":"download","id":7}"#).unwrap();
    let verb = dispatch("recording", &object, &ctx).expect("a recording verb");
    assert!(verb.intent.is_none());
    assert_eq!(verb.download, Some(7));
}
