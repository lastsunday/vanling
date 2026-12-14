//! What a request means: the SPA's files and the API the page polls.

use iot_core::drivers::credentials::CertNames;
use iot_core::drivers::network::{ApList, Credentials, Ssid};
use iot_core::web::asset;
use iot_core::web::http::{Method, Request, Response, Status};
use iot_core::web::json::{Object, push_field, push_string};
use iot_core::web::key::DeviceKey;
use iot_core::web::wire::{Bounded, Sink, push_usize};

use crate::shared::intent::{
    AudioIntent, BusinessIntent, GlowConfig, LightAction, LightConfig, LightMode, LightingControl,
    LightingIntent, NavigationIntent, PlaybackAction, SettingsIntent,
};
use crate::shared::model::GlowScope;
use crate::shared::route::PageId;
use crate::shared::snapshot::WebState;
use crate::shared::ui::foundation::tag::Tag;
use crate::state::NetworkCommand;
use iot_core::light::Effect;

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

/// What the page shows about the anchor; the CA itself stays in the network task.
#[derive(Clone, Copy)]
pub struct CertInfo {
    pub fingerprint: [u8; 32],
    pub names: CertNames,
}

#[derive(Clone, Copy)]
pub struct RequestFacts<'a> {
    pub setup: bool,
    pub key: DeviceKey,
    pub name: &'a [u8],
    pub mac: [u8; 6],
    pub chip: &'a [u8],
    pub state: Option<&'a WebState>,
    pub scan: Option<&'a ApList>,
    pub scan_generation: u32,
    pub heap_free: usize,
    pub heap_total: usize,
    pub cert: Option<CertInfo>,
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
        (Method::Get, "cert") => match context.cert {
            Some(cert) => json(scratch, |out| cert_json(out, &cert)),
            None => reply(Response::plain(
                Status::ServiceUnavailable,
                "no certificate on this build",
            )),
        },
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
        && push_field(out, &mut comma, "fw")
        && push_string(out, env!("CARGO_PKG_VERSION").as_bytes())
        && push_field(out, &mut comma, "chip")
        && push_string(out, context.chip)
        && push_field(out, &mut comma, "heap")
        && push_usize(out, context.heap_free)
        && push_field(out, &mut comma, "heapTotal")
        && push_usize(out, context.heap_total)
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

fn cert_json(out: &mut Bounded<'_>, cert: &CertInfo) -> usize {
    let mut comma = false;
    let written = out.write(b"{")
        && push_field(out, &mut comma, "fingerprint")
        && push_string(out, &fingerprint_text(&cert.fingerprint))
        && push_field(out, &mut comma, "names")
        && out.write(b"[");
    if !written {
        return 0;
    }
    let mut first = true;
    for name in cert.names.iter() {
        if !first && !out.write(b",") {
            return 0;
        }
        first = false;
        if !push_string(out, name) {
            return 0;
        }
    }
    if out.write(b"]}") { out.written() } else { 0 }
}

/// `AA:BB:...`, the form every browser's certificate view shows.
fn fingerprint_text(fingerprint: &[u8; 32]) -> [u8; 95] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut text = [0u8; 95];
    for (index, byte) in fingerprint.iter().enumerate() {
        let at = index * 3;
        text[at] = HEX[usize::from(byte >> 4)];
        text[at + 1] = HEX[usize::from(byte & 0xf)];
        if index + 1 < fingerprint.len() {
            text[at + 2] = b':';
        }
    }
    text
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

pub(crate) struct Verb {
    pub intent: Option<BusinessIntent>,
    pub network: Option<NetworkCommand>,
}

pub(crate) fn dispatch(
    op: &str,
    object: &Object,
    context: &RequestFacts<'_>,
) -> Result<Verb, &'static str> {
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
            Ok(Verb {
                intent: Some(BusinessIntent::Light { instance, action }),
                network: None,
            })
        }
        "lighting" => {
            let tag = object.int("control").ok_or("no control")?;
            let control =
                LightingControl::from_tag(tag as u16).ok_or("that control does not exist")?;
            let pct = percent(object)?;
            Ok(Verb {
                intent: Some(BusinessIntent::Lighting(LightingIntent::Tap {
                    control,
                    pct,
                })),
                network: None,
            })
        }
        "lamp" => lamp(object),
        "glow" => glow(object),
        "page" => {
            let path = object.str("path").ok_or("no page path")?;
            let page = PageId::from_path(path).ok_or("that page does not exist")?;
            Ok(Verb {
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
            Ok(Verb {
                intent: Some(BusinessIntent::Audio(intent)),
                network: None,
            })
        }
        "playback" => match object.str("action") {
            Some("next") => Ok(Verb {
                intent: Some(BusinessIntent::Playback(PlaybackAction::Next)),
                network: None,
            }),
            Some("mute") => Ok(Verb {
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
            Ok(Verb {
                intent,
                network: None,
            })
        }
        "network" => network(object, context),
        "cert" => cert(object),
        _ => Err("no such op"),
    }
}

fn cert(object: &Object) -> Result<Verb, &'static str> {
    let command = match object.str("action") {
        Some("names") => {
            let mut names = CertNames::empty();
            names
                .set_from_text(object.str("names").unwrap_or(""))
                .map_err(|_| "a name is a DNS hostname of at most 48 bytes")?;
            NetworkCommand::SetCertNames(names)
        }
        Some("regenerate") => NetworkCommand::RegenerateCa,
        _ => return Err("no cert action"),
    };
    Ok(Verb {
        intent: None,
        network: Some(command),
    })
}

fn network(object: &Object, _context: &RequestFacts<'_>) -> Result<Verb, &'static str> {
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
    Ok(Verb {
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

/// A light as one absolute setting; the page sends every field it owns.
fn lamp(object: &Object) -> Result<Verb, &'static str> {
    let instance = instance(object)?;
    let mode = match object.str("mode") {
        Some("off") => LightMode::Off,
        Some("solid") => LightMode::Solid,
        Some("breath") => LightMode::Breath,
        Some(_) => return Err("mode is off, solid or breath"),
        None => return Err("no mode"),
    };
    let effect = match object.int("effect") {
        Some(code) => u8::try_from(code)
            .ok()
            .and_then(Effect::from_code)
            .ok_or("no such effect")?,
        None => Effect::Breath,
    };
    Ok(Verb {
        intent: Some(BusinessIntent::Light {
            instance,
            action: LightAction::Configure(LightConfig {
                mode,
                brightness: byte(object, "brightness", 255)?,
                hue: byte(object, "hue", 0)?,
                period_ms: u32::from(period(object, 3_000)?),
                effect,
            }),
        }),
        network: None,
    })
}

/// The glass glow as one absolute setting; milliseconds are sent, not a slider percentage.
fn glow(object: &Object) -> Result<Verb, &'static str> {
    let scope = match object.int("scope") {
        Some(0) => GlowScope::Off,
        Some(1) => GlowScope::Page,
        Some(2) => GlowScope::Everywhere,
        _ => return Err("scope is 0..2"),
    };
    let pattern = object.int("pattern").ok_or("no pattern").and_then(|code| {
        u8::try_from(code)
            .ok()
            .and_then(Effect::from_code)
            .ok_or("no such pattern")
    })?;
    Ok(Verb {
        intent: Some(BusinessIntent::Lighting(LightingIntent::Configure(
            GlowConfig {
                scope,
                pattern,
                period_ms: period(object, 3_000)?,
                hue: byte(object, "hue", 0)?,
                peak: byte(object, "peak", 255)?,
            },
        ))),
        network: None,
    })
}

fn byte(object: &Object, name: &str, default: u8) -> Result<u8, &'static str> {
    match object.int(name) {
        None => Ok(default),
        Some(value) => u8::try_from(value).map_err(|_| "value is 0..255"),
    }
}

fn period(object: &Object, default: u16) -> Result<u16, &'static str> {
    match object.int("period") {
        None => Ok(default),
        Some(value) => u16::try_from(value)
            .ok()
            .filter(|value| (500..=5_000).contains(value))
            .ok_or("period is 500..5000"),
    }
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
            chip: b"ESP32-S3",
            state,
            scan: None,
            scan_generation: 7,
            heap_free: 12_345,
            heap_total: 512 * 1024,
            cert: None,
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
        let mut scratch = [0u8; 1_024];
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
        let mut scratch = [0u8; 1_024];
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
    fn a_lamp_setting_is_absolute_and_keeps_its_effect() {
        let ctx = context(false, None);
        let object = Object::parse(
            br#"{"op":"lamp","instance":0,"mode":"breath","effect":3,"brightness":180,"hue":128,"period":2400}"#,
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
                    period_ms: 2_400,
                    effect: Effect::Aurora,
                }),
            })
        );
    }

    #[test]
    fn a_glow_setting_carries_milliseconds() {
        let ctx = context(false, None);
        let object = Object::parse(
            br#"{"op":"glow","scope":2,"pattern":5,"period":3000,"hue":28,"peak":200}"#,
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
                    peak: 200,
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
            ("glow", br#"{"op":"glow","scope":3,"pattern":1}"#.as_slice()),
            (
                "glow",
                br#"{"op":"glow","scope":1,"pattern":12}"#.as_slice(),
            ),
            (
                "glow",
                br#"{"op":"glow","scope":1,"pattern":1,"period":5001}"#.as_slice(),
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
        let mut scratch = [0u8; 1_024];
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
