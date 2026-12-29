//! The device's own web server: where it answers, this boot's key, what it has answered, and
//! the switch that stops it.

pub use crate::provision::{MAC_TEXT_BYTES, mac_text};
pub use crate::ui::panel::GLYPH;
pub use crate::ui::text::{Fmt, format_ipv4, format_u16, format_u32};
pub use crate::ui::{Children, Row, Style, Text};
pub use crate::web::WebConfig;

pub use crate::shared::i18n::Msg;
pub use crate::shared::intent::{BusinessIntent, WebIntent};
pub use crate::shared::model::DeviceState;
pub use crate::shared::page::{Body, RUN, Scroller, Title};
pub use crate::shared::snapshot::{FrameSnapshot, PageContext, PageSnapshot, ServerSnapshot};
pub use crate::shared::ui::foundation::state::State;
pub use crate::shared::ui::foundation::tag::Tag;
pub use crate::shared::ui::widgets::{Button, PasswordField, Switch};

pub use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, ScrollPage, Service};

pub const KEY_W: i16 = 24 * GLYPH as i16;
pub const BUTTON_W: i16 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Action {
    Key = 1,
    Serve,
    Tls,
    Redirect,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Key, Self::Serve, Self::Tls, Self::Redirect];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerBody {
    /// A tap on the key shows it until the page is left.
    pub revealed: bool,
}

pub type ServerPage = ScrollPage<ServerBody, 1>;

impl Service for ServerBody {}

impl LocalPage for ServerBody {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        let server = &snapshot.server;
        let link = snapshot.link;
        let mode: &'static [u8] = if link.shows_setup_box() {
            b"AP"
        } else if link.address.is_some() {
            b"STA"
        } else {
            b"OFF"
        };
        let key: &[u8] = server
            .key
            .as_ref()
            .map_or(&b"-"[..], |key| key.as_str().as_bytes());
        let serving = t(if server.serving { Msg::On } else { Msg::Off });
        let control = t(if server.serving {
            Msg::ControlStop
        } else {
            Msg::ControlStart
        });
        let port = port_text(server.web);
        let tls = t(if server.web.https { Msg::On } else { Msg::Off });
        let redirect = t(if server.web.redirect {
            Msg::On
        } else {
            Msg::Off
        });
        let has_tls = cfg!(feature = "tls");
        let redirect_ready = has_tls && server.web.http && server.web.https;
        Body((
            Title(t(Msg::ServerTitle)),
            Scroller::new(
                snapshot.pages.scroll.first(),
                (
                    reading(
                        b"IP",
                        Text::new(format_ipv4(link.address.map(|a| a.octets())), RUN),
                    ),
                    reading(b"PORT", Text::new(port, RUN)),
                    reading(b"MODE", Text::new(mode, RUN)),
                    reading(b"MAC", Text::new(format_mac(snapshot.mac), RUN)),
                    reading(
                        b"KEY",
                        PasswordField::new(key)
                            .width(KEY_W)
                            .reveal(snapshot.pages.server_page.revealed)
                            .tag(Action::Key.tag()),
                    ),
                    reading(b"REQ", Text::new(format_u32(server.served), RUN)),
                    reading(b"HEAP", Text::new(format_u32(server.heap_free), RUN)),
                    Row::new(
                        Style::new().width_len(crate::shared::page::FILL).between(),
                        (
                            Text::new(b"WEB", RUN),
                            Text::new(serving, RUN),
                            Button::new(control)
                                .width(BUTTON_W)
                                .tag(Action::Serve.tag()),
                        ),
                    ),
                    (!server.serving && server.resume_secs > 0).then(|| {
                        reading(
                            t(Msg::ResumeIn),
                            Row::new(
                                Style::new().gap(4).middle(),
                                (
                                    Text::new(format_u16(server.resume_secs), RUN),
                                    Text::new(t(Msg::Seconds), RUN),
                                ),
                            ),
                        )
                    }),
                    Row::new(
                        Style::new().width_len(crate::shared::page::FILL).between(),
                        (
                            Row::new(
                                Style::new().gap(4).middle(),
                                (
                                    Text::new(b"TLS", RUN),
                                    Text::new(tls, RUN),
                                    Switch::new(server.web.https)
                                        .state(State::NONE.then(State::DISABLED, !has_tls))
                                        .tag(Action::Tls.tag()),
                                ),
                            ),
                            Row::new(
                                Style::new().gap(4).middle(),
                                (
                                    Text::new(b"REDIR", RUN),
                                    Text::new(redirect, RUN),
                                    Switch::new(server.web.redirect)
                                        .state(State::NONE.then(State::DISABLED, !redirect_ready))
                                        .tag(Action::Redirect.tag()),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ))
    }

    fn on_action(&mut self, tag: u16, _value: u16, state: &DeviceState) -> Option<BusinessIntent> {
        match Action::from_tag(tag)? {
            Action::Key => {
                self.revealed = !self.revealed;
                None
            }
            Action::Serve => Some(BusinessIntent::Web(WebIntent::SetServing(
                !state.server.serving,
            ))),
            Action::Tls if cfg!(feature = "tls") => Some(BusinessIntent::Web(WebIntent::SetWeb(
                state.server.web.with_https(!state.server.web.https),
            ))),
            Action::Tls => None,
            Action::Redirect if state.server.web.http && state.server.web.https => {
                Some(BusinessIntent::Web(WebIntent::SetWeb(
                    state.server.web.with_redirect(!state.server.web.redirect),
                )))
            }
            Action::Redirect => None,
        }
    }

    fn on_leave(&mut self) {
        self.revealed = false;
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.server_page = ServerSnapshot {
            revealed: self.revealed,
        };
    }

    fn scroll_descriptor() -> PageDescriptor {
        PageDescriptor::scrolling(Self::view).with_repaints(Repaint::When(server_moved))
    }
}

pub fn port_text(web: WebConfig) -> &'static [u8] {
    match (web.http, web.https) {
        (true, true) => b"80/443",
        (true, false) => b"80",
        (false, true) => b"443",
        (false, false) => b"-",
    }
}

pub fn reading(label: &'static [u8], value: impl Children) -> impl Children {
    Row::new(
        Style::new().width_len(crate::shared::page::FILL).between(),
        (Text::new(label, RUN), value),
    )
}

pub fn format_mac(mac: Option<[u8; 6]>) -> Fmt<MAC_TEXT_BYTES> {
    let Some(mac) = mac else {
        return Fmt::from_run(b"-");
    };
    let mut text = [0u8; MAC_TEXT_BYTES];
    Fmt::from_run(mac_text(mac, &mut text))
}

/// The page draws the link's address and the worker's counters, none of which live in `pages`.
pub fn server_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.server.key != next.server.key
        || prev.server.serving != next.server.serving
        || prev.server.resume_secs != next.server.resume_secs
        || prev.server.web != next.server.web
        || prev.server.served != next.server.served
        || prev.server.heap_free != next.server.heap_free
        || prev.link != next.link
        || prev.pages.server_page != next.pages.server_page
}
