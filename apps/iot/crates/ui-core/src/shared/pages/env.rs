//! The Env page: one line of text for now, and no gesture of its own.

use crate::shared::i18n::Msg;
use crate::shared::page::{Body, Title};
use crate::shared::snapshot::PageContext;
use crate::ui::Children;

use crate::shared::pages::layer::{LocalPage, PageDescriptor, Repaint, Service};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvPage;

impl Service for EnvPage {}

impl LocalPage for EnvPage {
    fn root(ctx: &PageContext<'_>) -> impl Children {
        Body(Title(Msg::EnvTitle.bytes(ctx.snapshot.lang)))
    }

    fn descriptor() -> PageDescriptor {
        PageDescriptor::new(Self::view).with_repaints(Repaint::Overlay)
    }
}
