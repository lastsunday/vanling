//! What a request means: the SPA's files and the API the page polls.

use iot_core::drivers::credentials::CertNames;
use iot_core::drivers::network::{ApList, Credentials, Ssid};
use iot_core::drivers::playback::Sound;
use iot_core::provision::BASE_URL;
use iot_core::provision::scan::scan_json_len;
use iot_core::ui::ThemeId;
use iot_core::web::WebConfig;
use iot_core::web::asset;
use iot_core::web::http::{Method, Request, Response, Status};
use iot_core::web::json::{Object, push_bool, push_bssid, push_field, push_string};
use iot_core::web::key::DeviceKey;
use iot_core::web::wire::{Bounded, Sink, push_usize};

use crate::assets::WEB;
use crate::shared::i18n::Lang;
use crate::shared::intent::{
    AudioIntent, BusinessIntent, CertificateIntent, DisplayIntent, GlowConfig, LightAction,
    LightConfig, LightMode, LightingControl, LightingIntent, NavigationIntent, NetworkIntent,
    PlaybackAction, RecordingIntent, SettingsIntent, SystemIntent, WebIntent,
};
use crate::shared::model::{
    CertInfo, DeviceFacts, DisplayPolicy, GlowScope, LogConfig, MAX_LIGHTS, PcfChannelKind,
    PcfConfig, PcfPreset, SntpServer, UtcOffset, fingerprint_text,
};
use crate::shared::route::PageId;
use crate::shared::snapshot::WebState;
use crate::shared::ui::foundation::tag::Tag;
use iot_core::light::Effect;

pub struct Reply<'a> {
    pub response: Response<'a>,
    /// Queued on the intent bus; the owning service settles it and names any command.
    pub intent: Option<BusinessIntent>,
}

/// One answer per request, kept on the stack; the largest arm is a whole response.
#[allow(clippy::large_enum_variant)]
pub enum Action<'a> {
    Reply(Reply<'a>),
    /// Body left for the caller to write, row by row.
    Scan(Response<'static>),
}

#[derive(Clone, Copy)]
pub struct RequestFacts<'a> {
    pub setup: bool,
    pub key: DeviceKey,
    pub name: &'a [u8],
    pub mac: [u8; 6],
    pub device: DeviceFacts,
    pub state: Option<&'a WebState>,
    pub scan: Option<&'a ApList>,
    pub scan_generation: u32,
    pub heap_free: usize,
    pub cert: Option<CertInfo>,
    pub web: WebConfig,
    /// Whether this build carries TLS; a no-TLS build forces the HTTP-only station page.
    pub tls: bool,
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

    match &WEB {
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
                }),
                Some(asset) => Action::Reply(Reply {
                    response: asset::respond(asset, request.accepts_gzip()),
                    intent: None,
                }),
                // A captive probe asks for another host's path; a 200 entry there reads as "no portal".
                None if request.method == Method::Get
                    && !request.path.starts_with("/assets/")
                    && context.setup =>
                {
                    reply(Response::redirect(BASE_URL))
                }
                // Hash routing needs the entry document for any path the bundle does not carry.
                None if request.method == Method::Get && !request.path.starts_with("/assets/") => {
                    Action::Reply(Reply {
                        response: asset::respond(entry, request.accepts_gzip()),
                        intent: None,
                    })
                }
                None => Action::Reply(Reply {
                    response: asset::not_found(),
                    intent: None,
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
                intent: Some(BusinessIntent::Web(WebIntent::SetKey(key))),
            })
        }
        (Method::Get, "web") => {
            if !context.setup {
                return reply(Response::plain(
                    Status::Forbidden,
                    "the web settings are only read on the setup access point",
                ));
            }
            json(scratch, |out| web_json(out, context))
        }
        (Method::Post, "web") => {
            if !context.setup {
                return reply(Response::plain(
                    Status::Forbidden,
                    "the web settings are only set on the setup access point",
                ));
            }
            let Some(object) = Object::parse(request.body) else {
                return reply(Response::plain(
                    Status::BadRequest,
                    "a JSON object is required",
                ));
            };
            let web = match web_config(&object, context.tls) {
                Ok(web) => web,
                Err(message) => return reply(Response::plain(Status::BadRequest, message)),
            };
            Action::Reply(Reply {
                response: Response::json(b"{\"ok\":true}"),
                intent: Some(BusinessIntent::Web(WebIntent::SetWeb(web))),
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
                    ..Response::json_list(scan_json_len(list))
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
    })
}

fn hello(out: &mut Bounded<'_>, context: &RequestFacts<'_>) -> usize {
    let mut comma = false;
    let written = out.write(b"{")
        && write_device_fields(out, &mut comma, context)
        && push_field(out, &mut comma, "key")
        && out.write(b"true")
        && out.write(b"}");
    if written { out.written() } else { 0 }
}

/// The device's identity and health, shared by `/api/v1/hello` and the WS describe answer.
#[cfg(any(feature = "wifi", test))]
#[cfg_attr(not(feature = "wifi"), allow(dead_code))]
pub(crate) fn write_device_json(out: &mut impl Sink, context: &RequestFacts<'_>) -> bool {
    let mut comma = false;
    out.write(b"{") && write_device_fields(out, &mut comma, context) && out.write(b"}")
}

fn write_device_fields(out: &mut impl Sink, comma: &mut bool, context: &RequestFacts<'_>) -> bool {
    push_field(out, comma, "name")
        && push_string(out, context.name)
        && push_field(out, comma, "mac")
        && out.write(b"\"")
        && push_bssid(out, context.mac)
        && out.write(b"\"")
        && push_field(out, comma, "setup")
        && out.write(if context.setup { b"true" } else { b"false" })
        && push_field(out, comma, "fw")
        && push_string(out, context.device.firmware.as_bytes())
        && push_field(out, comma, "chip")
        && push_string(out, context.device.chip.as_bytes())
        && push_field(out, comma, "heap")
        && push_usize(out, context.heap_free)
        && push_field(out, comma, "heapTotal")
        && push_usize(out, context.device.heap_total)
}

/// The compile-time module manifest, versioned with the WS protocol. Unknown module types and
/// versions degrade to the generic panel in the console instead of failing the handshake.
#[cfg(any(feature = "wifi", test))]
pub(crate) fn write_manifest(out: &mut impl Sink, state: Option<&WebState>) -> bool {
    let roles = state.map_or(&[0u8; MAX_LIGHTS], |state| &state.roles);
    let has_screen = roles.contains(&1);
    let has_lamp = roles.contains(&2);
    let backed = state.map_or(0, |state| state.backed);
    let default_page = state.is_none();
    let network = backed & 16 != 0 || (default_page && cfg!(feature = "wifi"));
    // Surface roles decide which control modules exist; the compiled page model does not
    // grant a screen or lamp to a board that carries neither.
    let screen = has_screen;
    let lamp = has_lamp;
    let motion = backed & 1 != 0;
    let audio = backed & 2 != 0;
    let playback = backed & 4 != 0;
    let camera = backed & 8 != 0;
    let recording = backed & 32 != 0;
    let files = backed & 64 != 0;

    let mut modules = 0usize;
    let mut sink = ManifestSink::new(out);
    if !sink.start() {
        return false;
    }
    let mut emit =
        |ty: &str, fields: &[&str], groups: &[&str], actions: &[&str], assets: &[&str]| -> bool {
            let first = modules == 0;
            modules += 1;
            sink.module(first, ty, fields, groups, actions, assets)
        };
    let ok = emit(
        "system",
        &["health", "dropped", "page", "server", "sensors"],
        &["system"],
        &[
            "page",
            "settings",
            "cert",
            "reboot",
            "web",
            "web-config",
            "clock",
            "timezone",
            "sntp",
            "sntp-sync",
            "pcf-channel",
            "pcf-preset",
            "log-config",
        ],
        if cfg!(feature = "tls") {
            &["/ca.der"]
        } else {
            &[]
        },
    ) && (!network
        || emit(
            "network",
            &["link"],
            &["network"],
            &["network", "cert"],
            &[],
        ))
        && (!screen
            || emit(
                "display",
                &["page", "roles", "display", "backlight", "glow"],
                &["display"],
                &["page", "display", "lighting", "glow"],
                &[],
            ))
        && (!lamp
            || emit(
                "lights",
                &["roles", "lights"],
                &["rgb"],
                &["light", "lamp"],
                &[],
            ))
        && (!motion || emit("motion", &["motion"], &["state"], &[], &[]))
        && (!audio || emit("audio", &["audio", "level"], &["media"], &["audio"], &[]))
        && (!playback
            || emit(
                "playback",
                &["playback", "muted", "volume"],
                &["media"],
                &["playback", "media"],
                &[],
            ))
        && (!camera
            || emit(
                "camera",
                &["backed"],
                &["media"],
                &["media"],
                &["/ws/video"],
            ))
        && (!recording
            || emit(
                "recording",
                &["recordings"],
                &["media"],
                &["recording"],
                &[],
            ))
        && (!files
            || emit(
                "files",
                &["backed", "sensors", "local_media"],
                &["files"],
                &["files"],
                &[],
            ))
        && (!cfg!(feature = "remote")
            || ((!cfg!(feature = "raster")
                || emit(
                    "remote-mirror",
                    &["screen"],
                    &["remote"],
                    &[],
                    &["/ws/mirror"],
                ))
                && emit(
                    "remote-scene",
                    &["screen"],
                    &["remote"],
                    &[],
                    &["/ws/scene"],
                )));
    ok && sink.finish()
}

#[cfg(any(feature = "wifi", test))]
struct ManifestSink<'a, S> {
    out: &'a mut S,
}

#[cfg(any(feature = "wifi", test))]
impl<'a, S: Sink> ManifestSink<'a, S> {
    fn new(out: &'a mut S) -> Self {
        Self { out }
    }

    fn start(&mut self) -> bool {
        self.out
            .write(b"{\"api\":\"/api/v1/manifest\",\"version\":1,\"modules\":[")
    }

    fn module(
        &mut self,
        first: bool,
        ty: &str,
        fields: &[&str],
        groups: &[&str],
        actions: &[&str],
        assets: &[&str],
    ) -> bool {
        (first || self.out.write(b","))
            && self.out.write(b"{\"type\":")
            && push_string(self.out, ty.as_bytes())
            && self.out.write(b",\"instance\":0,\"version\":\"1.0\"")
            && self.strings("fields", fields)
            && self.strings("groups", groups)
            && self.strings("actions", actions)
            && (assets.is_empty() || self.strings("assets", assets))
            && self.out.write(b"}")
    }

    fn strings(&mut self, name: &str, items: &[&str]) -> bool {
        self.out.write(b",\"")
            && self.out.write(name.as_bytes())
            && self.out.write(b"\":[")
            && items.iter().enumerate().all(|(index, item)| {
                (index == 0 || self.out.write(b",")) && push_string(self.out, item.as_bytes())
            })
            && self.out.write(b"]")
    }

    fn finish(&mut self) -> bool {
        self.out.write(b"]}")
    }
}

fn web_json(out: &mut Bounded<'_>, context: &RequestFacts<'_>) -> usize {
    let web = if context.tls {
        context.web
    } else {
        WebConfig::HTTP_ONLY
    };
    let mut comma = false;
    let written = out.write(b"{")
        && push_bool(out, &mut comma, "http", web.http)
        && push_bool(out, &mut comma, "https", web.https)
        && push_bool(out, &mut comma, "redirect", web.redirect)
        && push_bool(out, &mut comma, "tls", context.tls)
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
        }),
        Err(reason) => reply(Response::plain(Status::BadRequest, reason)),
    }
}

pub(crate) struct Verb {
    pub intent: Option<BusinessIntent>,
    /// A saved recording the link should stream back as binary chunks.
    #[cfg_attr(not(feature = "wifi"), allow(dead_code))]
    pub download: Option<u8>,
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
                download: None,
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
                download: None,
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
                download: None,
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
                download: None,
            })
        }
        "recording" => recording(object),
        "playback" => match object.str("action") {
            Some("play") => {
                let sound = object
                    .str("sound")
                    .and_then(Sound::from_name)
                    .ok_or("no playable sound")?;
                Ok(Verb {
                    intent: Some(BusinessIntent::Playback(PlaybackAction::Play(sound))),
                    download: None,
                })
            }
            Some("mute") => Ok(Verb {
                intent: Some(BusinessIntent::Playback(PlaybackAction::SetMuted(
                    object.bool("muted").ok_or("no muted value")?,
                ))),
                download: None,
            }),
            _ => Err("no playback action"),
        },
        "settings" => {
            let mut intent = None;
            if let Some(lang) = object.str("lang") {
                let lang = Lang::from_name(lang).ok_or("no such language")?;
                intent = Some(BusinessIntent::Settings(SettingsIntent::SetLang { lang }));
            }
            if let Some(theme) = object.str("theme") {
                let theme = match theme {
                    "dark" => ThemeId::Dark,
                    "light" => ThemeId::Light,
                    _ => return Err("no such theme"),
                };
                intent = Some(BusinessIntent::Settings(SettingsIntent::SetTheme { theme }));
            }
            Ok(Verb {
                intent,
                download: None,
            })
        }
        "network" => network(object, context),
        "cert" => cert(object),
        "clock" => clock(object, context),
        "timezone" => timezone(object),
        "sntp" => sntp(object),
        "sntp-sync" => Ok(Verb {
            intent: Some(BusinessIntent::System(SystemIntent::SyncSntp)),
            download: None,
        }),
        "pcf-channel" => pcf_channel(object, context),
        "pcf-preset" => pcf_preset(object, context),
        "log-config" => log_config(object),
        "system" => system(object),
        "web" => web(object, context),
        "display" => display(object),
        _ => Err("no such op"),
    }
}

fn local_recovery(context: &RequestFacts<'_>) -> bool {
    match context.state {
        Some(state) => state.roles.contains(&1),
        None => cfg!(feature = "page-model"),
    }
}

fn web_config(object: &Object, tls: bool) -> Result<WebConfig, &'static str> {
    let (Some(http), Some(https), Some(redirect)) = (
        object.bool("http"),
        object.bool("https"),
        object.bool("redirect"),
    ) else {
        return Err("http, https and redirect are booleans");
    };
    let Some(web) = WebConfig::resolve(http, https, redirect) else {
        return Err("at least one of http or https must stay on");
    };
    if !tls && web != WebConfig::HTTP_ONLY {
        return Err("this build has no TLS; only http is available");
    }
    Ok(web)
}

fn web(object: &Object, context: &RequestFacts<'_>) -> Result<Verb, &'static str> {
    let intent = match object.str("action") {
        Some("serve") => WebIntent::SetServing(true),
        Some("pause") => WebIntent::Pause,
        Some("stop") => {
            if !local_recovery(context) {
                return Err("this board has no local control to resume a stopped server");
            }
            WebIntent::SetServing(false)
        }
        Some("config") => WebIntent::SetWeb(web_config(object, context.tls)?),
        _ => return Err("no web action"),
    };
    Ok(Verb {
        intent: Some(BusinessIntent::Web(intent)),
        download: None,
    })
}

fn display(object: &Object) -> Result<Verb, &'static str> {
    if let Some(action) = object.str("action")
        && action != "policy"
    {
        return Err("no display action");
    }
    let policy = match object.str("policy") {
        Some("sync") => DisplayPolicy::Sync,
        Some("remoteOnly") => DisplayPolicy::RemoteOnly,
        _ => return Err("policy is sync or remoteOnly"),
    };
    Ok(Verb {
        intent: Some(BusinessIntent::Display(DisplayIntent::SetPolicy(policy))),
        download: None,
    })
}

fn clock(object: &Object, context: &RequestFacts<'_>) -> Result<Verb, &'static str> {
    let time = crate::shared::model::CivilTime {
        year: object
            .int("year")
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or(0),
        month: object
            .int("month")
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(0),
        date: object
            .int("date")
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(0),
        hour: object
            .int("hour")
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(24),
        minute: object
            .int("minute")
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(60),
        second: object
            .int("second")
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(60),
    };
    if !time.valid() {
        return Err("invalid clock time");
    }
    let offset = context
        .state
        .map_or_else(UtcOffset::default, |state| state.timezone);
    let utc = time.to_utc(offset).ok_or("invalid clock time")?;
    Ok(Verb {
        intent: Some(BusinessIntent::System(SystemIntent::SetClock(utc))),
        download: None,
    })
}

fn timezone(object: &Object) -> Result<Verb, &'static str> {
    let minutes = object
        .int("minutes")
        .or_else(|| object.int("offset"))
        .and_then(|value| i16::try_from(value).ok())
        .ok_or("timezone minutes are required")?;
    let offset = UtcOffset::from_minutes(minutes)
        .ok_or("timezone must be a 15-minute offset between -720 and 840")?;
    Ok(Verb {
        intent: Some(BusinessIntent::System(SystemIntent::SetTimezone(offset))),
        download: None,
    })
}

fn sntp(object: &Object) -> Result<Verb, &'static str> {
    let text = object.str("server").ok_or("sntp server is required")?;
    let server = SntpServer::from_text(text).ok_or("invalid sntp server")?;
    Ok(Verb {
        intent: Some(BusinessIntent::System(SystemIntent::SetSntpServer(server))),
        download: None,
    })
}

fn pcf_address(object: &Object) -> Result<u8, &'static str> {
    let address = object
        .int("address")
        .and_then(|value| u8::try_from(value).ok())
        .filter(|address| PcfConfig::address_index(*address).is_some())
        .ok_or("pcf address is 0x48..0x4F")?;
    Ok(address)
}

fn pcf_channel(object: &Object, context: &RequestFacts<'_>) -> Result<Verb, &'static str> {
    let address = pcf_address(object)?;
    let channel = object
        .int("channel")
        .and_then(|value| u8::try_from(value).ok())
        .filter(|channel| usize::from(*channel) < 4)
        .ok_or("pcf channel is 0..3")?;
    let kind = object
        .int("kind")
        .and_then(|value| u8::try_from(value).ok())
        .and_then(PcfChannelKind::from_code)
        .ok_or("pcf kind is 0..4")?;
    let mut config = context
        .state
        .map_or_else(PcfConfig::default, |state| state.pcf_config);
    config.set_channel(address, channel, kind);
    Ok(Verb {
        intent: Some(BusinessIntent::System(SystemIntent::SetPcfConfig(config))),
        download: None,
    })
}

fn pcf_preset(object: &Object, context: &RequestFacts<'_>) -> Result<Verb, &'static str> {
    let address = pcf_address(object)?;
    let preset = object
        .int("preset")
        .and_then(|value| u8::try_from(value).ok())
        .and_then(PcfPreset::from_code)
        .ok_or("pcf preset is 0..2")?;
    let mut config = context
        .state
        .map_or_else(PcfConfig::default, |state| state.pcf_config);
    config.apply_preset(address, preset);
    Ok(Verb {
        intent: Some(BusinessIntent::System(SystemIntent::SetPcfConfig(config))),
        download: None,
    })
}

fn log_config(object: &Object) -> Result<Verb, &'static str> {
    let enabled = object.bool("enabled").unwrap_or(true);
    let flush_interval_secs = object
        .int("flush_secs")
        .and_then(|value| u16::try_from(value).ok())
        .ok_or("log flush seconds are required")?;
    let segment_bytes = object
        .int("segment_bytes")
        .and_then(|value| u32::try_from(value).ok())
        .ok_or("log segment bytes are required")?;
    let total_bytes = object
        .int("total_bytes")
        .and_then(|value| u32::try_from(value).ok())
        .ok_or("log total bytes are required")?;
    let retention_days = object
        .int("retention_days")
        .and_then(|value| u16::try_from(value).ok())
        .ok_or("log retention days are required")?;
    let config = LogConfig {
        enabled,
        flush_interval_secs,
        segment_bytes,
        total_bytes,
        retention_days,
    }
    .validate()?;
    Ok(Verb {
        intent: Some(BusinessIntent::System(SystemIntent::SetLogConfig(config))),
        download: None,
    })
}

fn system(object: &Object) -> Result<Verb, &'static str> {
    match object.str("action") {
        Some("reboot") => Ok(Verb {
            intent: Some(BusinessIntent::System(SystemIntent::Reboot)),
            download: None,
        }),
        _ => Err("no system action"),
    }
}

fn cert(object: &Object) -> Result<Verb, &'static str> {
    let intent = match object.str("action") {
        Some("names") => {
            let mut names = CertNames::empty();
            names
                .set_from_text(object.str("names").unwrap_or(""))
                .map_err(|_| "a name is a DNS hostname of at most 48 bytes")?;
            CertificateIntent::SetNames(names)
        }
        Some("regenerate") => CertificateIntent::Regenerate,
        _ => return Err("no cert action"),
    };
    Ok(Verb {
        intent: Some(BusinessIntent::Certificate(intent)),
        download: None,
    })
}

fn recording(object: &Object) -> Result<Verb, &'static str> {
    let action = object.str("action").ok_or("no recording action")?;
    let id = || {
        object
            .int("id")
            .and_then(|id| u8::try_from(id).ok())
            .ok_or("recording id is 0..255")
    };
    let (intent, download) = match action {
        "start" => (Some(RecordingIntent::Start), None),
        "stop" => (Some(RecordingIntent::Stop), None),
        "refresh" => (Some(RecordingIntent::Refresh), None),
        "stopPlay" => (Some(RecordingIntent::StopPlay), None),
        "play" => (Some(RecordingIntent::Play(id()?)), None),
        "delete" => (Some(RecordingIntent::Delete(id()?)), None),
        // The stream reads the store; it changes nothing the device must be intented about.
        "download" => (None, Some(id()?)),
        _ => return Err("no recording action"),
    };
    Ok(Verb {
        intent: intent.map(BusinessIntent::Recording),
        download,
    })
}

fn network(object: &Object, _context: &RequestFacts<'_>) -> Result<Verb, &'static str> {
    let action = object.str("action").ok_or("no network action")?;
    let intent = match action {
        "join" => {
            let ssid = object.str("ssid").ok_or("no ssid")?;
            let password = object.str("password").unwrap_or("");
            let credentials = Credentials::from_text(ssid, password)
                .map_err(|_| "the radio refuses that network")?;
            NetworkIntent::Join(credentials)
        }
        "leave" => NetworkIntent::Disconnect,
        "forget" => {
            let ssid = object.str("ssid").ok_or("no ssid")?;
            NetworkIntent::Forget(Ssid::from_octets(ssid.as_bytes()))
        }
        "rescan" => NetworkIntent::Rescan,
        _ => return Err("no such network action"),
    };
    Ok(Verb {
        intent: Some(BusinessIntent::Network(intent)),
        download: None,
    })
}

fn instance(object: &Object) -> Result<u8, &'static str> {
    let instance = object.int("instance").unwrap_or(0);
    u8::try_from(instance)
        .ok()
        .filter(|instance| usize::from(*instance) < MAX_LIGHTS)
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
                saturation: optional_byte(object, "saturation")?,
                period_ms: u32::from(period(object, 3_000)?),
                effect,
            }),
        }),
        download: None,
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
                saturation: optional_byte(object, "saturation")?,
                peak: byte(object, "peak", 255)?,
            },
        ))),
        download: None,
    })
}

fn byte(object: &Object, name: &str, default: u8) -> Result<u8, &'static str> {
    match object.int(name) {
        None => Ok(default),
        Some(value) => u8::try_from(value).map_err(|_| "value is 0..255"),
    }
}

fn optional_byte(object: &Object, name: &str) -> Result<Option<u8>, &'static str> {
    match object.int(name) {
        None => Ok(None),
        Some(value) => u8::try_from(value).map(Some).map_err(|_| "value is 0..255"),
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
    })
}

#[cfg(test)]
mod tests;
