//! The device's own web server: where it answers, this boot's key, what it has answered, and
//! the switch that stops it.

#[cfg(test)]
mod tests;

use iot_core::provision::{MAC_TEXT_BYTES, mac_text};
use iot_core::ui::panel::GLYPH;
use iot_core::ui::text::{Fmt, format_ipv4, format_u32};
use iot_core::ui::{Children, Row, Style, Text};

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, InputIntent, WebIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{Body, CONTENT_W, RUN, Title};
use crate::shared::snapshot::{FrameSnapshot, PageContext, PageSnapshot, ServerSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::interaction::target::Target;
use crate::shared::ui::widgets::{Button, PasswordField};

use super::super::{LocalPage, PageDescriptor, Repaint, Service};

const KEY_W: i16 = 24 * GLYPH as i16;
const BUTTON_W: i16 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
enum Action {
    Key = 1,
    Serve,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Key, Self::Serve];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerPage {
    /// A tap on the key shows it until the page is left.
    revealed: bool,
}

impl Service for ServerPage {}

impl LocalPage for ServerPage {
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
        Body((
            Title(t(Msg::ServerTitle)),
            reading(
                b"IP",
                Text::new(format_ipv4(link.address.map(|a| a.octets())), RUN),
            ),
            reading(
                b"PORT",
                Text::new(format_u32(u32::from(iot_core::web::HTTP_PORT)), RUN),
            ),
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
                Style::new().width(CONTENT_W).between(),
                (
                    Text::new(b"WEB", RUN),
                    Text::new(serving, RUN),
                    Button::new(control)
                        .width(BUTTON_W)
                        .tag(Action::Serve.tag()),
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
        }
    }

    fn on_target(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        self.handle_event(super::super::gesture::claim(op, target)?, state)
    }

    fn on_leave(&mut self) {
        self.revealed = false;
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.server_page = ServerSnapshot {
            revealed: self.revealed,
        };
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::When(server_moved))
    }
}

fn reading(label: &'static [u8], value: impl Children) -> impl Children {
    Row::new(
        Style::new().width(CONTENT_W).between(),
        (Text::new(label, RUN), value),
    )
}

fn format_mac(mac: Option<[u8; 6]>) -> Fmt<MAC_TEXT_BYTES> {
    let Some(mac) = mac else {
        return Fmt::from_run(b"-");
    };
    let mut text = [0u8; MAC_TEXT_BYTES];
    Fmt::from_run(mac_text(mac, &mut text))
}

/// The page draws the link's address and the worker's counters, none of which live in `pages`.
fn server_moved(prev: &FrameSnapshot, next: &FrameSnapshot) -> bool {
    prev.page != next.page
        || prev.lang != next.lang
        || prev.theme != next.theme
        || prev.server != next.server
        || prev.link != next.link
        || prev.pages.server_page != next.pages.server_page
}
