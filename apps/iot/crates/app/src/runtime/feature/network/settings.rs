//! Persisted settings commands, handled wherever the network worker is waiting.

use alloc::boxed::Box;
use core::future::Future;
use core::pin::Pin;

use iot_core::drivers::credentials::{FlashRegion, Store};

use crate::runtime::feature::settings as persisted;
use crate::shared::model::NetworkCommand;
use crate::state::PageId;

use super::LinkWatch;
use super::tls;

/// Persists and applies one settings command. Returns whether it was a settings command.
pub(super) async fn apply<R: FlashRegion>(
    watch: &LinkWatch,
    saved: Option<&mut Store<R>>,
    command: &NetworkCommand,
) -> bool {
    match command {
        NetworkCommand::SetKey(key) => {
            persisted::remember(saved, command);
            watch.note_key(*key).await;
            true
        }
        NetworkCommand::SetWeb(web) => {
            persisted::remember(saved, command);
            watch.note_web(*web);
            true
        }
        NetworkCommand::SetCertNames(names) => {
            if let Some(ca) = tls::set_cert_names(saved, *names) {
                watch.install_ca(ca).await;
            }
            true
        }
        NetworkCommand::RegenerateCa => {
            if let Some(ca) = tls::regenerate_ca(saved) {
                watch.install_ca(ca).await;
            }
            true
        }
        _ => persisted::remember(saved, command),
    }
}

/// Waits for `page` to show while draining persisted settings. Other commands stay queued in
/// order behind the settings that were applied.
pub(super) async fn wait_for_page<R: FlashRegion>(
    watch: &LinkWatch,
    page: PageId,
    saved: &mut Option<Box<Store<R>>>,
) {
    let mut view = saved.as_deref_mut();
    persisted::wait_for_page(
        watch.commands(),
        watch.page(),
        page,
        &mut view,
        |saved, command| {
            Box::pin(async move { apply(watch, saved.as_deref_mut(), command).await })
                as Pin<Box<dyn Future<Output = bool> + '_>>
        },
    )
    .await;
}
