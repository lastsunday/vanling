//! The System page: the reboot action, confirmed before the intent leaves the page.

use crate::services::gesture;
use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, InputIntent, SystemIntent};
use crate::shared::model::DeviceState;
use crate::shared::page::{Body, CONTENT_W, RUN, Title};
use crate::shared::snapshot::{PageContext, PageSnapshot, SystemSnapshot};
use crate::shared::ui::foundation::tag::Tag;
use crate::shared::ui::interaction::target::Target;
use crate::shared::ui::widgets::{Button, Dialog, dialog};
use iot_core::ui::{Children, Text};

use super::super::{LocalPage, PageDescriptor, Repaint, Service};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub(super) enum Action {
    Reboot = 1,
    DialogCard,
}

impl Tag for Action {
    const ALL: &'static [Self] = &[Self::Reboot, Self::DialogCard];

    fn tag(self) -> u16 {
        self as u16
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemPage {
    confirm: bool,
}

impl Service for SystemPage {}

impl LocalPage for SystemPage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        let snapshot = ctx.snapshot;
        let lang = snapshot.lang;
        let t = move |msg: Msg| msg.bytes(lang);
        (
            Body((
                Title(t(Msg::SystemTitle)),
                Text::new(t(Msg::RebootBody), RUN),
                Button::new(t(Msg::Reboot))
                    .width(CONTENT_W)
                    .tag(Action::Reboot.tag()),
            )),
            Dialog::new(
                t(Msg::RebootTitle),
                t(Msg::RebootBody),
                t(Msg::Reboot),
                t(Msg::Cancel),
            )
            .open(snapshot.pages.system_page.confirm)
            .tag(Action::DialogCard.tag()),
        )
    }

    fn on_action(&mut self, tag: u16, _value: u16, _state: &DeviceState) -> Option<BusinessIntent> {
        match tag {
            t if t == Action::Reboot.tag() => {
                self.confirm = true;
                None
            }
            dialog::OK => {
                self.confirm = false;
                Some(BusinessIntent::System(SystemIntent::Reboot))
            }
            dialog::CANCEL => {
                self.confirm = false;
                None
            }
            _ => None,
        }
    }

    fn on_target(
        &mut self,
        op: &InputIntent,
        state: &DeviceState,
        target: &Target,
    ) -> Option<BusinessIntent> {
        self.handle_event(gesture::claim(op, target)?, state)
    }

    fn on_leave(&mut self) {
        self.confirm = false;
    }

    fn publish(&self, pages: &mut PageSnapshot) {
        pages.system_page = SystemSnapshot {
            confirm: self.confirm,
        };
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::Page)
    }
}
