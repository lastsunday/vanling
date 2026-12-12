//! What a request means: the SPA's files and the API the page polls.

use iot_core::drivers::network::{ApList, Credentials, Ssid};
use iot_core::web::asset;
use iot_core::web::http::{Method, Request, Response, Status};
use iot_core::web::json::{Object, push_field, push_string};
use iot_core::web::key::DeviceKey;
use iot_core::web::wire::{Bounded, Sink, push_usize};

use crate::shared::intent::{
    AudioIntent, BusinessIntent, LightAction, LightingControl, LightingIntent, NavigationIntent,
    PlaybackAction, SettingsIntent,
};
use crate::shared::route::PageId;
use crate::shared::snapshot::WebState;
use crate::shared::ui::foundation::tag::Tag;
use crate::state::NetworkCommand;

pub struct Reply<'a> {
    pub response: Response<'a>,
    /// Queued on the intent bus before the answer; the coordinator applies it later.
    pub intent: Option<BusinessIntent>,
    /// Handed straight to the link; the panel's own verbs reach it the same way.
    pub network: Option<NetworkCommand>,
}

/// One answer per request, kept on the stack; the largest arm is a whole response.
#[allow(clippy::large_enum_variant)]
pub enum Action<'a> {
    Reply(Reply<'a>),
    /// Body left for the caller to write, row by row.
    Scan(Response<'static>),
}

pub struct RequestFacts<'a> {
    pub setup: bool,
    pub key: DeviceKey,
    pub name: &'a [u8],
    pub mac: [u8; 6],
    pub state: Option<&'a WebState>,
    pub scan: Option<&'a ApList>,
    pub scan_generation: u32,
    pub heap_free: usize,
}

const API: &str = "/api/v1/";

pub fn route<'a>(
    request: &Request<'a>,
    scratch: &'a mut [u8],
    context: &RequestFacts<'_>,
) -> Action<'a> {
    if let Some(path) = request.path.strip_prefix(API) {
        return api(request, path, scratch, context);
    }
    if request.method == Method::Get && request.path == "/favicon.ico" {
        return reply(Response::no_content());
    }

    match &crate::assets::WEB {
        Some(bundle) => {
            // The access point's entry is the small setup page; the LAN keeps the console.
            let entry = if context.setup {
                bundle.file("/setup.html").unwrap_or(&bundle.index)
            } else {
                &bundle.index
            };
            match bundle.file(request.path) {
                Some(asset) if asset.path == "/" => Action::Reply(Reply {
                    response: asset::respond(entry, request.accepts_gzip()),
                    intent: None,
                    network: None,
                }),
                Some(asset) => Action::Reply(Reply {
                    response: asset::respond(asset, request.accepts_gzip()),
                    intent: None,
                    network: None,
                }),
                // A captive probe asks for another host's path; a 200 entry there reads as "no portal".
                None if request.method == Method::Get
                    && !request.path.starts_with("/assets/")
                    && context.setup =>
                {
                    reply(Response::redirect(iot_core::provision::BASE_URL))
                }
                // Hash routing needs the entry document for any path the bundle does not carry.
                None if request.method == Method::Get && !request.path.starts_with("/assets/") => {
                    Action::Reply(Reply {
                        response: asset::respond(entry, request.accepts_gzip()),
                        intent: None,
                        network: None,
                    })
                }
                None => Action::Reply(Reply {
                    response: asset::not_found(),
                    intent: None,
                    network: None,
                }),
            }
        }
        None => reply(Response::plain(
            Status::ServiceUnavailable,
            "this build carries no page",
        )),
    }
}

fn api<'a>(
    request: &Request<'a>,
    path: &str,
    scratch: &'a mut [u8],
    context: &RequestFacts<'_>,
) -> Action<'a> {
    match (request.method, path) {
        (Method::Get, "hello") => json(scratch, |out| hello(out, context)),
        (Method::Post, "session") => {
            if !context.setup {
                return reply(Response::plain(
                    Status::Forbidden,
                    "a session is only opened on the setup access point",
                ));
            }
            json(scratch, |out| session(out, context))
        }
        _ if !authorized(request, context) => {
            reply(Response::plain(Status::Unauthorized, "send X-Device-Key"))
        }
        // Kept behind the current key and the setup host: whoever can name the network can
        // also name the key, and no further window exists on the LAN.
        (Method::Post, "key") => {
            if !context.setup {
                return reply(Response::plain(
                    Status::Forbidden,
                    "the key is only set on the setup access point",
                ));
            }
            let Some(object) = Object::parse(request.body) else {
                return reply(Response::plain(
                    Status::BadRequest,
                    "a JSON object is required",
                ));
            };
            let Some(key) = object.str("key").and_then(DeviceKey::from_text) else {
                return reply(Response::plain(
                    Status::BadRequest,
                    "the key is eight characters A-Z and 2-7",
                ));
            };
            Action::Reply(Reply {
                response: Response::json(b"{\"ok\":true}"),
                intent: None,
                network: Some(NetworkCommand::SetKey(key)),
            })
        }
        (Method::Get, "state") => {
            let Some(state) = context.state else {
                return reply(Response::unavailable());
            };
            match state.json(scratch) {
                Some(len) => Action::Reply(Reply {
                    response: Response::json(&scratch[..len]),
                    intent: None,
                    network: None,
                }),
                None => reply(Response::plain(
                    Status::ServiceUnavailable,
                    "the state did not fit",
                )),
            }
        }
        (Method::Get, "scan") => {
            if !context.setup {
                return reply(Response::plain(
                    Status::ServiceUnavailable,
                    "no scan on this host",
                ));
            }
            match context.scan {
                Some(list) => Action::Scan(Response {
                    generation: Some(context.scan_generation),
                    ..Response::json_list(iot_core::provision::scan::scan_json_len(list))
                }),
                None => reply(Response::unavailable()),
            }
        }
        (Method::Post, "action") => action(request, context),
        _ => reply(Response::plain(Status::NotFound, "no such route")),
    }
}

fn authorized(request: &Request<'_>, context: &RequestFacts<'_>) -> bool {
    context
        .key
        .matches(request.header("x-device-key").unwrap_or(""))
}

/// A document that does not fit is refused, not truncated.
fn json<'a>(scratch: &'a mut [u8], write: impl FnOnce(&mut Bounded<'_>) -> usize) -> Action<'a> {
    let len = {
        let mut out = Bounded::new(scratch);
        write(&mut out)
    };
    if len == 0 {
        return reply(Response::plain(
            Status::ServiceUnavailable,
            "the state did not fit",
        ));
    }
    Action::Reply(Reply {
        response: Response::json(&scratch[..len]),
        intent: None,
        network: None,
    })
}

fn hello(out: &mut Bounded<'_>, context: &RequestFacts<'_>) -> usize {
    let mut comma = false;
    let written = out.write(b"{")
        && push_field(out, &mut comma, "name")
        && push_string(out, context.name)
        && push_field(out, &mut comma, "mac")
        && out.write(b"\"")
        && iot_core::web::json::push_bssid(out, context.mac)
        && out.write(b"\"")
        && push_field(out, &mut comma, "setup")
        && out.write(if context.setup { b"true" } else { b"false" })
        && push_field(out, &mut comma, "key")
        && out.write(b"true")
        && push_field(out, &mut comma, "heap")
        && push_usize(out, context.heap_free)
        && out.write(b"}");
    if written { out.written() } else { 0 }
}

fn session(out: &mut Bounded<'_>, context: &RequestFacts<'_>) -> usize {
    let mut comma = false;
    let written = out.write(b"{")
        && push_field(out, &mut comma, "key")
        && out.write(b"\"")
        && out.write(context.key.as_str().as_bytes())
        && out.write(b"\"")
        && out.write(b"}");
    if written { out.written() } else { 0 }
}

fn action<'a>(request: &Request<'a>, context: &RequestFacts<'_>) -> Action<'a> {
    let Some(object) = Object::parse(request.body) else {
        return reply(Response::plain(
            Status::BadRequest,
            "a JSON object is required",
        ));
    };
    let Some(op) = object.str("op") else {
        return reply(Response::plain(Status::BadRequest, "no op"));
    };
    match dispatch(op, &object, context) {
        Ok(effect) => Action::Reply(Reply {
            response: Response::json(b"{\"ok\":true}"),
            intent: effect.intent,
            network: effect.network,
        }),
        Err(reason) => reply(Response::plain(Status::BadRequest, reason)),
    }
}

struct Effect {
    intent: Option<BusinessIntent>,
    network: Option<NetworkCommand>,
}

fn dispatch(op: &str, object: &Object, context: &RequestFacts<'_>) -> Result<Effect, &'static str> {
    match op {
        "light" => {
            let instance = instance(object)?;
            let action = match object.str("action") {
                Some("cycle") => LightAction::Cycle,
                Some("step") => LightAction::Step,
                Some("toggle") => LightAction::TogglePower,
                Some("next_color") => LightAction::NextColor { forward: true },
                Some("prev_color") => LightAction::NextColor { forward: false },
                Some("brightness_up") => LightAction::Brightness { up: true },
                Some("brightness_down") => LightAction::Brightness { up: false },
                Some("next_effect") => LightAction::NextEffect,
                _ => return Err("no light action"),
            };
            Ok(Effect {
                intent: Some(BusinessIntent::Light { instance, action }),
                network: None,
            })
        }
        "lighting" => {
            let tag = object.int("control").ok_or("no control")?;
            let control =
                LightingControl::from_tag(tag as u16).ok_or("that control does not exist")?;
            let pct = percent(object)?;
            Ok(Effect {
                intent: Some(BusinessIntent::Lighting(LightingIntent::Tap {
                    control,
                    pct,
                })),
                network: None,
            })
        }
        "page" => {
            let path = object.str("path").ok_or("no page path")?;
            let page = PageId::from_path(path).ok_or("that page does not exist")?;
            Ok(Effect {
                intent: Some(BusinessIntent::Navigation(NavigationIntent::Go(
                    page.code(),
                ))),
                network: None,
            })
        }
        "audio" => {
            let intent = match object.str("action") {
                Some("start") => AudioIntent::Start,
                Some("stop") => AudioIntent::Stop,
                _ => return Err("no audio action"),
            };
            Ok(Effect {
                intent: Some(BusinessIntent::Audio(intent)),
                network: None,
            })
        }
        "playback" => match object.str("action") {
            Some("next") => Ok(Effect {
                intent: Some(BusinessIntent::Playback(PlaybackAction::Next)),
                network: None,
            }),
            Some("mute") => Ok(Effect {
                intent: Some(BusinessIntent::Playback(PlaybackAction::SetMuted(
                    object.bool("muted").ok_or("no muted value")?,
                ))),
                network: None,
            }),
            _ => Err("no playback action"),
        },
        "settings" => {
            let mut intent = None;
            if let Some(lang) = object.str("lang") {
                let lang = crate::shared::i18n::Lang::from_name(lang).ok_or("no such language")?;
                intent = Some(BusinessIntent::Settings(SettingsIntent::SetLang { lang }));
            }
            if let Some(theme) = object.str("theme") {
                let theme = match theme {
                    "dark" => iot_core::ui::ThemeId::Dark,
                    "light" => iot_core::ui::ThemeId::Light,
                    _ => return Err("no such theme"),
                };
                intent = Some(BusinessIntent::Settings(SettingsIntent::SetTheme { theme }));
            }
            Ok(Effect {
                intent,
                network: None,
            })
        }
        "network" => network(object, context),
        _ => Err("no such op"),
    }
}

fn network(object: &Object, _context: &RequestFacts<'_>) -> Result<Effect, &'static str> {
    let action = object.str("action").ok_or("no network action")?;
    let command = match action {
        "join" => {
            let ssid = object.str("ssid").ok_or("no ssid")?;
            let password = object.str("password").unwrap_or("");
            let credentials = Credentials::from_text(ssid, password)
                .map_err(|_| "the radio refuses that network")?;
            NetworkCommand::Join(iot_core::drivers::network::JoinRequest::Typed(credentials))
        }
        "leave" => NetworkCommand::Leave,
        "forget" => {
            let ssid = object.str("ssid").ok_or("no ssid")?;
            NetworkCommand::Forget(Ssid::from_octets(ssid.as_bytes()))
        }
        "rescan" => NetworkCommand::ScanNow,
        _ => return Err("no such network action"),
    };
    Ok(Effect {
        intent: None,
        network: Some(command),
    })
}

fn instance(object: &Object) -> Result<u8, &'static str> {
    let instance = object.int("instance").unwrap_or(0);
    u8::try_from(instance)
        .ok()
        .filter(|instance| usize::from(*instance) < crate::shared::model::MAX_LIGHTS)
        .ok_or("no such light")
}

fn percent(object: &Object) -> Result<u8, &'static str> {
    let pct = object.int("pct").ok_or("no pct")?;
    u8::try_from(pct)
        .ok()
        .filter(|pct| *pct <= 100)
        .ok_or("pct is 0..100")
}

fn reply<'a>(response: Response<'a>) -> Action<'a> {
    Action::Reply(Reply {
        response,
        intent: None,
        network: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: DeviceKey = DeviceKey::literal(b"ABCD1234");

    fn context<'a>(setup: bool, state: Option<&'a WebState>) -> RequestFacts<'a> {
        RequestFacts {
            setup,
            key: KEY,
            name: b"vanling-1fc2",
            mac: [0x02, 0x1f, 0x88, 0xab, 0xcd, 0xef],
            state,
            scan: None,
            scan_generation: 7,
            heap_free: 12_345,
        }
    }

    fn get<'a>(path: &str, scratch: &'a mut [u8], context: &RequestFacts<'_>) -> Action<'a> {
        let raw: &'static [u8] = alloc::boxed::Box::leak(
            alloc::format!(
                "GET {path} HTTP/1.1\r\nHost: 192.168.4.1\r\nAccept-Encoding: gzip\r\n\r\n"
            )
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
        let mut scratch = [0u8; 512];
        let ctx = context(true, None);
        let Action::Reply(reply) = get("/api/v1/hello", &mut scratch, &ctx) else {
            panic!("hello is not a list");
        };
        let text = core::str::from_utf8(reply.response.body()).expect("ascii");
        assert!(text.contains("\"name\":\"vanling-1fc2\""), "{text}");
        assert!(text.contains("\"setup\":true"), "{text}");
        assert!(text.contains("\"mac\":\"02:1F:88:AB:CD:EF\""), "{text}");
    }

    #[test]
    fn a_session_opens_only_on_the_access_point() {
        let mut scratch = [0u8; 512];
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

        let mut scratch = [0u8; 512];
        let setup = context(true, None);
        match route(&request, &mut scratch, &setup) {
            Action::Reply(reply) => {
                assert_eq!(reply.response.status, Status::Ok);
                assert_eq!(
                    reply.network,
                    Some(NetworkCommand::SetKey(DeviceKey::literal(b"ABCD2345")))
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
    fn the_state_needs_the_key_and_a_published_snapshot() {
        let mut scratch = [0u8; 512];
        let ctx = context(false, None);
        assert_eq!(
            status_of(get("/api/v1/state", &mut scratch, &ctx)),
            Status::Unauthorized
        );

        let state = WebState::default();
        let ctx = context(false, Some(&state));
        let request =
            Request::parse(b"GET /api/v1/state HTTP/1.1\r\nX-Device-Key: ABCD1234\r\n\r\n")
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
        let mut scratch = [0u8; 512];
        let state = WebState::default();
        let ctx = context(false, Some(&state));
        let request =
            Request::parse(b"GET /api/v1/state HTTP/1.1\r\nX-Device-Key: WRONG999\r\n\r\n")
                .expect("a request");
        assert_eq!(
            status_of(route(&request, &mut scratch, &ctx)),
            Status::Unauthorized
        );

        let request =
            Request::parse(b"GET /api/v1/scan HTTP/1.1\r\nX-Device-Key: ABCD1234\r\n\r\n")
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

        let object = Object::parse(br#"{"op":"network","action":"forget","ssid":"home"}"#)
            .expect("an object");
        let effect = dispatch("network", &object, &ctx).expect("a network verb");
        assert!(matches!(effect.network, Some(NetworkCommand::Forget(_))));
    }

    #[test]
    fn a_broken_action_is_refused_by_name() {
        let ctx = context(false, None);
        for (op, body) in [
            ("light", br#"{"op":"light","action":"spin"}"#.as_slice()),
            ("playback", br#"{"op":"playback","action":"mute"}"#.as_slice()),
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
    fn the_setup_host_redirects_a_captive_probe() {
        let mut scratch = [0u8; 512];
        let ctx = context(true, None);
        if crate::assets::WEB.is_none() {
            return;
        }
        for path in ["/generate_204", "/hotspot-detect.html", "/deep/route"] {
            let Action::Reply(reply) = get(path, &mut scratch, &ctx) else {
                panic!("{path} is an answer");
            };
            assert_eq!(reply.response.status, Status::Redirect, "{path}");
            assert_eq!(
                reply.response.location,
                Some(iot_core::provision::BASE_URL),
                "{path}"
            );
            assert!(!reply.response.body().is_empty(), "{path}");
        }
    }

    #[test]
    fn the_setup_host_serves_the_setup_entry() {
        let Some(bundle) = crate::assets::WEB.as_ref() else {
            return;
        };
        let Some(setup) = bundle.file("/setup.html") else {
            panic!("the setup entry is missing; rebuild iot-ui");
        };
        let mut scratch = [0u8; 512];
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
        let mut scratch = [0u8; 512];
        let ctx = context(false, None);
        if crate::assets::WEB.is_some() {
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
        let mut scratch = [0u8; 512];
        let state = WebState::default();
        let ctx = context(true, Some(&state));
        for path in ["/api/v1/hello", "/api/v1/state", "/api/v1/scan"] {
            let Action::Reply(reply) = get(path, &mut scratch, &ctx) else {
                continue;
            };
            let mut head = [0u8; iot_core::provision::PIECE_BYTES];
            assert!(
                reply.response.write_head(&mut head, false).is_some(),
                "{path} does not fit"
            );
        }
    }
}
