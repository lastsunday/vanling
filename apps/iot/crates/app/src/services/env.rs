//! The Env page: one line of text for now, and no gesture of its own.

use crate::shared::i18n::Msg;
use crate::shared::page::{Body, Title};
use crate::shared::snapshot::FrameSnapshot;
use iot_core::ui::Ui;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvPage;

impl super::Service for EnvPage {}

impl super::LocalPage for EnvPage {
    fn view(snapshot: &FrameSnapshot, ui: &mut Ui<'_, '_>) {
        ui.add(Body(Title(Msg::EnvTitle.bytes(snapshot.lang))));
    }

    fn descriptor() -> super::PageDescriptor {
        super::PageDescriptor::new(Self::view).with_repaints(super::Repaint::Overlay)
    }
}
