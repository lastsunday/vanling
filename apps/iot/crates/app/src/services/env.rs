//! The Env page: one line of text for now, and no gesture of its own.

use crate::shared::i18n::Msg;
use crate::shared::page::{Body, Title};
use crate::shared::snapshot::PageContext;
use iot_core::ui::Children;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvPage;

impl super::Service for EnvPage {}

impl super::LocalPage for EnvPage {
    fn root<'a>(ctx: &'a PageContext<'a>) -> impl Children + 'a {
        Body(Title(Msg::EnvTitle.bytes(ctx.snapshot.lang)))
    }

    fn descriptor() -> super::PageDescriptor {
        super::PageDescriptor::new(Self::view).with_repaints(super::Repaint::Overlay)
    }
}
