//! The boot page: the product's name over the hold that opens setup mode.

use crate::shared::i18n::Msg;
use crate::shared::intent::{BusinessIntent, InputIntent, NavigationIntent};
use crate::shared::model::DeviceState;
use crate::shared::snapshot::PageContext;
use iot_core::drivers::input::{ButtonEvent, InputEvent};
use iot_core::ui::panel::{CONTENT_BOTTOM, PANEL_COLUMNS};
use iot_core::ui::{Children, Column, Each, Layout, Style, Text, TextAlign};

use super::{LocalPage, PageDescriptor, Service};

/// The splash holds one question — a boot hold asks for setup — and the product's name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SplashPage;

impl Service for SplashPage {}

impl LocalPage for SplashPage {
    fn on_input(
        &mut self,
        op: &InputIntent,
        _state: &DeviceState,
        _layout: &Layout,
    ) -> Option<BusinessIntent> {
        match op.event {
            InputEvent::Button(ButtonEvent::LongPress) => {
                Some(BusinessIntent::Navigation(NavigationIntent::RequestSetup))
            }
            _ => None,
        }
    }

    fn root(ctx: &PageContext<'_>) -> impl Children {
        let lang = ctx.snapshot.lang;
        Column::new(
            Style::new()
                .size(PANEL_COLUMNS as i16, CONTENT_BOTTOM as i16)
                .center()
                .gap(24),
            Each::new([Msg::Brand, Msg::HoldBoot, Msg::Setup], move |msg: Msg| {
                Text::new(
                    msg.bytes(lang),
                    Style::new().nowrap().text_align(TextAlign::Center),
                )
            }),
        )
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view)
    }
}
